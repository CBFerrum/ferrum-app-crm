//! CRM beside the real Mail (`ferrum-app-comms`) against a real PostgreSQL (`FERRUM_CRM_TEST_DATABASE_URL`):
//! the connections the package offers (CR-2), pulled through the platform's test connections (each operation answers
//! from its fixture, nobody is called), and what the sequences send through Mail (item 4, below).

use ferrum_kernel::connections::ConnectionInput;
use ferrum_kernel::tenant::NewTenant;
use ferrum_kernel::{Ctx, Db, DbConfig, Doc, HookRegistry, Kernel, KernelSettings, ListQuery};
use ferrum_meta::Catalog;
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

const PASSWORD: &str = "Correct-Horse-9";

fn obj(v: Value) -> Doc {
    v.as_object().cloned().unwrap()
}
fn uid(doc: &Doc) -> Uuid {
    doc["id"].as_str().unwrap().parse().unwrap()
}

struct U {
    k: Arc<Kernel>,
    ctx: Ctx,
}

impl U {
    async fn insert(&self, entity: &str, v: Value) -> Doc {
        self.k.insert(&self.ctx, entity, obj(v)).await.unwrap_or_else(|e| panic!("insert {entity}: {e:?}"))
    }
    async fn get(&self, entity: &str, id: Uuid) -> Doc {
        self.k.get(&self.ctx, entity, id, false).await.unwrap_or_else(|e| panic!("get {entity}: {e:?}"))
    }
    #[allow(dead_code)]
    async fn action(&self, entity: &str, id: Uuid, action: &str, params: Value) -> Value {
        self.k.run_action(&self.ctx, entity, id, action, params).await.unwrap_or_else(|e| panic!("{entity}.{action}: {e:?}"))
    }
    async fn list(&self, entity: &str, filters: Value) -> Vec<Doc> {
        let q = ListQuery { filters: ferrum_kernel::query::parse_filters(&filters).unwrap(), limit: Some(500), ..Default::default() };
        self.k.list(&self.ctx, entity, &q).await.unwrap_or_else(|e| panic!("list {entity}: {e:?}")).rows
    }
    async fn timeline(&self, entity: &str, id: Uuid) -> Value {
        ferrum_app_crm::timeline(&self.k, &self.ctx, entity, id, &Default::default()).await.unwrap_or_else(|e| panic!("timeline {entity}: {e:?}"))
    }
}

async fn fresh_kernel() -> Arc<Kernel> {
    let url = std::env::var("FERRUM_CRM_TEST_DATABASE_URL").unwrap_or_else(|_| "postgres://ferrum:ferrum@localhost:5432/ferrum_crm_test".into());
    let db = Db::connect(DbConfig { url: url.clone(), max_connections: 10, ..Default::default() }).await.expect("connect");
    sqlx::raw_sql("drop schema if exists vault cascade; drop schema if exists public cascade; create schema public;").execute(&db.pool).await.expect("reset");
    let opener = ferrum_kernel::vault::Opener {
        database_url: url.clone(),
        file: "/nonexistent/root.key".into(),
        kdf: ferrum_kernel::vault::Kdf { m_kib: 64, t: 1, p: 1 },
        ..Default::default()
    };
    ferrum_kernel::vault::open(&db, opener, false).await.expect("the vault");
    let mut packages = ferrum_domain::packages().expect("platform packages");
    packages.extend(ferrum_app_erp::packages().expect("ERP's packages"));
    // Without Sign: its connector (crm_sign) is tested in sign_it.
    packages.extend(ferrum_app_crm::packages().expect("CRM's packages").into_iter().filter(|p| p.name() != "crm_sign"));
    packages.extend(ferrum_app_comms::packages().expect("Mail's packages"));
    let mut hooks = HookRegistry::default();
    ferrum_domain::register(&mut hooks);
    hooks.app("erp", &[], ferrum_app_erp::register);
    let crm_packages: Vec<String> = ferrum_app_crm::packages().unwrap().iter().map(|p| p.name().to_string()).collect();
    hooks.app("crm", &crm_packages, ferrum_app_crm::register);
    hooks.own("crm", &crm_packages);
    hooks.app("comms", &[], ferrum_app_comms::register);
    for source in ferrum_app_erp::reports().into_iter().chain(ferrum_app_crm::reports()) {
        ferrum_domain::reports::add_source(source);
    }
    let settings = KernelSettings { public_url: Some("https://ferrum.test".into()), ..Default::default() };
    let k = Kernel::boot(db, Catalog::from_packages(packages).expect("catalog"), hooks, settings, None).await.expect("boot");
    ferrum_domain::maintenance(&k).await.expect("maintenance");
    k
}

async fn drain(k: &Kernel) {
    for _ in 0..4 {
        let mut tx = k.db.system_tx().await.unwrap();
        // Only rows this statement can lock, and only those still in the future: another scenario's runner holding rows
        // would deadlock a plain update of every workspace's jobs (40P01).
        sqlx::query("update job set run_at = now() where id in (select id from job where status = 'queued' and run_at > now() for update skip locked)")
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        while k.run_jobs_once(4).await.unwrap() > 0 {}
        while k.dispatch_outbox_once().await.expect("dispatch") > 0 {}
    }
}

fn titles(t: &Value, kind: &str) -> Vec<String> {
    t["events"].as_array().unwrap().iter().filter(|e| e["kind"] == kind).filter_map(|e| e["title"].as_str().map(str::to_string)).collect()
}

#[test]
fn crm_beside_the_real_mail() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(16 << 20).build().unwrap();
    rt.block_on(async { tokio::spawn(scenario()).await.unwrap() });
}

async fn scenario() {
    let k = fresh_kernel().await;
    let tenant = k
        .create_tenant(NewTenant {
            slug: "mailbox".into(),
            name: "Mailbox Ltd".into(),
            admin_email: "admin@mailbox.test".into(),
            admin_password: PASSWORD.into(),
            admin_name: None,
            packages: vec!["crm".into(), "crm_erp".into(), "comms".into(), "crm_comms".into()],
            settings: Some(json!({"timezone": "Etc/UTC"})),
        })
        .await
        .expect("tenant");
    let session = k.login("mailbox", "admin@mailbox.test", PASSWORD).await.expect("login");
    let admin = U { k: k.clone(), ctx: k.load_ctx(tenant, session.user, Some(session.token_version), "it".into()).await.expect("ctx") };
    let inr = admin.list("Currency", json!({"code": "INR"})).await.remove(0);
    let company = admin.insert("Company", json!({"company_name": "Mailbox Ltd", "abbr": "MB", "default_currency": inr["id"]})).await["id"].clone();
    let anna =
        k.create_user(&admin.ctx, "anna@mailbox.test", "Anna Rep", Some(PASSWORD), &["Sales User".to_string(), "Comms User".to_string()], false).await.unwrap();
    let _ = anna;
    connections(&admin, tenant, &company).await;
    sequence_mail(&admin, tenant, &company).await;
    sequence_opt_out(&admin, &company).await;
    resume(&admin, &company).await;
    sequence_repeat(&admin, tenant, &company).await;
}

/// The two connections CRM offers: valid as shipped and off; pulled through a test connection, the headers and the
/// events land on Mail's records and CRM files them; a person-owned connection cannot be pulled.
async fn connections(admin: &U, tenant: Uuid, company: &Value) {
    let k = &admin.k;
    let offered = k.connection_defs(&admin.ctx).await.unwrap();
    let shipped = |name: &str| offered.iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("{name} is offered: {offered:?}")).clone();
    for name in ["crm_shared_mailbox", "crm_personal_mailbox"] {
        let c = shipped(name);
        assert_eq!(
            (c["enabled"].clone(), c["id"].clone(), c["offered"].clone()),
            (json!(false), Value::Null, json!(true)),
            "{name} arrives off, not yet taken up"
        );
        assert_eq!(c["source"], json!("package:crm"));
        // as shipped it is a description the platform accepts (placeholders and all), saved off
        let input: ConnectionInput =
            serde_json::from_value(json!({"name": name, "label": c["label"], "description": c["description"], "enabled": false})).unwrap();
        k.save_connection_def(&admin.ctx, None, &input).await.unwrap_or_else(|e| panic!("{name} as shipped: {e:?}"));
    }
    let shared = shipped("crm_shared_mailbox")["description"].clone();
    assert!(shared["pulls"].as_array().unwrap().len() == 1 && shipped("crm_personal_mailbox")["description"]["pulls"].is_null());
    let asked = format!("{}{}", shared["operations"], shared["pulls"]);
    assert!(!asked.contains("body") && !asked.contains("content") && !asked.contains("attachment"), "headers only: nothing of a body is asked for or mapped");

    // ── pulled: a test connection answers each operation from its fixture
    let jane =
        uid(&admin.insert("Contact", json!({"first_name": "Jane", "last_name": "Lee", "emails": [{"email": "jane@acme.test", "is_primary": true}]})).await);
    let pat = uid(&admin
        .insert("Lead", json!({"first_name": "Pat", "last_name": "Prospect", "email": "pat@lead.test", "source": "Website", "company": company}))
        .await);
    let now = chrono::Utc::now();
    let at = |h: i64| (now + chrono::Duration::hours(h)).to_rfc3339();
    let messages = |extra: Value| {
        let mut list = vec![
            json!({"id": "p1", "message_id": "mid-1@provider.test", "subject": "Spares quote", "from": {"address": "JANE@acme.test", "name": "Jane Lee"}, "to": [{"address": "sales@mailbox.test"}],
                   "cc": [{"address": "boss@acme.test"}], "received_at": at(-2), "body": "A SECRET BODY", "attachments": [{"name": "secret.pdf"}]}),
            json!({"id": "p2", "subject": "Hello from Pat", "from": {"address": "pat@lead.test"}, "to": [{"address": "sales@mailbox.test"}], "received_at": at(-1)}),
            json!({"id": "p3", "message_id": "mid-3@provider.test", "subject": "Nobody knows me", "from": {"address": "stranger@elsewhere.test"}, "received_at": at(-1)}),
        ];
        if let Some(x) = extra.as_object() {
            list.push(Value::Object(x.clone()));
        }
        json!({"status": 200, "body": {"messages": list, "next_page_token": null}})
    };
    let events = |start: i64, status: &str| {
        json!({"status": 200, "body": {"events": [{"id": "ev1", "title": "Spares call", "start": at(start), "end": at(start + 1), "status": status,
                "organizer": {"address": "anna@mailbox.test"}, "attendees": [{"address": "jane@acme.test"}, {"address": "anna@mailbox.test"}]}], "next_page_token": null}})
    };
    let as_test = |fixture_messages: Value, fixture_events: Value, with_events: bool| {
        let mut d = shared.clone();
        d["test"] = json!(true);
        d["operations"]["list_messages"]["fixture"] = fixture_messages;
        d["operations"]["list_events"]["fixture"] = fixture_events;
        if with_events {
            // not shipped (below): what mapping events onto Mail's CalendarEvent would be
            d["pulls"].as_array_mut().unwrap().push(
                json!({"name": "events", "operation": "list_events", "every_minutes": 15, "items_at": "/events", "cursor": "token",
                "next_at": "/next_page_token", "map": {"entity": "CalendarEvent", "by": {"ical_uid": "item.id", "owner": "item.organizer.address"},
                "set": {"subject": "item.title", "starts_at": "item.start", "ends_at": "item.end", "attendees": "item.attendees.map(a, {'email': a.address})"},
                "create": {"fetched": "true", "visibility": "'Private'"}}}),
            );
        }
        let d: ConnectionInput =
            serde_json::from_value(json!({"name": "crm_shared_mailbox", "label": "Shared mailbox", "description": d, "enabled": true})).unwrap();
        d
    };
    // taking up the offered connection: the same name, so the same connection as the shipped one saved off above
    let listed = k.connection_defs(&admin.ctx).await.unwrap();
    let id: Uuid = listed.iter().find(|c| c["name"] == "crm_shared_mailbox").unwrap()["id"].as_str().unwrap().parse().unwrap();
    k.save_connection_def(&admin.ctx, Some(id), &as_test(messages(Value::Null), events(24, "confirmed"), false)).await.expect("the test variant");
    let pull = |name: &'static str| async move {
        k.pull_now(&admin.ctx, id, name).await.unwrap();
        drain(k).await;
    };
    pull("messages").await;
    let pulls = k.connection_pulls(&admin.ctx, id).await.unwrap();
    assert!(pulls.iter().all(|p| p["last_error"].is_null()), "{pulls:?}");
    let comms = admin.list("Communication", json!({})).await;
    assert_eq!(comms.len(), 3, "{}", comms.iter().map(|c| c["subject"].to_string()).collect::<Vec<_>>().join(" "));
    assert!(
        comms.iter().all(|c| c["content"].is_null() && c["text_content"].is_null() && c["direction"] == json!("Received")),
        "headers only: no body anywhere"
    );
    assert!(!serde_json::to_string(&comms).unwrap().contains("SECRET"), "nor a file's name");
    assert_eq!(titles(&admin.timeline("Contact", jane).await, "email"), ["Spares quote"], "filed on Jane by her address, in any case");
    assert_eq!(titles(&admin.timeline("Lead", pat).await, "email"), ["Hello from Pat"]);
    // pulled again with one more message: the first are not made twice
    let more = json!({"id": "p4", "message_id": "mid-4@provider.test", "subject": "One more", "from": {"address": "jane@acme.test"}, "received_at": at(0)});
    k.save_connection_def(&admin.ctx, Some(id), &as_test(messages(more), events(24, "confirmed"), false)).await.unwrap();
    pull("messages").await;
    assert_eq!(admin.list("Communication", json!({})).await.len(), 4, "three were there; one more, none twice");
    assert_eq!(titles(&admin.timeline("Contact", jane).await, "email").len(), 2);

    // ── why events are not pulled: mapped onto Mail's CalendarEvent (fetched or not) they invite the guests again
    k.save_connection_def(&admin.ctx, Some(id), &as_test(messages(Value::Null), events(24, "confirmed"), true)).await.unwrap();
    pull("events").await;
    let invited = admin.list("Communication", json!({"direction": "Sent"})).await;
    assert!(
        invited.iter().any(|c| c["subject"].as_str().is_some_and(|s| s.starts_with("Invitation: Spares call")) && c["recipients"] == json!("jane@acme.test")),
        "{invited:?}"
    );

    // ── a person's own mailbox: its pulls run as each person who connected it (BD-50), so with nobody connected there is
    // nothing to pull, and an administrator's "pull now" finds no pull rather than pulling as no one
    let mut personal = shipped("crm_personal_mailbox")["description"].clone();
    personal["pulls"] = shared["pulls"].clone();
    let input: ConnectionInput =
        serde_json::from_value(json!({"name": "crm_personal_mailbox", "label": "Personal", "description": personal, "enabled": true})).unwrap();
    let listed = k.connection_defs(&admin.ctx).await.unwrap();
    let existing = listed.iter().find(|c| c["name"] == "crm_personal_mailbox").unwrap()["id"].as_str().unwrap().parse().unwrap();
    k.save_connection_def(&admin.ctx, Some(existing), &input).await.unwrap();
    assert!(matches!(k.pull_now(&admin.ctx, existing, "messages").await, Err(ferrum_kernel::Error::NotFound(_))));
    assert!(k.connection_pulls(&admin.ctx, existing).await.unwrap().is_empty(), "no pull until someone connects their account");
    let _ = tenant;
}

/// What a received mail looks like to CRM once Mail has kept it: its headers, as Mail keeps them.
async fn received(admin: &U, tenant: Uuid, sender: &str, subject: &str, headers: Value) {
    let sys = Ctx::system(tenant, admin.k.registry.schema(tenant).await.unwrap());
    admin
        .k
        .insert(
            &sys,
            "Communication",
            obj(json!({"channel": "Email", "direction": "Received", "status": "Received", "sender": sender, "recipients": "admin@mailbox.test", "subject": subject,
                       "communication_date": chrono::Utc::now().to_rfc3339(), "headers": headers})),
        )
        .await
        .unwrap_or_else(|e| panic!("received mail: {e:?}"));
    drain(&admin.k).await;
}

/// Sequences send through Mail (`outbound::send`): Reply-To the owner, threaded under the earlier ones, their Message-IDs
/// kept; a reply stops the sequence, an automatic answer does not, a bounce stops it and marks the address, an opt-out
/// is honoured before anything is sent, and an erasure takes the addresses kept.
async fn sequence_mail(admin: &U, tenant: Uuid, company: &Value) {
    let k = &admin.k;
    let template: ferrum_meta::MessageDef = serde_json::from_value(json!({
        "key": "x_seq_mail", "entity": "Lead", "category": "promotional",
        "languages": {"en": {"email": {"subject": "Hello {{ doc.lead_name }}", "body": "<p>Hello {{ doc.lead_name }}</p>"}}}
    }))
    .unwrap();
    k.save_message_template(&admin.ctx, &template).await.unwrap();
    let seq = uid(&admin
        .insert(
            "Sequence",
            json!({"sequence_name": "Through Mail", "applies_to": "Lead", "steps": [{"step_type": "Message", "after_days": 0, "message": "x_seq_mail"},
            {"step_type": "Message", "after_days": 0, "message": "x_seq_mail"}, {"step_type": "Task", "after_days": 5, "subject": "Later"}]}),
        )
        .await)
    .to_string();
    let lead = |name: &'static str| async move {
        uid(&admin
            .insert("Lead", json!({"first_name": name, "last_name": "Seq", "email": format!("{}@seq.test", name.to_lowercase()), "company": company}))
            .await)
    };
    let enrol = |l: Uuid| {
        let seq = seq.clone();
        async move { uid(&admin.insert("SequenceEnrolment", json!({"sequence": seq, "lead": l.to_string()})).await) }
    };
    let step = || async { ferrum_app_crm::maintenance(k, tenant).await.unwrap() };
    let sent_to = |address: &'static str| async move { admin.list("Communication", json!({"direction": "Sent", "recipients": address})).await };

    // ── sent through Mail: Reply-To the owner, the second threaded under the first, the Message-IDs kept
    let amy = lead("Amy").await;
    let amy_en = enrol(amy).await;
    step().await;
    let first = sent_to("amy@seq.test").await;
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0]["reply_to_address"], json!("admin@mailbox.test"));
    assert_eq!((first[0]["reference_entity"].clone(), first[0]["reference_id"].clone()), (json!("Lead"), json!(amy.to_string())));
    assert!(first[0]["message_id"].is_string() && first[0]["in_reply_to"].is_null());
    step().await;
    let both = sent_to("amy@seq.test").await;
    let second = both.iter().find(|c| c["id"] != first[0]["id"]).expect("the second mail");
    assert_eq!(second["in_reply_to"], first[0]["message_id"], "threaded under the first");
    assert!(second["mail_references"].as_str().unwrap().contains(first[0]["message_id"].as_str().unwrap()));
    let kept: i64 = sqlx::query_scalar("select count(*) from crm_sequence_mail where enrolment = $1")
        .bind(amy_en)
        .fetch_one(&mut *k.db.system_tx().await.unwrap())
        .await
        .unwrap();
    assert_eq!(kept, 2);

    // ── an automatic answer is not a reply; their own answer, threaded or not, is
    received(admin, tenant, "amy@seq.test", "Out of office", json!({"auto-submitted": "auto-replied", "in-reply-to": first[0]["message_id"]})).await;
    received(admin, tenant, "amy@seq.test", "Newsletter", json!({"precedence": "bulk", "list-id": "<news.seq.test>"})).await;
    assert_eq!(admin.get("SequenceEnrolment", amy_en).await["status"], json!("Active"));
    received(admin, tenant, "amy@seq.test", "Re: Hello Amy", json!({"in-reply-to": second["message_id"], "references": first[0]["message_id"]})).await;
    let e = admin.get("SequenceEnrolment", amy_en).await;
    assert_eq!((e["status"].clone(), e["stopped_reason"].clone()), (json!("Stopped"), json!("Replied")));

    // ── a bounce stops it and marks the address: by the failed recipient, or by the message it answers
    let (bo, cy) = (lead("Bo").await, lead("Cy").await);
    let (bo_en, cy_en) = (enrol(bo).await, enrol(cy).await);
    step().await;
    let cy_mail = sent_to("cy@seq.test").await;
    received(admin, tenant, "mailer-daemon@mail.test", "Undelivered Mail", json!({"x-failed-recipients": "bo@seq.test", "content-type": "multipart/report"}))
        .await;
    received(admin, tenant, "mailer-daemon@mail.test", "Undelivered Mail", json!({"in-reply-to": cy_mail[0]["message_id"]})).await;
    for (l, en) in [(bo, bo_en), (cy, cy_en)] {
        let e = admin.get("SequenceEnrolment", en).await;
        assert_eq!((e["status"].clone(), e["stopped_reason"].clone()), (json!("Stopped"), json!("Bounced")));
        assert!(admin.get("Lead", l).await["email_bounced_on"].is_string(), "the address is marked");
    }
    let amy_replies = admin.get("Lead", amy).await;
    assert!(amy_replies["email_bounced_on"].is_null(), "a reply is no bounce");
    let other = admin
        .insert(
            "Sequence",
            json!({"sequence_name": "Another", "applies_to": "Lead", "steps": [{"step_type": "Message", "after_days": 0, "message": "x_seq_mail"}]}),
        )
        .await;
    let again = uid(&admin.insert("SequenceEnrolment", json!({"sequence": uid(&other).to_string(), "lead": bo.to_string()})).await);
    step().await;
    assert_eq!(admin.get("SequenceEnrolment", again).await["stopped_reason"], json!("Bounced"), "nothing more is sent to a bounced address");
    assert_eq!(sent_to("bo@seq.test").await.len(), 1);

    // ── an opt-out in the platform's list is honoured before anything is sent
    let dee = lead("Dee").await;
    k.set_message_opt_out(&admin.ctx, "dee@seq.test", "email", true).await.unwrap();
    let dee_en = enrol(dee).await;
    step().await;
    assert_eq!(admin.get("SequenceEnrolment", dee_en).await["stopped_reason"], json!("Opted Out"));
    assert!(sent_to("dee@seq.test").await.is_empty());

    // ── an erasure takes the addresses a sequence kept (the report names them)
    let found = k.personal_data(&admin.ctx, "amy@seq.test").await.unwrap();
    assert!(found.to_string().contains("a sequence sent them"), "{found}");
    k.erase_personal_data(&admin.ctx, "amy@seq.test", "Request 13").await.unwrap();
    let left: i64 = sqlx::query_scalar("select count(*) from crm_sequence_mail where lower(address) = 'amy@seq.test'")
        .fetch_one(&mut *k.db.system_tx().await.unwrap())
        .await
        .unwrap();
    assert_eq!(left, 0);
    let _ = tenant;
}

/// What a promotional step carries and what an opt-out does to a sequence: the platform's opt-out link in the body and
/// its List-Unsubscribe headers on the mail; following the link stops the sequence before its next step; an address that
/// opted out, was erased and is enrolled again is not mailed; an operational template is not held up by an opt-out.
/// (A sequence has no kind of its own: each step's template is promotional or operational.)
async fn sequence_opt_out(admin: &U, company: &Value) {
    let k = &admin.k;
    let tenant = admin.ctx.tenant;
    for (key, category, body) in [
        ("x_opt_promo", "promotional", "<p>Sale for {{ doc.lead_name }} <a href=\"{{ opt_out }}\">Unsubscribe</a></p>"),
        ("x_opt_ops", "operational", "<p>Your account, {{ doc.lead_name }}</p>"),
    ] {
        let def: ferrum_meta::MessageDef = serde_json::from_value(json!({
            "key": key, "entity": "Lead", "category": category,
            "languages": {"en": {"email": {"subject": "Hello {{ doc.lead_name }}", "body": body}}}
        }))
        .unwrap();
        k.save_message_template(&admin.ctx, &def).await.unwrap();
    }
    let sequence = |name: &str, templates: &[&str]| {
        let steps: Vec<Value> = templates.iter().map(|m| json!({"step_type": "Message", "after_days": 0, "message": m})).collect();
        let (admin, name) = (admin, name.to_string());
        async move { uid(&admin.insert("Sequence", json!({"sequence_name": name, "applies_to": "Lead", "steps": steps})).await).to_string() }
    };
    let promo = sequence("Opt-out promo", &["x_opt_promo", "x_opt_promo"]).await;
    let ops = sequence("Opt-out operational", &["x_opt_ops"]).await;
    let lead = |name: &'static str| async move {
        uid(&admin
            .insert("Lead", json!({"first_name": name, "last_name": "Opt", "email": format!("{}@optout.test", name.to_lowercase()), "company": company}))
            .await)
    };
    let enrol = |seq: &str, l: Uuid| {
        let seq = seq.to_string();
        async move { uid(&admin.insert("SequenceEnrolment", json!({"sequence": seq, "lead": l.to_string()})).await) }
    };
    let step = || async { ferrum_app_crm::maintenance(k, tenant).await.unwrap() };
    let sent_to = |address: &'static str| async move { admin.list("Communication", json!({"direction": "Sent", "recipients": address})).await };

    // ── the mail holds the platform's link in its body and its headers; following it stops the sequence, nothing more goes
    let eve = lead("Eve").await;
    let eve_en = enrol(&promo, eve).await;
    step().await;
    let mails = sent_to("eve@optout.test").await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    let body = mails[0]["content"].as_str().unwrap();
    let link = body.split("href=\"").nth(1).and_then(|r| r.split('"').next()).unwrap().replace("&#x2f;", "/").replace("&amp;", "&");
    assert!(link.starts_with("https://ferrum.test/api/messages/opt-out?token="), "the platform's link in the body: {body}");
    let headers = mails[0]["headers"].as_object().unwrap_or_else(|| panic!("headers kept on the mail: {:?}", mails[0]));
    let header = |name: &str| headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
    assert_eq!(header("List-Unsubscribe"), Some(json!(format!("<{link}>"))));
    assert_eq!(header("List-Unsubscribe-Post"), Some(json!("List-Unsubscribe=One-Click")));
    assert!(mails[0]["text_content"].as_str().is_some_and(|t| t.contains(&link)) || mails[0]["text_content"].is_null());
    assert_eq!(k.opt_out_by_link(link.rsplit("token=").next().unwrap()).await.unwrap(), "email");
    step().await;
    let e = admin.get("SequenceEnrolment", eve_en).await;
    assert_eq!((e["status"].clone(), e["stopped_reason"].clone()), (json!("Stopped"), json!("Opted Out")));
    assert_eq!(sent_to("eve@optout.test").await.len(), 1, "the second step never went");

    // ── opted out, erased, then enrolled again (another lead, the same address): the platform still knows, nothing goes
    let fay = lead("Fay").await;
    k.set_message_opt_out(&admin.ctx, "fay@optout.test", "email", true).await.unwrap();
    k.erase_personal_data(&admin.ctx, "fay@optout.test", "Request 14").await.unwrap();
    assert!(!k.opted_out(&mut k.db.tenant_tx(admin.ctx.tenant).await.unwrap(), admin.ctx.tenant, "email", "nobody@optout.test").await.unwrap());
    let _ = fay;
    let again = lead("Fay").await;
    let again_en = enrol(&promo, again).await;
    step().await;
    assert_eq!(admin.get("SequenceEnrolment", again_en).await["stopped_reason"], json!("Opted Out"));
    assert!(sent_to("fay@optout.test").await.is_empty(), "an erased opt-out still stops the mail");

    // ── an operational step is the platform's own: an opt-out to promotion does not hold it up
    let gus = lead("Gus").await;
    k.set_message_opt_out(&admin.ctx, "gus@optout.test", "email", true).await.unwrap();
    let gus_en = enrol(&ops, gus).await;
    step().await;
    assert_eq!(sent_to("gus@optout.test").await.len(), 1);
    assert_eq!(admin.get("SequenceEnrolment", gus_en).await["status"], json!("Completed"));
}

/// Resuming a stopped enrolment: from the step it stopped at, its wait counted again from now on the sequence's
/// calendar; refused for an opt-out or a bounce, and when the step is no longer in the sequence.
async fn resume(admin: &U, company: &Value) {
    let k = &admin.k;
    let tenant = admin.ctx.tenant;
    k.put_logic_calendar(&admin.ctx, "resume_days", &json!({"zone": "UTC", "weekends": ["sat", "sun"], "holidays": []})).await.unwrap();
    let seq = uid(&admin
        .insert(
            "Sequence",
            json!({"sequence_name": "Resumable", "applies_to": "Lead", "calendar": "resume_days",
                   "steps": [{"step_type": "Task", "after_days": 0, "subject": "One"}, {"step_type": "Task", "after_days": 3, "subject": "Two"},
                             {"step_type": "Task", "after_days": 1, "subject": "Three"}]}),
        )
        .await);
    let lead = |name: &'static str| async move {
        uid(&admin
            .insert("Lead", json!({"first_name": name, "last_name": "Res", "email": format!("{}@resume.test", name.to_lowercase()), "company": company}))
            .await)
    };
    let enrol = |l: Uuid| async move { uid(&admin.insert("SequenceEnrolment", json!({"sequence": seq.to_string(), "lead": l.to_string()})).await) };
    let step = || async { ferrum_app_crm::maintenance(k, tenant).await.unwrap() };
    let refused = |r: ferrum_kernel::Result<Value>, words: &str| {
        let e = r.expect_err("refused").to_string();
        assert!(e.contains(words), "{e}");
    };
    let due_now = || async {
        let mut tx = k.db.system_tx().await.unwrap();
        sqlx::query("update e_sequence_enrolment set next_run_at = now() - interval '1 minute' where tenant_id = $1 and status = 'Active'")
            .bind(tenant)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };

    let hal = lead("Hal").await;
    let hal_en = enrol(hal).await;
    step().await;
    assert_eq!(admin.get("SequenceEnrolment", hal_en).await["next_step"], json!(2));
    refused(k.run_action(&admin.ctx, "SequenceEnrolment", hal_en, "resume_enrolment", json!({})).await, "not available");
    admin.action("SequenceEnrolment", hal_en, "stop_enrolment", json!({})).await;
    due_now().await;
    step().await;
    assert_eq!(admin.list("Activity", json!({"lead": hal.to_string()})).await.len(), 1, "stopped: step two does not run");
    admin.action("SequenceEnrolment", hal_en, "resume_enrolment", json!({})).await;
    let e = admin.get("SequenceEnrolment", hal_en).await;
    assert_eq!((e["status"].clone(), e["stopped_reason"].clone(), e["next_step"].clone()), (json!("Active"), Value::Null, json!(2)));
    let wait = chrono::DateTime::parse_from_rfc3339(e["next_run_at"].as_str().unwrap()).unwrap().signed_duration_since(chrono::Utc::now());
    assert!(wait > chrono::Duration::hours(71), "three working days from now, not from when it was due: {wait}");
    assert!(e["log"].as_str().unwrap().contains("resumed at step 2"));
    due_now().await;
    step().await;
    assert_eq!(admin.list("Activity", json!({"lead": hal.to_string()})).await.len(), 2, "it goes on from step two");

    // an opt-out and a bounce are not resumed
    for (name, reason, words) in [("Ida", "Opted Out", "opted out"), ("Jon", "Bounced", "bounced")] {
        let l = lead(name).await;
        let en = enrol(l).await;
        step().await;
        let mut tx = k.db.system_tx().await.unwrap();
        sqlx::query("update e_sequence_enrolment set status = 'Stopped', stopped_reason = $3, next_run_at = null where tenant_id = $1 and id = $2")
            .bind(tenant)
            .bind(en)
            .bind(reason)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        refused(k.run_action(&admin.ctx, "SequenceEnrolment", en, "resume_enrolment", json!({})).await, words);
    }

    // a sequence changed so that the step is gone: refused, saying which
    let kit = lead("Kit").await;
    let kit_en = enrol(kit).await;
    step().await;
    admin.action("SequenceEnrolment", kit_en, "stop_enrolment", json!({})).await;
    let current = admin.get("Sequence", seq).await;
    k.update(&admin.ctx, "Sequence", seq, obj(json!({"steps": [current["steps"][0].clone()]})), None).await.unwrap();
    refused(
        k.run_action(&admin.ctx, "SequenceEnrolment", kit_en, "resume_enrolment", json!({})).await,
        "stopped before step 2, and the sequence has 1 step now",
    );
}

/// A step that runs again for the same enrolment (a restored backup, a hand edit of the enrolment) sends nothing again: the
/// mail goes through the gate with the key `sequence:{enrolment}:{step}`, and the gate refuses the second use of it (the thread
/// the mail answers has grown, so its input is no longer the first's). That says the step's mail exists: the step is done, the
/// enrolment moves on to the next one (so the replay ends, it is not tried again every hour), and the timeline's Email stays one.
async fn sequence_repeat(admin: &U, tenant: Uuid, company: &Value) {
    let k = &admin.k;
    let step_of = json!({"step_type": "Message", "after_days": 0, "message": "x_seq_mail"});
    let seq = uid(&admin.insert("Sequence", json!({"sequence_name": "Twice over", "applies_to": "Lead", "steps": [step_of.clone(), step_of]})).await);
    let fay = uid(&admin.insert("Lead", json!({"first_name": "Fay", "last_name": "Seq", "email": "fay@seq.test", "company": company})).await);
    let en = uid(&admin.insert("SequenceEnrolment", json!({"sequence": seq.to_string(), "lead": fay.to_string()})).await);
    ferrum_app_crm::maintenance(k, tenant).await.unwrap();
    let mails = || async { admin.list("Communication", json!({"direction": "Sent", "recipients": "fay@seq.test"})).await };
    let emails = || async { admin.list("Activity", json!({"lead": fay.to_string(), "activity_type": "Email"})).await.len() };
    let first = mails().await;
    assert_eq!((first.len(), emails().await), (1, 1), "step 1 went once: {first:?}");
    assert_eq!(admin.get("SequenceEnrolment", en).await["next_step"], json!(2));

    // ── the enrolment is put back before step 1 and is due: the same step runs again
    let mut tx = k.db.system_tx().await.unwrap();
    sqlx::query("update e_sequence_enrolment set next_step = 1, next_run_at = now() - interval '1 minute' where tenant_id = $1 and id = $2")
        .bind(tenant)
        .bind(en)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    ferrum_app_crm::maintenance(k, tenant).await.unwrap();
    let after = mails().await;
    assert_eq!(after.len(), 1, "no second mail for the same enrolment and step: {after:?}");
    assert_eq!(after[0]["id"], first[0]["id"]);
    assert_eq!(emails().await, 1, "nor a second Email on the timeline");
    let e = admin.get("SequenceEnrolment", en).await;
    assert_eq!((e["status"].clone(), e["next_step"].clone()), (json!("Active"), json!(2)), "the replay ended, the enrolment moved on: {e:?}");
    assert!(e["log"].as_str().unwrap().contains("was sent through Mail before"), "{:?}", e["log"]);
    let kept: i64 = sqlx::query_scalar("select count(*) from crm_sequence_mail where enrolment = $1")
        .bind(en)
        .fetch_one(&mut *k.db.system_tx().await.unwrap())
        .await
        .unwrap();
    assert_eq!(kept, 1, "one Message-ID kept for the one mail");
    // ── and the second step then goes as any
    let mut tx = k.db.system_tx().await.unwrap();
    sqlx::query("update e_sequence_enrolment set next_run_at = now() - interval '1 minute' where tenant_id = $1 and id = $2")
        .bind(tenant)
        .bind(en)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    ferrum_app_crm::maintenance(k, tenant).await.unwrap();
    assert_eq!((mails().await.len(), admin.get("SequenceEnrolment", en).await["status"].clone()), (2, json!("Completed")));
}
