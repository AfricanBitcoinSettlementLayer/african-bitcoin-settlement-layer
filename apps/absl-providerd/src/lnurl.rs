//! LNURL-pay (LUD-06) with LUD-21 verify, backed by the provider's LND node.
//!
//! A wallet reads the pay request at `/.well-known/lnurlp/<name>`, asks the
//! callback for an invoice of a given amount, and gets with it a `verify`
//! URL. That URL answers, from the provider's own node, whether the invoice
//! was paid, and once it was, with the preimage: anyone holding the URL can
//! check a payment without asking the payer or trusting the provider's word.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use absl_adapters::lightning::InvoicePaymentStatus;
use absl_adapters::lnd::LndRest;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};

/// How the provider's LNURL-pay endpoint is set up.
#[derive(Clone, Debug)]
pub struct LnurlConfig {
    /// Where wallets reach this service, such as `https://pay.example.org`.
    pub base_url: String,
    /// The name in `/.well-known/lnurlp/<name>`.
    pub name: String,
    pub min_sats: u64,
    pub max_sats: u64,
    /// Seconds an invoice stays payable.
    pub expiry_seconds: u32,
}

#[derive(Clone)]
struct Lnurl {
    config: LnurlConfig,
    node: LndRest,
    issued: Arc<Mutex<HashMap<String, String>>>,
}

fn metadata(config: &LnurlConfig) -> String {
    json!([["text/plain", format!("Pay {} through ABSL", config.name)]]).to_string()
}

fn error(reason: &str) -> Json<Value> {
    Json(json!({"status": "ERROR", "reason": reason}))
}

/// The LNURL-pay routes.
pub fn router(config: LnurlConfig, node: LndRest) -> Router {
    Router::new()
        .route("/.well-known/lnurlp/{name}", get(pay_request))
        .route("/lnurlp/{name}/callback", get(callback))
        .route("/lnurlp/verify/{payment_hash}", get(verify))
        .with_state(Lnurl {
            config,
            node,
            issued: Arc::new(Mutex::new(HashMap::new())),
        })
}

async fn pay_request(State(state): State<Lnurl>, Path(name): Path<String>) -> Json<Value> {
    if name != state.config.name {
        return error("no such pay link");
    }
    let base = state.config.base_url.trim_end_matches('/');
    Json(json!({
        "tag": "payRequest",
        "callback": format!("{base}/lnurlp/{name}/callback"),
        "minSendable": state.config.min_sats * 1000,
        "maxSendable": state.config.max_sats * 1000,
        "metadata": metadata(&state.config),
    }))
}

async fn callback(
    State(state): State<Lnurl>,
    Path(name): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Json<Value> {
    if name != state.config.name {
        return error("no such pay link");
    }
    let Some(millisats) = query
        .get("amount")
        .and_then(|amount| amount.parse::<u64>().ok())
    else {
        return error("amount, in millisatoshis, is required");
    };
    if millisats % 1000 != 0 {
        return error("amount must be whole satoshis");
    }
    let sats = millisats / 1000;
    if sats < state.config.min_sats || sats > state.config.max_sats {
        return error("amount is outside the pay link's range");
    }
    let description_hash = {
        use sha2::{Digest, Sha256};
        <[u8; 32]>::from(Sha256::digest(metadata(&state.config).as_bytes()))
    };
    let node = state.node.clone();
    let expiry = state.config.expiry_seconds;
    let made = tokio::task::spawn_blocking(move || {
        node.add_invoice_described(sats, expiry, "", Some(description_hash))
    })
    .await;
    let Ok(Ok(invoice)) = made else {
        return error("the provider's node could not make an invoice");
    };
    let hash: String = invoice
        .payment_hash
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if let Ok(mut issued) = state.issued.lock() {
        issued.insert(hash.clone(), invoice.bolt11.clone());
    }
    let base = state.config.base_url.trim_end_matches('/');
    Json(json!({
        "pr": invoice.bolt11,
        "routes": [],
        "verify": format!("{base}/lnurlp/verify/{hash}"),
    }))
}

async fn verify(State(state): State<Lnurl>, Path(payment_hash): Path<String>) -> Json<Value> {
    let Some(pr) = state
        .issued
        .lock()
        .ok()
        .and_then(|issued| issued.get(&payment_hash).cloned())
    else {
        return error("Not found");
    };
    let Some(hash) = decode_hash(&payment_hash) else {
        return error("Not found");
    };
    let node = state.node.clone();
    let read = tokio::task::spawn_blocking(move || node.invoice_state(hash)).await;
    match read {
        Ok(Ok((InvoicePaymentStatus::Settled { .. }, Some(preimage)))) => Json(json!({
            "status": "OK",
            "settled": true,
            "preimage": preimage.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
            "pr": pr,
        })),
        Ok(Ok(_)) => Json(json!({"status": "OK", "settled": false, "preimage": null, "pr": pr})),
        _ => error("the provider's node could not be read"),
    }
}

fn decode_hash(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..64)
        .step_by(2)
        .map(|index| u8::from_str_radix(text.get(index..index + 2)?, 16).ok())
        .collect();
    bytes?.try_into().ok()
}
