//! CRM called by another system (design A11, slice CRM-API): a secret key narrowed to the app `crm` reaches CRM's operations at the
//! capability door and no operation of another app, though CRM is built on ERP. CRM has no customer-facing operation: this is a proof,
//! no product code. Written against the platform's A11 context (`Ctx.client`, API-K1 and API-3b: the narrowing `apps` of a key and of an
//! integration); it builds once that is on the platform's main. Through `Kernel::invoke`, as the other apps' API tests go (the door's
//! own tests are the platform's).
//!
//! Against a real PostgreSQL (`FERRUM_CRM_TEST_DATABASE_URL`).

use ferrum_kernel::capability::Invocation;
use ferrum_kernel::ctx::{Client, ClientKind};
use ferrum_kernel::tenant::NewTenant;
use ferrum_kernel::{Ctx, Db, DbConfig, Doc, Error, HookRegistry, Kernel, KernelSettings, ListQuery};
use ferrum_meta::Catalog;
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

const PASSWORD: &str = "Correct-Horse-9";

fn obj(v: Value) -> Doc {
    v.as_object().cloned().unwrap()
}

async fn boot() -> Arc<Kernel> {
    let url = std::env::var("FERRUM_CRM_TEST_DATABASE_URL").unwrap_or_else(|_| "postgres://ferrum:ferrum@localhost:5432/ferrum_crm_test".into());
    let db = Db::connect(DbConfig { url: url.clone(), max_connections: 10, ..Default::default() }).await.expect("connect");
    sqlx::raw_sql("drop schema if exists vault cascade; drop schema if exists public cascade; create schema public;").execute(&db.pool).await.expect("reset");
    let opener = ferrum_kernel::vault::Opener {
        database_url: url,
        file: "/nonexistent/root.key".into(),
        kdf: ferrum_kernel::vault::Kdf { m_kib: 64, t: 1, p: 1 },
        ..Default::default()
    };
    ferrum_kernel::vault::open(&db, opener, false).await.expect("the vault");
    let mut packages = ferrum_domain::packages().expect("platform packages");
    packages.extend(ferrum_app_erp::packages().expect("ERP's packages"));
    // Without Mail and Sign: their connectors need them (mailbox_it and sign_it).
    packages.extend(ferrum_app_crm::packages().expect("CRM's packages").into_iter().filter(|p| !["crm_comms", "crm_sign"].contains(&p.name())));
    let mut hooks = HookRegistry::default();
    ferrum_domain::register(&mut hooks);
    hooks.app("erp", &[], ferrum_app_erp::register);
    let crm_packages: Vec<String> = ferrum_app_crm::packages().unwrap().iter().map(|p| p.name().to_string()).collect();
    hooks.app("crm", &crm_packages, ferrum_app_crm::register);
    hooks.own("crm", &crm_packages);
    for source in ferrum_app_erp::reports().into_iter().chain(ferrum_app_crm::reports()) {
        ferrum_domain::reports::add_source(source);
    }
    let k = Kernel::boot(db, Catalog::from_packages(packages).expect("catalog"), hooks, KernelSettings::default(), None).await.expect("boot");
    ferrum_domain::maintenance(&k).await.expect("maintenance");
    k
}

/// `who`'s context as a secret key narrowed to `apps` makes it (A11 §2.6.1): the owner's rights, at the capability door only.
fn narrowed(who: &Ctx, apps: &[&str]) -> Ctx {
    let mut c = who.clone();
    c.client = Some(Client {
        kind: ClientKind::Secret,
        key: Uuid::now_v7(),
        audience: "server".into(),
        apps: Some(apps.iter().map(|a| a.to_string()).collect()),
        operations: None,
        handles: vec![],
        net: None,
        zone_limit: None,
    });
    c
}

fn forbidden<T: std::fmt::Debug>(r: Result<T, Error>, what: &str) {
    assert!(matches!(&r, Err(Error::Forbidden(_)) | Err(Error::Refused { .. })), "{what} is refused to a key narrowed to CRM: {r:?}");
}

#[test]
fn crm_called_by_another_system() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(16 << 20).build().unwrap();
    rt.block_on(async { tokio::spawn(scenario()).await.unwrap() });
}

async fn scenario() {
    let k = boot().await;
    let tenant = k
        .create_tenant(NewTenant {
            slug: "api".into(),
            name: "Api Ltd".into(),
            admin_email: "admin@api.test".into(),
            admin_password: PASSWORD.into(),
            admin_name: None,
            packages: vec!["crm".into(), "crm_erp".into()],
            settings: Some(json!({"timezone": "Etc/UTC"})),
        })
        .await
        .expect("tenant");
    let session = k.login("api", "admin@api.test", PASSWORD).await.expect("login");
    let admin = k.load_ctx(tenant, session.user, Some(session.token_version), "it".into()).await.expect("ctx");
    let inr = k
        .list(&admin, "Currency", &ListQuery { filters: ferrum_kernel::query::parse_filters(&json!({"code": "INR"})).unwrap(), ..Default::default() })
        .await
        .unwrap()
        .rows
        .remove(0);
    let company = k.insert(&admin, "Company", obj(json!({"company_name": "Api Ltd", "abbr": "AL", "default_currency": inr["id"]}))).await.expect("company");
    let anna_id =
        k.create_user(&admin, "anna@api.test", "Anna", Some(PASSWORD), &["Sales User".to_string(), "Accounts User".to_string()], false).await.expect("user");
    let anna = k.load_ctx(tenant, anna_id, None, "it".into()).await.expect("ctx");
    let key = narrowed(&anna, &["crm"]);

    // a_persons_key_narrowed_to_crm_reaches_no_erp_operation
    let made = k
        .invoke(
            &key,
            Invocation::new(
                "crm.lead.create",
                json!({"values": {"first_name": "Kim", "last_name": "Caller", "email": "kim@caller.test", "company": company["id"]}}),
            )
            .key("api-lead-1"),
        )
        .await
        .expect("a lead through CRM's operation");
    assert!(made.result["id"].is_string(), "{made:?}");
    forbidden(
        k.invoke(&key, Invocation::new("selling.sales_invoice.create", json!({"values": {"company": company["id"]}})).key("api-invoice-1")).await,
        "an invoice, an operation of ERP's selling",
    );
    // the same person, not narrowed, may (their own role reaches it): the narrowing is what refuses
    assert!(k.list(&key, "Lead", &ListQuery::default()).await.is_err(), "a narrowed key passes only the capability door: no records list");
    assert!(k.list(&anna, "Lead", &ListQuery::default()).await.is_ok(), "the person themselves reads their leads");
}

/// An integration an administrator made with `apps: [crm]` (API-3b) calls CRM's list and not accounting's.
#[test]
#[ignore = "needs Ferrum API-3b"]
fn an_integration_key_narrowed_to_crm_reaches_crm_and_not_accounting() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(16 << 20).build().unwrap();
    rt.block_on(async { tokio::spawn(integration()).await.unwrap() });
}

async fn integration() {
    let k = boot().await;
    let tenant = k
        .create_tenant(NewTenant {
            slug: "api".into(),
            name: "Api Ltd".into(),
            admin_email: "admin@api.test".into(),
            admin_password: PASSWORD.into(),
            admin_name: None,
            packages: vec!["crm".into(), "crm_erp".into()],
            settings: Some(json!({"timezone": "Etc/UTC"})),
        })
        .await
        .expect("tenant");
    let session = k.login("api", "admin@api.test", PASSWORD).await.expect("login");
    let admin = k.load_ctx(tenant, session.user, Some(session.token_version), "it".into()).await.expect("ctx");
    // An integration: a service account whose role the administrator edits (design A11 §2.6.1), its key narrowed to the app.
    let id = k.ensure_service_account(&admin, "crm-sync@integrations.ferrum.invalid", "CRM sync", "Integration: CRM sync").await.expect("the integration");
    let acting = k.load_ctx(tenant, id, None, "it".into()).await.expect("ctx");
    let key = narrowed(&acting, &["crm"]);
    let listed = k.invoke(&key, Invocation::new("crm.opportunity.list", json!({}))).await.expect("CRM's list");
    assert!(listed.result["rows"].is_array(), "{listed:?}");
    forbidden(k.invoke(&key, Invocation::new("accounts.journal_entry.list", json!({}))).await, "an operation of accounting");
}
