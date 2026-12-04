//! A quotation sent for signature through Sign (package `crm_sign`). The button makes the quotation's PDF
//! (`documents::generate`, kept beside the earlier ones: Send to Customer replaces only its own, and a request in flight may still
//! name one; its SHA-256 is given to Sign so that what is signed is what was made) and asks Sign for a request
//! about the quotation, to the person it is addressed to, through Sign's own operation at the platform's gate (CRM's handle,
//! `keys.rs`), in this transaction, once per revision and request. Sign sends it within the minute. What Sign says
//! when the request ends (its events `sign.request_*`) is heard by the sink below: signed, the sealed PDF is copied onto the
//! quotation and the quotation is Accepted as when the customer accepts on their link; declined, expired, voided or
//! failed, the quotation says so and may be sent again. Only the request the quotation waits on is heard, once.

use crate::quotation::answer;
use async_trait::async_trait;
use ferrum_domain::util::{id, s, sys};
use ferrum_kernel::capability::Invocation;
use ferrum_kernel::documents::{Generate, generate};
use ferrum_kernel::outbox::Event;
use ferrum_kernel::{Ctx, Doc, Error, EventSink, HookCtx, Kernel, Result};
use serde_json::{Value, json};
use uuid::Uuid;

/// The package that gives the quotation its button; the sink and the action exist only where it is installed.
pub(crate) const PACKAGE: &str = "crm_sign";
/// Sign's operation for a request about a record (the `uses` of the package `crm_sign`).
const CREATE: &str = "sign.sign_request.create";
/// The quotation's own document, as Send to Customer makes it.
const TEMPLATE: &str = "crm.quotation_document";
/// What the quotation says while the request is out.
const OUT: &str = "Out for Signature";

/// Where the request goes: the address given, else the quotation's contact's, lead's, prospect's or customer's, in the
/// order Send to Customer reads them.
async fn address(hc: &mut HookCtx<'_>, q: &Doc, params: &Value) -> Result<String> {
    if let Some(given) = params.get("to").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()) {
        return Ok(given.to_string());
    }
    let sctx = sys(hc.ctx);
    for (entity, field) in [("Contact", "contact"), ("Lead", "lead"), ("Prospect", "prospect"), ("Customer", "customer")] {
        if let Some(record) = id(q, field) {
            let found = hc.kernel.get_tx(&sctx, hc.tx, entity, record, false).await?;
            if let Some(email) = s(&found, "email").filter(|e| !e.is_empty()) {
                return Ok(email.to_string());
            }
        }
    }
    Err(Error::invalid("there is no address to send it to: choose one, or give the contact or the customer one"))
}

/// The action `send_for_signature`: one request to Sign for this revision of the quotation, and the quotation says it is out.
pub(crate) async fn send(hc: &mut HookCtx<'_>, q: &Doc, params: &Value) -> Result<Value> {
    let qid = id(q, "id").ok_or_else(|| Error::internal("quotation without id"))?;
    // Sign signs PDFs, and the file made here cannot be read back until this commits, so it is checked now what it will be.
    if !hc.kernel.pdf_enabled() {
        return Err(Error::invalid(
            "Sign signs PDFs, and this server has no PDF service (FERRUM_PDF_URL): set it up, or send the quotation as it is with Send to Customer",
        ));
    }
    let email = address(hc, q, params).await?;
    let number = s(q, "number").unwrap_or_default();
    let made = generate(
        hc.kernel,
        hc.tx,
        hc.ctx,
        &Generate { template: TEMPLATE.into(), record: qid, name: Some(format!("Quotation {number}")), ..Default::default() },
    )
    .await?;
    let mut values = json!({
        "title": format!("Quotation {number}"),
        "message": format!("Please sign quotation {number}"),
        "document": made.url,
        "source_sha256": made.sha256,
        "signers": [{"role": "Customer", "name": s(q, "party_name"), "email": email, "signing_order": 1}],
        "reference_entity": "Quotation",
        "reference_id": qid.to_string(),
        "send_on_create": true,
        "verify_identity": "Email Code",
    });
    // Not past the quotation's own validity.
    if let Some(till) = s(q, "valid_till").filter(|t| *t >= hc.ctx.today().to_string().as_str()) {
        values["expires_on"] = json!(till);
    }
    // One request per revision, and a new one after the last ended (it names the one before it).
    let revision = q.get("revision").and_then(Value::as_i64).unwrap_or(1);
    let key = format!("quote-sign:{qid}:{revision}:{}", s(q, "sign_request").unwrap_or("first"));
    let ask = Invocation::new(CREATE, json!({"values": values})).key(key);
    let request = hc.kernel.call_tx(&crate::keys::handle(hc.kernel)?, hc.ctx, hc.tx, &ask).await?.result;
    let request =
        request.get("id").and_then(Value::as_str).and_then(|v| v.parse::<Uuid>().ok()).ok_or_else(|| Error::internal("Sign made a request without an id"))?;
    let mut v = Doc::new();
    v.insert("sign_request".into(), json!(request.to_string()));
    v.insert("signature_status".into(), json!(OUT));
    v.insert("signature_note".into(), Value::Null);
    hc.kernel.set_values_tx(&sys(hc.ctx), hc.tx, "Quotation", qid, v).await?;
    Ok(json!({"sign_request": request.to_string(), "signature_status": OUT}))
}

/// Hears Sign's events about a request that was made for a quotation.
pub struct SignEvents;

#[async_trait]
impl EventSink for SignEvents {
    async fn on_event(&self, k: &Kernel, ev: &Event) -> Result<()> {
        let (state, said) = match ev.topic.as_str() {
            "sign.request_completed" => ("Signed", None),
            "sign.request_declined" => ("Declined", Some("The customer declined to sign")),
            "sign.request_expired" => ("Expired", Some("The request expired before the customer signed")),
            "sign.request_voided" => ("Voided", Some("The request was voided")),
            "sign.request_failed" => ("Failed", Some("The request could not be sent")),
            _ => return Ok(()),
        };
        let (Some(request), Some(quotation)) = (ev.record_id, ev.payload["reference_id"].as_str().and_then(|v| v.parse::<Uuid>().ok())) else {
            return Ok(());
        };
        if ev.payload["reference_entity"] != "Quotation" {
            return Ok(());
        }
        let ctx = Ctx::system(ev.tenant_id, k.registry.schema(ev.tenant_id).await?);
        let mut tx = k.db.system_tenant_tx(ev.tenant_id).await?;
        let q = match k.get_tx(&ctx, &mut tx, "Quotation", quotation, true).await {
            Ok(q) => q,
            Err(Error::NotFound(_)) => return Ok(()),
            Err(e) => return Err(e),
        };
        // Only the request this quotation waits on, and once: a repeat of the event, or one of an earlier request, finds it moved on.
        if s(&q, "sign_request") != Some(request.to_string().as_str()) || s(&q, "signature_status") != Some(OUT) {
            return Ok(());
        }
        let mut v = Doc::new();
        v.insert("signature_status".into(), json!(state));
        if let Some(said) = said {
            let why = ev.payload["reason"].as_str().filter(|r| !r.is_empty());
            v.insert(
                "signature_note".into(),
                json!(match why {
                    Some(why) => format!("{said}: {why}"),
                    None => said.to_string(),
                }),
            );
        }
        if state == "Signed" {
            // A copy of the sealed PDF of the quotation's own, which whoever reads the quotation may open.
            let sealed = ev.payload["sealed_document"].as_str().and_then(|u| u.rsplit('/').next()).and_then(|f| f.parse::<Uuid>().ok());
            if let Some(file) = sealed {
                let copy = k.copy_file(&ctx, file, Some(("Quotation", quotation))).await?;
                v.insert("signed_document".into(), copy.get("url").cloned().unwrap_or(Value::Null));
            }
        }
        k.set_values_tx(&ctx, &mut tx, "Quotation", quotation, v).await?;
        // Signed, a quotation still open is accepted as when the customer accepts on their link, by the name it was sent to. One
        // cancelled, lost, answered or expired meanwhile keeps what it is: the signed PDF is on it, and a person decides.
        let open = q.get("docstatus").and_then(Value::as_i64) == Some(1) && matches!(s(&q, "status"), Some("Open" | "Sent" | "Viewed"));
        if state == "Signed" && open {
            let entity = ctx.schema.entity("Quotation").ok_or_else(|| Error::internal("a quotation event without the entity"))?;
            let named = s(&q, "party_name").filter(|n| !n.is_empty()).unwrap_or("Signed through Sign");
            let mut hc = HookCtx { kernel: k, ctx: &ctx, tx: &mut tx, entity };
            answer(&mut hc, "customer_accept", &q, &json!({"signed_name": named})).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
