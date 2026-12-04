//! CRM: leads, opportunities and pipeline, prospects, campaigns, activities and quotations, over
//! the platform's contacts, customers and items.
//!
//! Quotations are priced by ERP's pricing (`ferrum_app_erp::pricing`, whether or not a workspace
//! has ERP). With ERP, the `crm_erp` connector package adds their taxes and turns them into sales
//! orders; the orders' quantities flow back onto the quotation lines and win the opportunity behind them. Leads, opportunities, activities and quotations are also owned by the user named
//! in `assigned_to` (`owner_fields`), so own-records permissions cover what is assigned to a rep.

mod accounts;
mod activity;
mod assign;
mod commission;
mod consent;
mod enrich;
mod filing;
mod forecast;
mod keys;
mod lead;
mod opportunity;
mod pipeline;
mod quotation;
mod quote_sign;
mod record_type;
mod remind;
mod reports;
mod score;
mod sequence;
mod targets;
mod timeline;

use ferrum_domain::reports::ReportSource;
use ferrum_domain::util::{find, id, s, sys};
use ferrum_kernel::{Doc, Error, Filter, HookCtx, HookRegistry, Kernel, Result, Tx};
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

/// Registers this app's document hooks. The connector's `SalesOrder` and `SalesInvoice` hooks run
/// only where `crm_erp` is installed, after the selling hooks.
///
/// Call it inside the platform's registration of the app, `hooks.app("crm", …)`: it takes its own handle there, which
/// calls Mail's operation for a sequence's mail (`keys.rs`).
pub fn register(hooks: &mut HookRegistry) {
    let site: Arc<dyn ferrum_kernel::Site> = Arc::new(remind::CrmSite);
    keys::remember(&site, hooks.vault());
    hooks
        .register("Lead", Arc::new(lead::LeadHook))
        .register("Opportunity", Arc::new(opportunity::OpportunityHook))
        .register("Quotation", Arc::new(quotation::QuotationHook))
        .register("Activity", Arc::new(activity::ActivityHook))
        .register("SalesPipeline", Arc::new(pipeline::PipelineHook))
        .register("SalesStage", Arc::new(pipeline::StageHook))
        .register("LeadAssignmentRule", Arc::new(assign::RuleHook))
        .register("Territory", Arc::new(accounts::TerritoryHook))
        .register("SalesTeam", Arc::new(accounts::SalesTeamHook))
        .register("AccountContact", Arc::new(accounts::AccountContactHook))
        .register("SalesTarget", Arc::new(targets::TargetHook))
        .register("LeadScoringRule", Arc::new(score::RuleHook))
        .register("SequenceEnrolment", Arc::new(sequence::EnrolmentHook))
        .register("ForecastSubmission", Arc::new(forecast::SubmissionHook))
        .register("RecordType", Arc::new(record_type::TypeHook))
        .register("Prospect", Arc::new(accounts::ProspectHook))
        .register("CommissionPlan", Arc::new(commission::PlanHook))
        .register("CommissionStatement", Arc::new(commission::StatementHook));
    // On the platform's contacts, only where CRM is installed.
    hooks.scoped(&["crm".to_string()], |h| {
        h.register("Contact", Arc::new(accounts::ContactHook));
    });
    hooks.add_job_handler(Arc::new(enrich::Enrich));
    hooks.add_site("crm", site);
    hooks.add_personal_held(Arc::new(consent::ConsentHeld));
    hooks.add_event_sink(Arc::new(accounts::Departures));
    // Mail's communications, hosted-mailbox messages and calendar events, filed on the people they are with (filing.rs).
    hooks.add_event_sink(Arc::new(filing::Filing));
    hooks.add_personal_held(Arc::new(filing::FiledMailHeld));
    // A quotation sent for signature hears what Sign says of its request, only where the package with Sign is installed.
    hooks.scoped(&[quote_sign::PACKAGE.to_string()], |h| {
        h.add_event_sink(Arc::new(quote_sign::SignEvents));
    });
    hooks.scoped(&[CONNECTOR_PACKAGE.to_string()], |h| {
        h.register("SalesOrder", Arc::new(quotation::SalesOrderHook)).register("SalesInvoice", Arc::new(quotation::SalesInvoiceHook));
    });
}

/// The connector with ERP's package.
pub const CONNECTOR_PACKAGE: &str = "crm_erp";

/// The timeline of a lead, contact, prospect, customer or deal for the caller (the app's
/// `GET /api/app/crm/timeline/{entity}/{id}`, whose shape `timeline.rs` describes): `query` is the
/// request's query (`kinds`, `before`, `before_id`, `limit`).
pub async fn timeline(k: &Kernel, ctx: &ferrum_kernel::Ctx, entity: &str, record: Uuid, query: &serde_json::Map<String, Value>) -> Result<Value> {
    timeline::timeline(k, ctx, entity, record, &timeline::Query::parse(query)?).await
}

/// This package's reports.
pub fn reports() -> Vec<Arc<dyn ReportSource>> {
    vec![Arc::new(reports::CrmReports)]
}

/// Periodic upkeep of one workspace (the platform runs it about once a minute, on whichever replica is free; every step
/// is idempotent and safe to run concurrently). A failing step is logged and does not stop the others; the first error
/// is returned.
pub async fn maintenance(k: &Kernel, tenant: uuid::Uuid) -> Result<()> {
    let mut first_error: Option<Error> = None;
    match quotation::expire(k, tenant).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(%tenant, expired = n, "quotations expired"),
        Err(e) => {
            tracing::warn!(%tenant, "quotation expiry failed: {e}");
            first_error.get_or_insert(e);
        }
    }
    match remind::remind(k, tenant).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(%tenant, told = n, "CRM reminders"),
        Err(e) => {
            tracing::warn!(%tenant, "CRM reminders failed: {e}");
            first_error.get_or_insert(e);
        }
    }
    if let Err(e) = score::rescore(k, tenant).await {
        tracing::warn!(%tenant, "CRM lead scores failed: {e}");
        first_error.get_or_insert(e);
    }
    if let Err(e) = filing::finish(k, tenant).await {
        tracing::warn!(%tenant, "meetings were not finished: {e}");
        first_error.get_or_insert(e);
    }
    match sequence::run_tenant(k, tenant).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(%tenant, steps = n, "sequence steps ran"),
        Err(e) => {
            tracing::warn!(%tenant, "sequence steps failed: {e}");
            first_error.get_or_insert(e);
        }
    }
    match forecast::snapshot(k, tenant).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(%tenant, snapshots = n, "forecasts snapshotted"),
        Err(e) => {
            tracing::warn!(%tenant, "forecast snapshots failed: {e}");
            first_error.get_or_insert(e);
        }
    }
    first_error.map_or(Ok(()), Err)
}

/// The notification kinds app.yaml declares (`shell.notification`), with the defaults it declares.
pub const ASSIGNED: &str = "crm.assigned";
pub const ACTIVITY_OVERDUE: &str = "crm.activity_overdue";
pub const LEAD_UNTOUCHED: &str = "crm.lead_untouched";
pub const DEAL_QUIET: &str = "crm.deal_quiet";
pub const DEAL_NO_STEP: &str = "crm.deal_no_step";

/// The active user signing in with `email`.
pub(crate) async fn active_user(tx: &mut Tx, tenant: Uuid, email: &str) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar("select id from app_user where tenant_id = $1 and email = $2::citext and is_active")
        .bind(tenant)
        .bind(email)
        .fetch_optional(&mut **tx)
        .await?)
}

/// A notification of `kind` about a record to the active user signing in with `email`, the way they
/// chose for that kind (in the bar, and by email for an assignment, unless they chose otherwise).
/// False when there is no such user: the record's owner left, and nobody is told.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn tell(
    tx: &mut Tx,
    tenant: Uuid,
    email: &str,
    kind: &str,
    title: &str,
    body: Option<&str>,
    entity: &str,
    record: Option<Uuid>,
) -> Result<bool> {
    let Some(user) = active_user(tx, tenant, email).await? else { return Ok(false) };
    let default = ferrum_kernel::notify::declared_default(if kind == ASSIGNED { &["inapp", "email"] } else { &["inapp"] });
    ferrum_kernel::notify::send_kind(tx, tenant, user, kind, default, title, body, Some(entity), record).await?;
    Ok(true)
}

/// CRM Settings as saved (the one record, or nothing when it never was): a field of it, or `None` for the default.
pub(crate) async fn setting(k: &Kernel, ctx: &ferrum_kernel::Ctx, tx: &mut Tx, field: &str) -> Result<Option<Value>> {
    let found = k.find_tx(&sys(ctx), tx, "CrmSettings", &[], None, 1).await?;
    Ok(found.into_iter().next().and_then(|r| r.get(field).cloned()).filter(|v| !v.is_null()))
}

/// "First Last" from the parts that are present.
pub(crate) fn person_name(first: Option<&str>, last: Option<&str>) -> String {
    [first, last].into_iter().flatten().map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A record by id, read with engine rights; `None` when absent (link validation reports bad ids).
pub(crate) async fn lookup(hc: &mut HookCtx<'_>, entity: &str, record: Option<Uuid>) -> Result<Option<Doc>> {
    let Some(record) = record else { return Ok(None) };
    match hc.kernel.get_tx(&sys(hc.ctx), hc.tx, entity, record, false).await {
        Ok(doc) => Ok(Some(doc)),
        Err(Error::NotFound(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The saved version of the document being validated (`None` while it is being created).
pub(crate) async fn stored(hc: &mut HookCtx<'_>, doc: &Doc) -> Result<Option<Doc>> {
    let entity = hc.entity.def.name.clone();
    lookup(hc, &entity, id(doc, "id")).await
}

/// The assignee must be an active user: an unknown address would leave the record owned by
/// nobody. Checked when it is set or changed, so a later deactivation does not block edits.
pub(crate) async fn check_assignee(hc: &mut HookCtx<'_>, doc: &Doc, old: Option<&Doc>) -> Result<()> {
    let email = s(doc, "assigned_to");
    // Engine contexts (automations, imports) carry a placeholder address of their own.
    if hc.ctx.is_system || old.is_some_and(|o| s(o, "assigned_to") == email) {
        return Ok(());
    }
    let Some(email) = email else { return Ok(()) };
    let active: bool = sqlx::query_scalar("select exists(select 1 from app_user where tenant_id = $1 and email = $2::citext and is_active)")
        .bind(hc.ctx.tenant)
        .bind(email)
        .fetch_one(&mut **hc.tx)
        .await?;
    if active { Ok(()) } else { Err(Error::field("assigned_to", format!("{email} is not an active user"))) }
}

/// The `lost_reason` action parameter (a Lost Reason id or its name), if given.
pub(crate) async fn lost_reason(hc: &mut HookCtx<'_>, params: &Value) -> Result<Option<Uuid>> {
    let Some(raw) = params.get("lost_reason").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()) else { return Ok(None) };
    let filter = match raw.parse::<Uuid>() {
        Ok(u) => Filter::eq("id", u.to_string()),
        Err(_) => Filter::eq("reason", raw),
    };
    let found = find(hc.kernel, hc.ctx, hc.tx, "LostReason", vec![filter], None, 1).await?;
    found.first().and_then(|r| id(r, "id")).map(Some).ok_or_else(|| Error::field("lost_reason", format!("'{raw}' is not a lost reason")))
}

include!(concat!(env!("OUT_DIR"), "/packages.rs"));
include!(concat!(env!("OUT_DIR"), "/ui.rs"));

/// This app's manifest (`app.yaml`).
pub const MANIFEST: &str = include_str!("../app.yaml");

/// The manifest of the connector app with ERP (`connectors/erp/app.yaml`): its package is
/// `crm_erp`, its code this crate's. It ships with CRM.
pub const CONNECTOR_MANIFEST: &str = include_str!("../connectors/erp/app.yaml");

/// The manifest of the connector app with Mail (`connectors/comms/app.yaml`): its package is `crm_comms`, its code this
/// crate's. It ships with CRM.
pub const CONNECTOR_COMMS_MANIFEST: &str = include_str!("../connectors/comms/app.yaml");

/// The manifest of the connector app with Sign (`connectors/sign/app.yaml`): its package is `crm_sign`, its code this
/// crate's. It ships with CRM.
pub const CONNECTOR_SIGN_MANIFEST: &str = include_str!("../connectors/sign/app.yaml");

/// This app's metadata packages, embedded at build time.
pub fn packages() -> std::result::Result<Vec<ferrum_meta::Package>, ferrum_meta::MetaError> {
    ferrum_meta::catalog::load_embedded(EMBEDDED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn person_names() {
        assert_eq!(person_name(Some(" Jane "), Some("Doe")), "Jane Doe");
        assert_eq!(person_name(None, Some("Doe")), "Doe");
        assert_eq!(person_name(Some(""), None), "");
    }

    #[test]
    fn the_interface_is_a_release_the_platform_takes() {
        let m = ferrum_apps::AppManifest::parse(MANIFEST).expect("app.yaml");
        assert_eq!(m.routes(), vec![("crm".to_string(), vec![])]);
        let files = UI.iter().map(|(p, b)| (p.to_string(), b.to_vec())).collect();
        let ui = ferrum_apps::ui::prepare("crm", files).expect("ui/dist is an interface release");
        assert!(UI.iter().any(|(p, _)| *p == "index.html") && !UI.iter().any(|(p, _)| p.starts_with('.')), "{}", ui.digest);
        ferrum_apps::AppManifest::parse(CONNECTOR_MANIFEST).expect("connectors/erp/app.yaml");
        ferrum_apps::AppManifest::parse(CONNECTOR_COMMS_MANIFEST).expect("connectors/comms/app.yaml");
        ferrum_apps::AppManifest::parse(CONNECTOR_SIGN_MANIFEST).expect("connectors/sign/app.yaml");
    }

    #[test]
    fn it_declares_the_notifications_it_sends() {
        let m = ferrum_apps::AppManifest::parse(MANIFEST).expect("app.yaml");
        let declared: Vec<String> = m.contributes["shell.notification"].iter().filter_map(|n| n["id"].as_str()).map(|i| format!("crm.{i}")).collect();
        assert_eq!(declared, [ASSIGNED, ACTIVITY_OVERDUE, LEAD_UNTOUCHED, DEAL_QUIET, DEAL_NO_STEP]);
        assert_eq!(m.contributes["shell.work"][0]["endpoint"], "/api/app/crm/work");
    }

    #[test]
    fn its_menu_and_create_menu_reach_everything() {
        let m = ferrum_apps::AppManifest::parse(MANIFEST).expect("app.yaml");
        let creates: Vec<&str> = m.contributes["shell.create"].iter().filter_map(|c| c["entity"].as_str()).collect();
        assert_eq!(creates, ["Lead", "Opportunity", "Contact", "Quotation", "Activity"]);
        let crm = packages().expect("packages").into_iter().find(|p| p.manifest.package == "crm").expect("crm");
        let items = &crm.manifest.modules[0].items;
        for item in [
            "ProductRule",
            "SalesPipeline",
            "BuyingRole",
            "report:campaign_attribution",
            "Customer",
            "LeadAssignmentRule",
            "CrmSettings",
            "report:win_rate",
            "report:sales_cycle",
            "report:lost_reasons",
            "report:activity_by_person",
            "CommissionPlan",
            "CommissionStatement",
        ] {
            assert!(items.iter().any(|i| i == item), "{item} in CRM's menu");
        }
    }
}
