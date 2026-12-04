//! A quotation sent for signature through the real Sign (`ferrum-app-sign`, package `crm_sign`) against a real PostgreSQL
//! (`FERRUM_CRM_TEST_DATABASE_URL`) with a stand-in PDF service: the button makes one request per revision and request
//! through Sign's operation at the gate, a signature makes the quotation Accepted with a copy of the sealed PDF, and a
//! workspace without the package has no button. Sign's own sealing is Sign's tests': here Sign's end of a request is what
//! it writes (the request's record and its `sign.request_*` event, as `envelope::ended` shapes it).

use ferrum_kernel::tenant::NewTenant;
use ferrum_kernel::{Ctx, Db, DbConfig, Doc, Error, HookRegistry, Kernel, KernelSettings, ListQuery};
use ferrum_meta::Catalog;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

const PASSWORD: &str = "Correct-Horse-9";

fn obj(v: Value) -> Doc {
    v.as_object().cloned().unwrap()
}
fn uid(doc: &Doc) -> Uuid {
    doc["id"].as_str().unwrap().parse().unwrap()
}
fn file_of(v: &Value) -> Uuid {
    v.as_str().and_then(|u| u.rsplit('/').next()).and_then(|f| f.parse().ok()).unwrap_or_else(|| panic!("not a /files path: {v}"))
}

/// A PDF service standing in for Gotenberg: every page it is sent comes back as a two-page PDF.
async fn fake_pdf_renderer() -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let n = sock.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
                let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                if buf.len() >= end + 4 + len {
                    break;
                }
            }
            let body = pdf("Quotation", 2);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = sock.write_all(head.as_bytes()).await;
            let _ = sock.write_all(&body).await;
        }
    });
    format!("http://{addr}")
}

/// A PDF of `pages` letter-size pages.
fn pdf(label: &str, pages: i64) -> Vec<u8> {
    use lopdf::{Dictionary, Document, Object, Stream};
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let mut kids = vec![];
    for i in 0..pages {
        let content = doc.add_object(Stream::new(Dictionary::new(), format!("BT 72 720 Td ({label}, page {}) Tj ET", i + 1).into_bytes()));
        let mut page = Dictionary::new();
        page.set("Type", Object::Name(b"Page".to_vec()));
        page.set("Parent", pages_id);
        page.set("Contents", content);
        page.set("MediaBox", vec![Object::Integer(0), Object::Integer(0), Object::Integer(612), Object::Integer(792)]);
        kids.push(Object::Reference(doc.add_object(page)));
    }
    let mut tree = Dictionary::new();
    tree.set("Type", Object::Name(b"Pages".to_vec()));
    tree.set("Count", pages);
    tree.set("Kids", kids);
    doc.objects.insert(pages_id, Object::Dictionary(tree));
    let mut catalog = Dictionary::new();
    catalog.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog.set("Pages", pages_id);
    let catalog = doc.add_object(catalog);
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

/// An in-memory object store standing in for S3.
#[derive(Default)]
struct MemFiles(std::sync::Mutex<HashMap<String, Vec<u8>>>);

#[async_trait::async_trait]
impl ferrum_kernel::files::FileStore for MemFiles {
    async fn put(&self, key: &str, data: &[u8]) -> ferrum_kernel::Result<()> {
        self.0.lock().unwrap().insert(key.to_string(), data.to_vec());
        Ok(())
    }
    async fn get(&self, key: &str) -> ferrum_kernel::Result<Vec<u8>> {
        self.0.lock().unwrap().get(key).cloned().ok_or_else(|| Error::NotFound("object".into()))
    }
    async fn delete(&self, key: &str) -> ferrum_kernel::Result<()> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

struct U {
    k: Arc<Kernel>,
    ctx: Ctx,
    tenant: Uuid,
}

impl U {
    async fn insert(&self, entity: &str, v: Value) -> Doc {
        self.k.insert(&self.ctx, entity, obj(v)).await.unwrap_or_else(|e| panic!("insert {entity}: {e:?}"))
    }
    async fn get(&self, entity: &str, id: Uuid) -> Doc {
        self.k.get(&self.ctx, entity, id, false).await.unwrap_or_else(|e| panic!("get {entity}: {e:?}"))
    }
    async fn list(&self, entity: &str, filters: Value) -> Vec<Doc> {
        let q = ListQuery { filters: ferrum_kernel::query::parse_filters(&filters).unwrap(), limit: Some(500), ..Default::default() };
        self.k.list(&self.ctx, entity, &q).await.unwrap_or_else(|e| panic!("list {entity}: {e:?}")).rows
    }
    async fn one(&self, entity: &str, filters: Value) -> Doc {
        let rows = self.list(entity, filters.clone()).await;
        assert_eq!(rows.len(), 1, "{entity} {filters}");
        rows[0].clone()
    }
    async fn act(&self, id: Uuid, action: &str, params: Value) -> Result<Value, Error> {
        self.k.run_action(&self.ctx, "Quotation", id, action, params).await
    }
    async fn count(&self, sql: &'static str, bind: impl ToString) -> i64 {
        let mut tx = self.k.db.system_tx().await.unwrap();
        sqlx::query_scalar(sql).bind(self.tenant).bind(bind.to_string()).fetch_one(&mut *tx).await.unwrap()
    }
    /// What Sign does when a request ends, as `envelope::ended` shapes it: the request's own record (and for a signature its
    /// sealed PDF, kept with Sign's records) and the event a caller hears it by.
    async fn sign_ends(&self, request: Uuid, quotation: Uuid, status: &str, reason: Option<&str>) -> Option<Uuid> {
        let system = Ctx::system(self.tenant, self.k.registry.schema(self.tenant).await.unwrap());
        let mut tx = self.k.db.tenant_tx(self.tenant).await.unwrap();
        let mut sealed = None;
        let mut values = json!({"status": status});
        if status == "Completed" {
            let made = self.k.store_file(&system, Some(("SignRequest", request)), "sealed.pdf", "application/pdf", &pdf("Sealed", 3)).await.unwrap();
            sealed = Some(made["url"].clone());
            // Sign's own constraint: a request is Completed only with its sealed PDF and that file's digest (any digest stands in).
            values =
                json!({"status": status, "sealed_document": made["url"], "sealed_sha256": "0".repeat(64), "completed_at": chrono::Utc::now().to_rfc3339()});
        }
        self.k.set_values_tx(&system, &mut tx, "SignRequest", request, obj(values)).await.unwrap();
        let topic = format!("sign.request_{}", status.to_lowercase());
        let mut payload = json!({"request": request.to_string(), "number": "SIGN-1", "status": status, "reference_entity": "Quotation",
                                 "reference_id": quotation.to_string(), "sealed_document": sealed, "documents": []});
        if let Some(reason) = reason {
            payload["reason"] = json!(reason);
        }
        ferrum_kernel::outbox::enqueue(&mut tx, self.tenant, &topic, Some("SignRequest"), Some(request), payload).await.unwrap();
        tx.commit().await.unwrap();
        while self.k.dispatch_outbox_once().await.expect("dispatch") > 0 {}
        sealed.map(|s| file_of(&s))
    }
}

fn opener(url: &str) -> ferrum_kernel::vault::Opener {
    ferrum_kernel::vault::Opener {
        database_url: url.to_string(),
        file: "/nonexistent/root.key".into(),
        kdf: ferrum_kernel::vault::Kdf { m_kib: 64, t: 1, p: 1 },
        ..Default::default()
    }
}

#[test]
fn crm_beside_the_real_sign() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(16 << 20).build().unwrap();
    rt.block_on(async { tokio::spawn(scenario()).await.unwrap() });
}

async fn scenario() {
    let url = std::env::var("FERRUM_CRM_TEST_DATABASE_URL").unwrap_or_else(|_| "postgres://ferrum:ferrum@localhost:5432/ferrum_crm_test".into());
    let db = Db::connect(DbConfig { url: url.clone(), max_connections: 10, ..Default::default() }).await.expect("connect");
    sqlx::raw_sql("drop schema if exists vault cascade; drop schema if exists public cascade; create schema public;").execute(&db.pool).await.expect("reset");
    ferrum_kernel::vault::open(&db, opener(&url), false).await.expect("the vault");
    let mut packages = ferrum_domain::packages().expect("platform packages");
    packages.extend(ferrum_app_erp::packages().expect("ERP's packages"));
    // Without Mail: its connector (crm_comms) needs it, and is tested in mailbox_it.
    packages.extend(ferrum_app_crm::packages().expect("CRM's packages").into_iter().filter(|p| p.name() != "crm_comms"));
    // Without Payments: Sign's connector with it (sign_payments) needs it.
    packages.extend(ferrum_app_sign::packages().expect("Sign's packages").into_iter().filter(|p| p.name() != "sign_payments"));
    let mut hooks = HookRegistry::default();
    ferrum_domain::register(&mut hooks);
    hooks.app("erp", &[], ferrum_app_erp::register);
    let crm_packages: Vec<String> = ferrum_app_crm::packages().unwrap().iter().map(|p| p.name().to_string()).collect();
    hooks.app("crm", &crm_packages, ferrum_app_crm::register);
    hooks.own("crm", &crm_packages);
    let sign_packages: Vec<String> = ferrum_app_sign::packages().unwrap().iter().map(|p| p.name().to_string()).collect();
    hooks.app("sign", &sign_packages, ferrum_app_sign::register);
    hooks.own("sign", &sign_packages);
    for source in ferrum_app_erp::reports().into_iter().chain(ferrum_app_crm::reports()) {
        ferrum_domain::reports::add_source(source);
    }
    let settings = KernelSettings { public_url: Some("https://ferrum.test".into()), pdf_url: Some(fake_pdf_renderer().await), ..Default::default() };
    let k = Kernel::boot(db, Catalog::from_packages(packages).expect("catalog"), hooks, settings, None).await.expect("boot");
    k.set_file_store(Arc::new(MemFiles::default()));
    ferrum_domain::maintenance(&k).await.expect("maintenance");

    let signed = workspace(&k, "signed", &["crm", "crm_erp", "sign", "crm_sign"]).await;
    let plain = workspace(&k, "plain", &["crm", "crm_erp"]).await;
    signed.insert("SignSettings", json!({"sender_name": "Quotes Ltd"})).await;
    let to_quote = setup(&signed).await;
    let quote = quotation(&signed, &to_quote, "Ann", "ann@sign.test").await;
    sent_once_per_revision(&signed, quote).await;
    signed_is_accepted_with_its_pdf(&signed, quote).await;
    a_quote_no_longer_open_is_not_accepted(&signed, &to_quote).await;
    let to_quote = setup(&plain).await;
    no_button_without_the_package(&plain, &to_quote).await;
}

async fn workspace(k: &Arc<Kernel>, slug: &str, packages: &[&str]) -> U {
    let email = format!("admin@{slug}.test");
    let tenant = k
        .create_tenant(NewTenant {
            slug: slug.into(),
            name: format!("{slug} Ltd"),
            admin_email: email.clone(),
            admin_password: PASSWORD.into(),
            admin_name: None,
            packages: packages.iter().map(|p| p.to_string()).collect(),
            settings: Some(json!({"timezone": "Etc/UTC"})),
        })
        .await
        .expect("tenant");
    let session = k.login(slug, &email, PASSWORD).await.expect("login");
    U { k: k.clone(), ctx: k.load_ctx(tenant, session.user, Some(session.token_version), "it".into()).await.expect("ctx"), tenant }
}

/// A company and an item to quote.
async fn setup(u: &U) -> (Value, Value) {
    let inr = u.one("Currency", json!({"code": "INR"})).await;
    let company = u.insert("Company", json!({"company_name": "Quotes Ltd", "abbr": "QL", "default_currency": inr["id"]})).await;
    let group = u.one("ItemGroup", json!({"group_name": "Products"})).await;
    let nos = u.one("Uom", json!({"uom_name": "Nos"})).await;
    let item = u
        .insert("Item", json!({"item_code": "WIDGET", "item_name": "Widget", "item_group": group["id"], "stock_uom": nos["id"], "standard_rate": "100"}))
        .await;
    (company["id"].clone(), item["id"].clone())
}

/// A submitted, open quotation of one item for a new lead with `email`.
async fn quotation(u: &U, (company, item): &(Value, Value), first: &str, email: &str) -> Uuid {
    let lead = uid(&u.insert("Lead", json!({"first_name": first, "last_name": "Buyer", "email": email, "company": company})).await);
    let q = uid(&u
        .insert("Quotation", json!({"company": company, "party_type": "Lead", "lead": lead.to_string(), "items": [{"item": item, "qty": "2", "rate": "100"}]}))
        .await);
    u.k.submit(&u.ctx, "Quotation", q, None).await.expect("submit");
    assert_eq!(u.get("Quotation", q).await["status"], json!("Open"));
    q
}

/// The button makes one request for the quotation, to its lead, with the PDF made then, through Sign's operation at the gate
/// and under CRM's key; a second press while it is out is refused; once it ended without a signature a new request may go,
/// and an end of the first one heard late changes nothing.
async fn sent_once_per_revision(u: &U, quote: Uuid) {
    let said = u.act(quote, "send_for_signature", json!({})).await.expect("sent for signature");
    let first = said["sign_request"].as_str().unwrap().parse::<Uuid>().unwrap();
    let q = u.get("Quotation", quote).await;
    assert_eq!((q["signature_status"].clone(), q["sign_request"].clone()), (json!("Out for Signature"), json!(first.to_string())));
    let request = u.get("SignRequest", first).await;
    assert_eq!((request["reference_entity"].clone(), request["reference_id"].clone()), (json!("Quotation"), json!(quote.to_string())));
    assert_eq!(request["signers"][0]["email"], json!("ann@sign.test"), "to the quotation's own address");
    assert_eq!(request["send_on_create"], json!(true));
    let (path, sha) = (request["document"].clone(), request["source_sha256"].as_str().expect("the digest it was made with").to_string());
    let stored: String = {
        let mut tx = u.k.db.system_tx().await.unwrap();
        sqlx::query_scalar("select sha256 from file_object where tenant_id = $1 and id = $2")
            .bind(u.tenant)
            .bind(file_of(&path))
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    assert_eq!(sha, stored, "what is signed is what was made");
    // Made through Sign's operation as CRM, once per revision and request.
    let key = format!("crm:quote-sign:{quote}:1:first");
    assert_eq!(
        u.count("select count(*) from logic_effect where tenant_id = $1 and capability = 'sign.sign_request.create' and effect_key = $2", &key).await,
        1
    );
    assert_eq!(u.count("select count(*) from e_sign_request where tenant_id = $1 and reference_id = $2", quote).await, 1);
    let again = u.act(quote, "send_for_signature", json!({})).await.expect_err("not while it is out").to_string();
    assert!(again.contains("not available"), "{again}");
    assert_eq!(u.count("select count(*) from e_sign_request where tenant_id = $1 and reference_id = $2", quote).await, 1, "no second request");

    // Two presses that both found it unsent (the second read the quotation before the first committed; put back as it found
    // it): Sign is asked under the same key, which answers the first request again or refuses the other input, and either way
    // there is no second request.
    let mut tx = u.k.db.system_tx().await.unwrap();
    sqlx::query("update e_quotation set sign_request = null, signature_status = null where tenant_id = $1 and id = $2")
        .bind(u.tenant)
        .bind(quote)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let raced = u.act(quote, "send_for_signature", json!({})).await;
    assert_eq!(u.count("select count(*) from e_sign_request where tenant_id = $1 and reference_id = $2", quote).await, 1, "no second request: {raced:?}");
    let mut tx = u.k.db.system_tx().await.unwrap();
    sqlx::query("update e_quotation set sign_request = $3, signature_status = 'Out for Signature' where tenant_id = $1 and id = $2")
        .bind(u.tenant)
        .bind(quote)
        .bind(first)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // The customer declines: the quotation says so and may go again, as a request of its own.
    u.sign_ends(first, quote, "Declined", None).await;
    let q = u.get("Quotation", quote).await;
    assert_eq!(q["signature_status"], json!("Declined"));
    assert!(q["signature_note"].as_str().unwrap().contains("declined"), "{q:?}");
    assert_eq!(q["status"], json!("Open"), "a decline of the signature is not the quotation's rejection");
    let second = u.act(quote, "send_for_signature", json!({})).await.expect("sent again")["sign_request"].as_str().unwrap().parse::<Uuid>().unwrap();
    assert_ne!(second, first);
    let key = format!("crm:quote-sign:{quote}:1:{first}");
    assert_eq!(
        u.count("select count(*) from logic_effect where tenant_id = $1 and capability = 'sign.sign_request.create' and effect_key = $2", &key).await,
        1
    );
    assert_eq!(u.count("select count(*) from e_sign_request where tenant_id = $1 and reference_id = $2", quote).await, 2);
    // The first request signs after all (a late end of an old request): the quotation waits on the second, and changes nothing.
    u.sign_ends(first, quote, "Completed", None).await;
    let q = u.get("Quotation", quote).await;
    assert_eq!(
        (q["signature_status"].clone(), q["status"].clone(), q["signed_document"].clone()),
        (json!("Out for Signature"), json!("Open"), Value::Null),
        "{q:?}"
    );
    assert_eq!(q["sign_request"], json!(second.to_string()));
}

/// The second request is signed: the quotation is Accepted by the name it was sent to, with a copy of the sealed PDF of its
/// own; the same event again changes nothing.
async fn signed_is_accepted_with_its_pdf(u: &U, quote: Uuid) {
    let request = u.get("Quotation", quote).await["sign_request"].as_str().unwrap().parse::<Uuid>().unwrap();
    let sealed = u.sign_ends(request, quote, "Completed", None).await.expect("sealed");
    let q = u.get("Quotation", quote).await;
    assert_eq!((q["status"].clone(), q["answer"].clone(), q["signature_status"].clone()), (json!("Accepted"), json!("Accepted"), json!("Signed")), "{q:?}");
    assert_eq!(q["answer_name"], q["party_name"], "by the name it was sent to");
    assert!(q["answered_by"].is_null(), "the customer answered, not a person of the workspace");
    let copy = file_of(&q["signed_document"]);
    assert_ne!(copy, sealed, "a copy of the quotation's own");
    let ctx = Ctx::system(u.tenant, u.k.registry.schema(u.tenant).await.unwrap());
    assert_eq!(u.k.read_file(&ctx, copy).await.unwrap().2, u.k.read_file(&ctx, sealed).await.unwrap().2, "the same bytes");
    let on_quote = u.count("select count(*) from file_object where tenant_id = $1 and entity = 'Quotation' and id::text = $2", copy).await;
    assert_eq!(on_quote, 1, "attached to the quotation");
    // The event again (a repeat of delivery): nothing moves, no second copy.
    let answered = q["answered_at"].clone();
    u.sign_ends(request, quote, "Completed", None).await;
    let q = u.get("Quotation", quote).await;
    assert_eq!((q["answered_at"].clone(), file_of(&q["signed_document"])), (answered, copy));
    assert_eq!(u.count("select count(*) from file_object where tenant_id = $1 and entity = 'Quotation' and file_name = $2", "sealed.pdf").await, 1);
    let refused = u.act(quote, "send_for_signature", json!({})).await.expect_err("an accepted quotation is not sent again").to_string();
    assert!(refused.contains("not available"), "{refused}");
}

/// A quotation cancelled while it was out for signature keeps what it is when they sign: the signed PDF is on it and a
/// person decides.
async fn a_quote_no_longer_open_is_not_accepted(u: &U, to_quote: &(Value, Value)) {
    let quote = quotation(u, to_quote, "Bea", "bea@sign.test").await;
    let request = u.act(quote, "send_for_signature", json!({"to": "legal@bea.test"})).await.unwrap()["sign_request"].as_str().unwrap().parse::<Uuid>().unwrap();
    assert_eq!(u.get("SignRequest", request).await["signers"][0]["email"], json!("legal@bea.test"), "the address given wins");
    u.k.cancel(&u.ctx, "Quotation", quote, None).await.expect("cancelled");
    u.sign_ends(request, quote, "Completed", None).await;
    let q = u.get("Quotation", quote).await;
    assert_eq!((q["status"].clone(), q["signature_status"].clone(), q["answer"].clone()), (json!("Cancelled"), json!("Signed"), Value::Null), "{q:?}");
    assert!(q["signed_document"].is_string(), "the signed PDF is kept on it");
}

/// Without the package there is no button and no way to call it.
async fn no_button_without_the_package(u: &U, to_quote: &(Value, Value)) {
    let schema = u.k.registry.schema(u.tenant).await.unwrap();
    let entity = schema.entity("Quotation").expect("Quotation");
    assert!(!entity.def.actions.iter().any(|a| a.name == "send_for_signature"));
    assert!(!entity.def.fields.iter().any(|f| f.name == "signature_status"));
    let quote = quotation(u, to_quote, "Cy", "cy@sign.test").await;
    u.act(quote, "send_for_signature", json!({})).await.expect_err("there is no such action here");
}
