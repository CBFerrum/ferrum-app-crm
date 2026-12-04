//! Company details from a domain (CRM-14), through a connection the workspace describes (`crm_company_data`, off as
//! shipped, no provider named). The action only queues a job; the job asks the connection for the domain's details with
//! no transaction open, checks every field of the answer, and fills what is still empty on the record, as the person who
//! asked, in the transaction that writes it. Only a domain leaves.

use crate::lead::domain;
use async_trait::async_trait;
use ferrum_domain::util::{id, s};
use ferrum_kernel::connections::{self, Call};
use ferrum_kernel::jobs::{self, Job, JobHandler, NewJob};
use ferrum_kernel::{Ctx, Doc, Error, HookCtx, Kernel, Result};
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};
use std::str::FromStr;
use std::time::Duration;
use uuid::Uuid;

const KIND: &str = "crm.enrich";
const CONNECTION: &str = "crm_company_data";

/// The fields a look-up can fill, by what it is looked up for.
fn fillable(entity: &str) -> &'static [&'static str] {
    if entity == "Lead" {
        &["organization_name", "industry", "company_size", "annual_revenue", "website"]
    } else {
        &["industry", "company_size", "annual_revenue", "website"]
    }
}

fn empty(doc: &Doc, field: &str) -> bool {
    match doc.get(field) {
        None | Some(Value::Null) => true,
        Some(Value::String(t)) => t.trim().is_empty(),
        _ => false,
    }
}

/// The action (in the caller's transaction): refused unless switched on, the record has a domain to look up by and
/// something to fill; else a job is queued (one per record while one is queued or running) and its id answered.
pub(crate) async fn ask(hc: &mut HookCtx<'_>, entity: &'static str, doc: &Doc) -> Result<Value> {
    if crate::setting(hc.kernel, hc.ctx, hc.tx, "company_lookup").await?.and_then(|v| v.as_bool()) != Some(true) {
        return Err(Error::invalid("looking up company details is switched off in CRM Settings"));
    }
    let record = id(doc, "id").ok_or_else(|| Error::internal("record without id"))?;
    let mut by = domain(s(doc, "website"));
    if by.is_none() && entity == "Lead" {
        let at = s(doc, "email").and_then(|e| e.trim().rsplit_once('@').map(|(_, d)| d.trim().to_lowercase()));
        if let Some(at) = at {
            let saved = crate::setting(hc.kernel, hc.ctx, hc.tx, "public_mail_domains").await?;
            let shipped =
                hc.ctx.schema.entity("CrmSettings").and_then(|e| e.field("public_mail_domains")).and_then(|f| f.default.clone()).unwrap_or(Value::Null);
            let list = saved.as_ref().and_then(Value::as_str).or(shipped.as_str()).unwrap_or_default();
            if !list.lines().any(|l| l.trim().to_lowercase() == at) {
                by = domain(Some(at.as_str()));
            }
        }
    }
    let Some(by) = by else {
        return Err(Error::field("website", "give it a website, or an email at its organization's own domain, to look it up by"));
    };
    if fillable(entity).iter().all(|f| !empty(doc, f)) {
        return Err(Error::invalid("its company details are already filled in"));
    }
    let mut job = NewJob::new(KIND, json!({"entity": entity, "id": record, "domain": by}));
    job.dedupe_key = Some(format!("crm.enrich:{entity}:{record}"));
    let queued = jobs::enqueue(hc.tx, hc.ctx.tenant, Some(hc.ctx.user), job).await?;
    Ok(json!({"job": queued, "domain": by}))
}

/// The look-up job.
pub struct Enrich;

#[async_trait]
impl JobHandler for Enrich {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn title(&self) -> &'static str {
        "Company details look-up"
    }

    fn timeout(&self) -> Duration {
        Duration::from_secs(60)
    }

    async fn run(&self, k: &Kernel, job: &Job) -> Result<Value> {
        let tenant = job.tenant_id;
        let ctx = job.creator(k).await?;
        let (entity, record, by) = payload(&job.payload)?;
        // The outside call, with no transaction open. Its errors are returned as they come: a "later" is retried,
        // a refusal (off, no key, the provider's no) ends the job with nothing written.
        let out = connections::call(
            k,
            &Ctx::system_for(&ctx),
            Some("crm"),
            &Call {
                connection: CONNECTION.into(),
                operation: "lookup_company".into(),
                inputs: json!({"domain": by}),
                key: None,
                entity: Some(entity.into()),
                record: Some(record),
            },
        )
        .await?;
        let (industries, sizes) = {
            let options = |f: &str| ctx.schema.entity(entity).and_then(|e| e.field(f)).map(|f| f.options.clone()).unwrap_or_default();
            (options("industry"), options("company_size"))
        };
        let checked = check(&out, entity, &industries, &sizes);
        let mut tx = k.db.tenant_tx(tenant).await?;
        let rec = k.get_tx(&ctx, &mut tx, entity, record, true).await?;
        let open = entity != "Lead" || matches!(s(&rec, "status"), Some("New" | "Contacted" | "Qualified"));
        let patch: Doc = if open { checked.into_iter().filter(|(f, _)| empty(&rec, f)).collect() } else { Doc::new() };
        let filled: Vec<String> = patch.keys().cloned().collect();
        if !patch.is_empty() {
            k.update_tx(&ctx, &mut tx, entity, record, patch, None).await?;
            ferrum_kernel::audit::record(&mut tx, &ctx, entity, record, "enrich", None, json!({"domain": by, "filled": filled})).await?;
        }
        tx.commit().await?;
        Ok(json!({"filled": filled}))
    }
}

/// The payload, read strictly: nothing else runs a look-up.
fn payload(p: &Value) -> Result<(&'static str, Uuid, String)> {
    let entity = match p.get("entity").and_then(Value::as_str) {
        Some("Lead") => "Lead",
        Some("Prospect") => "Prospect",
        _ => return Err(Error::invalid("a look-up is for a lead or a prospect")),
    };
    let record = p.get("id").and_then(Value::as_str).and_then(|v| v.parse::<Uuid>().ok()).ok_or_else(|| Error::invalid("a look-up needs a record"))?;
    let by = p.get("domain").and_then(Value::as_str).ok_or_else(|| Error::invalid("a look-up needs a domain"))?;
    if domain(Some(by)).as_deref() != Some(by) {
        return Err(Error::invalid("a look-up needs a domain"));
    }
    Ok((entity, record, by.to_string()))
}

/// A short plain text: trimmed, not empty, at most 140 characters, no control character.
fn text(v: Option<&Value>) -> Option<String> {
    let t = v?.as_str()?.trim();
    (!t.is_empty() && t.chars().count() <= 140 && !t.chars().any(char::is_control)).then(|| t.to_string())
}

/// A whole number from a number or digits.
fn whole(v: Option<&Value>) -> Option<u64> {
    match v? {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0 && *f >= 0.0 && *f < 1e18).map(|f| f as u64)),
        Value::String(t) => {
            let t = t.trim();
            if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit()) { None } else { t.parse::<u64>().ok() }
        }
        _ => None,
    }
}

/// A decimal from a number or a numeric string.
fn decimal(v: Option<&Value>) -> Option<Decimal> {
    let t = match v? {
        Value::Number(n) => n.to_string(),
        Value::String(t) => t.trim().to_string(),
        _ => return None,
    };
    Decimal::from_str(&t).or_else(|_| Decimal::from_scientific(&t)).ok()
}

/// The option whose range holds `n`: "a-b" holds a to b, "n+" holds n and above.
pub(crate) fn size_of(n: u64, options: &[String]) -> Option<&str> {
    options.iter().map(String::as_str).find(|o| {
        let o = o.trim();
        if let Some(from) = o.strip_suffix('+') {
            from.trim().parse::<u64>().is_ok_and(|a| n >= a)
        } else if let Some((a, b)) = o.split_once('-') {
            matches!((a.trim().parse::<u64>(), b.trim().parse::<u64>()), (Ok(a), Ok(b)) if (a..=b).contains(&n))
        } else {
            false
        }
    })
}

/// What the provider's answer holds that passes, by CRM's field name: the answer is outside input and nothing in it is
/// trusted. Options and ranges are the schema's; anything else in the answer is ignored.
pub(crate) fn check(out: &Value, entity: &str, industries: &[String], sizes: &[String]) -> Map<String, Value> {
    let mut ok = Map::new();
    if entity == "Lead"
        && let Some(name) = text(out.get("name"))
    {
        ok.insert("organization_name".into(), json!(name));
    }
    if let Some(t) = text(out.get("industry"))
        && let Some(option) = industries.iter().find(|o| o.eq_ignore_ascii_case(&t))
    {
        ok.insert("industry".into(), json!(option));
    }
    if let Some(n) = whole(out.get("employees")).filter(|n| (1..=100_000_000).contains(n))
        && let Some(size) = size_of(n, sizes)
    {
        ok.insert("company_size".into(), json!(size));
    }
    if let Some(r) = decimal(out.get("annual_revenue")).filter(|r| !r.is_sign_negative() && *r <= Decimal::from(1_000_000_000_000_000u64)) {
        ok.insert("annual_revenue".into(), json!(r.normalize().to_string()));
    }
    if let Some(w) = text(out.get("website")).filter(|w| (w.starts_with("https://") || w.starts_with("http://")) && domain(Some(w.as_str())).is_some()) {
        ok.insert("website".into(), json!(w));
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes() -> Vec<String> {
        ["1-10", "11-50", "51-200", "201-500", "501-1000", "1001+"].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn sizes_are_read_from_the_options() {
        let o = sizes();
        let of = |n| size_of(n, &o);
        assert_eq!(
            (of(1), of(50), of(51), of(1000), of(1001), of(5_000_000)),
            (Some("1-10"), Some("11-50"), Some("51-200"), Some("501-1000"), Some("1001+"), Some("1001+"))
        );
        assert_eq!(of(0), None);
    }

    #[test]
    fn what_the_provider_says_is_checked() {
        let industries = vec!["Manufacturing".to_string(), "Retail".to_string()];
        let bad = json!({"name": "x".repeat(500), "industry": "Not An Option", "employees": "many", "annual_revenue": -5, "website": "javascript:alert(1)", "extra": {"x": 1}});
        assert!(check(&bad, "Lead", &industries, &sizes()).is_empty());
        let good = json!({"name": " Acme Corp ", "industry": "manufacturing", "employees": "180", "annual_revenue": "25000000.50", "website": "https://acme.test", "extra": 1});
        let c = check(&good, "Lead", &industries, &sizes());
        assert_eq!(
            Value::Object(c),
            json!({"organization_name": "Acme Corp", "industry": "Manufacturing", "company_size": "51-200", "annual_revenue": "25000000.5", "website": "https://acme.test"})
        );
        assert!(!check(&good, "Prospect", &industries, &sizes()).contains_key("organization_name"), "a prospect's name stays");
        for control in [json!({"name": "A\u{0}B"}), json!({"name": "A\nB"}), json!({"name": "   "})] {
            assert!(check(&control, "Lead", &industries, &sizes()).is_empty());
        }
        assert!(check(&json!({"employees": 100_000_001u64, "annual_revenue": "1e16"}), "Lead", &industries, &sizes()).is_empty());
    }

    #[test]
    fn the_payload_is_read_strictly() {
        let id = Uuid::now_v7();
        assert!(payload(&json!({"entity": "Lead", "id": id, "domain": "acme.test"})).is_ok());
        for bad in [
            json!({"entity": "Customer", "id": id, "domain": "acme.test"}),
            json!({"entity": "Lead", "id": "nope", "domain": "acme.test"}),
            json!({"entity": "Lead", "id": id, "domain": "https://www.Acme.test/x"}),
            json!({"entity": "Lead", "id": id}),
        ] {
            assert!(payload(&bad).is_err(), "{bad}");
        }
    }
}
