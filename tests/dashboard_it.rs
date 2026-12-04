//! The sales dashboard CRM ships (S8-A-CRM: `studio:` in packages/crm/package.yaml) against a real PostgreSQL
//! (`FERRUM_CRM_TEST_DATABASE_URL`) with Studio installed beside it: the items arrive as standard ones when Studio does, and
//! each person opens the dashboard with their own rights: a manager reads the team's figures, a sales user their own, and a
//! person the dashboard is not shared with does not find it.
//! Builds only once S8 is on the platform's main (`ferrum_studio` and the `studio:` key of a package).

use ferrum_kernel::tenant::NewTenant;
use ferrum_kernel::{Ctx, Db, DbConfig, Doc, Error, HookRegistry, Kernel, KernelSettings, ListQuery};
use ferrum_meta::Catalog;
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::Arc;
use uuid::Uuid;

const PASSWORD: &str = "Correct-Horse-9";

fn obj(v: Value) -> Doc {
    v.as_object().cloned().unwrap()
}
fn uid(doc: &Doc) -> Uuid {
    doc["id"].as_str().unwrap().parse().unwrap()
}
/// A figure as the dashboard gives it: decimal text, or a number for a count.
fn dec(v: &Value) -> Decimal {
    match v {
        Value::String(s) => Decimal::from_str(s).unwrap(),
        other => Decimal::from_str(&other.to_string()).unwrap_or_else(|_| panic!("not a figure: {other}")),
    }
}

struct W {
    k: Arc<Kernel>,
    tenant: Uuid,
}

impl W {
    async fn ctx(&self, email: &str) -> Ctx {
        let session = self.k.login("sales", email, PASSWORD).await.expect("login");
        self.k.load_ctx(self.tenant, session.user, Some(session.token_version), "it".into()).await.expect("ctx")
    }
    async fn text(&self, sql: &'static str) -> Vec<String> {
        let mut tx = self.k.db.tenant_tx(self.tenant).await.unwrap();
        let out: Vec<String> = sqlx::query_scalar(sql).bind(self.tenant).fetch_all(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        out
    }
    /// The widgets a person's dashboard shows, by their layout id.
    async fn board(&self, ctx: &Ctx, id: Uuid) -> BTreeMap<String, Value> {
        let data = ferrum_studio::builder::dashboard_read(&self.k, ctx, id, &Map::new(), true)
            .await
            .unwrap_or_else(|e| panic!("the dashboard for {}: {e:?}", ctx.email));
        data["items"].as_array().unwrap().iter().map(|i| (i["i"].as_str().unwrap().to_string(), i["widget"].clone())).collect()
    }
}

#[test]
fn crm_items_install_and_show_with_a_sales_users_rights() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(16 << 20).build().unwrap();
    rt.block_on(async { tokio::spawn(scenario()).await.unwrap() });
}

async fn scenario() {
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
    // Without Mail and Sign: their connectors need them and are tested in mailbox_it and sign_it.
    packages.extend(ferrum_app_crm::packages().expect("CRM's packages").into_iter().filter(|p| !["crm_comms", "crm_sign"].contains(&p.name())));
    packages.extend(ferrum_studio::packages().expect("Studio's packages"));
    let mut hooks = HookRegistry::default();
    ferrum_domain::register(&mut hooks);
    hooks.app("erp", &[], ferrum_app_erp::register);
    let crm_packages: Vec<String> = ferrum_app_crm::packages().unwrap().iter().map(|p| p.name().to_string()).collect();
    hooks.app("crm", &crm_packages, ferrum_app_crm::register);
    hooks.own("crm", &crm_packages);
    let studio: Vec<String> = ferrum_studio::packages().unwrap().iter().map(|p| p.name().to_string()).collect();
    hooks.app("studio", &studio, ferrum_studio::register).own("studio", &studio);
    for source in ferrum_app_erp::reports().into_iter().chain(ferrum_app_crm::reports()) {
        ferrum_domain::reports::add_source(source);
    }
    let k = Kernel::boot(db, Catalog::from_packages(packages).expect("catalog"), hooks, KernelSettings::default(), None).await.expect("boot");
    ferrum_domain::maintenance(&k).await.expect("maintenance");
    let tenant = k
        .create_tenant(NewTenant {
            slug: "sales".into(),
            name: "Sales Ltd".into(),
            admin_email: "admin@sales.test".into(),
            admin_password: PASSWORD.into(),
            admin_name: None,
            packages: vec!["crm".into(), "crm_erp".into()],
            settings: Some(json!({"timezone": "Etc/UTC"})),
        })
        .await
        .expect("tenant");
    let w = W { k: k.clone(), tenant };
    let admin = w.ctx("admin@sales.test").await;
    for (email, roles) in
        [("anna@sales.test", "Sales User"), ("ben@sales.test", "Sales User"), ("maria@sales.test", "Sales Manager"), ("pat@sales.test", "Marketing Manager")]
    {
        k.create_user(&admin, email, email, Some(PASSWORD), &[roles.to_string()], false).await.expect("user");
    }

    // ── the items arrive with Studio, as standard ones of the package
    assert!(admin.schema.entity("Dashboard").is_none(), "Studio is not installed yet");
    k.install_packages(tenant, &["studio".into()]).await.expect("Studio arrives with CRM's items: the install itself checks every one");
    let admin = w.ctx("admin@sales.test").await;
    let standard = w
        .text(
            "select label from e_number_card where tenant_id = $1 and is_standard and package = 'crm' union all select label from e_dashboard_chart where tenant_id = $1 and is_standard and package = 'crm' \
             union all select label from e_dashboard where tenant_id = $1 and is_standard and package = 'crm' order by 1",
        )
        .await;
    assert_eq!(standard.len(), 10, "four cards, five charts (one a matrix, one a table), one dashboard: {standard:?}");
    let board = Uuid::from_str(&w.text("select id::text from e_dashboard where tenant_id = $1 and label = 'CRM sales' and is_standard").await[0]).unwrap();

    // ── records: Anna has two open deals (1000, 500) and one won (700), Ben one open (300)
    let inr = k
        .list(&admin, "Currency", &ListQuery { filters: ferrum_kernel::query::parse_filters(&json!({"code": "INR"})).unwrap(), ..Default::default() })
        .await
        .unwrap()
        .rows
        .remove(0);
    k.insert(&admin, "Company", obj(json!({"company_name": "Sales Ltd", "abbr": "SL", "default_currency": inr["id"]}))).await.expect("company");
    let acme = uid(&k.insert(&admin, "Customer", obj(json!({"customer_name": "Acme"}))).await.expect("customer")).to_string();
    let anna = w.ctx("anna@sales.test").await;
    let ben = w.ctx("ben@sales.test").await;
    let deal = |who: &Ctx, title: &str, amount: &str| {
        let (k, who, acme, title, amount) = (k.clone(), who.clone(), acme.clone(), title.to_string(), amount.to_string());
        async move {
            let v = json!({"opportunity_from": "Customer", "customer": acme, "title": title, "amount": amount});
            uid(&k.insert(&who, "Opportunity", obj(v)).await.unwrap_or_else(|e| panic!("deal {title}: {e:?}")))
        }
    };
    deal(&anna, "Anna one", "1000").await;
    deal(&anna, "Anna two", "500").await;
    let won = deal(&anna, "Anna won", "700").await;
    k.update(&anna, "Opportunity", won, obj(json!({"status": "Won"})), None).await.expect("won");
    deal(&ben, "Ben one", "300").await;

    // ── each person's figures are their own (a sales user reads the deals they own, a manager the team's)
    let maria = w.ctx("maria@sales.test").await;
    let m = w.board(&maria, board).await;
    assert_eq!(dec(&m["pipeline"]["value"]), Decimal::from(1800), "the manager's open pipeline is everyone's: {m:?}");
    assert_eq!(dec(&m["open_deals"]["value"]), Decimal::from(3));
    assert_eq!(dec(&m["won"]["value"]), Decimal::from(700), "won this quarter");
    for shown in ["stages", "won_by_month", "lost", "matrix", "top"] {
        assert!(m.contains_key(shown), "{shown} is on the manager's dashboard: {:?}", m.keys());
    }
    let a = w.board(&anna, board).await;
    assert_eq!((dec(&a["pipeline"]["value"]), dec(&a["open_deals"]["value"])), (Decimal::from(1500), Decimal::from(2)), "Anna's own: {a:?}");
    let b = w.board(&ben, board).await;
    assert_eq!(dec(&b["pipeline"]["value"]), Decimal::from(300), "Ben's own");

    // ── a person it is not shared with does not find it
    let pat = w.ctx("pat@sales.test").await;
    let e = ferrum_studio::builder::dashboard_read(&k, &pat, board, &Map::new(), false).await.expect_err("not shared with Marketing");
    assert!(matches!(e, Error::NotFound(_)), "{e:?}");
}
