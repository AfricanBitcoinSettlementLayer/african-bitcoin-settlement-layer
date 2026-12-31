//! An LND node over its REST interface: the provider's node makes invoices
//! and reports whether they were paid; the payer's node pays them.
//!
//! Every call goes over TLS to the node's own certificate (`tls.cert`) and
//! carries the node's macaroon. Nothing here trusts a requester: whether an
//! invoice was paid is read from the provider's node.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::bolt11::decode_bolt11;
use crate::lightning::{
    CreatedInvoice, InvoicePaymentStatus, LightningError, LightningInvoiceBackend,
};

/// One LND node's REST interface.
#[derive(Clone, Debug)]
pub struct LndRest {
    /// `https://host:port`, LND's `restlisten`.
    pub url: String,
    macaroon_hex: String,
    tls_cert: PathBuf,
}

/// What a paid invoice gave the payer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Payment {
    pub payment_hash: [u8; 32],
    pub preimage: [u8; 32],
    pub fee_sats: u64,
}

impl LndRest {
    /// A node reached at `url` (`https://127.0.0.1:8080`), with its macaroon
    /// and TLS certificate read from files.
    ///
    /// # Errors
    /// When a file cannot be read, or the address is not `https://`.
    pub fn from_files(url: &str, macaroon: &Path, tls_cert: &Path) -> Result<Self, String> {
        if !url.starts_with("https://") {
            return Err(format!("{url}: an LND node is reached over https://"));
        }
        let macaroon = std::fs::read(macaroon)
            .map_err(|error| format!("cannot read {}: {error}", macaroon.display()))?;
        if !tls_cert.is_file() {
            return Err(format!("{} is not a file", tls_cert.display()));
        }
        Ok(Self {
            url: url.trim_end_matches('/').to_owned(),
            macaroon_hex: hex(&macaroon),
            tls_cert: tls_cert.to_path_buf(),
        })
    }

    /// A node from `ABSL_LND_REST`, `ABSL_LND_MACAROON_FILE` and
    /// `ABSL_LND_TLS_CERT`.
    ///
    /// # Errors
    /// When a setting is missing or [`LndRest::from_files`] fails.
    pub fn from_env() -> Result<Self, String> {
        let setting = |name: &str| {
            std::env::var(name).map_err(|_| format!("{name} is not set: it names the LND node"))
        };
        Self::from_files(
            &setting("ABSL_LND_REST")?,
            Path::new(&setting("ABSL_LND_MACAROON_FILE")?),
            Path::new(&setting("ABSL_LND_TLS_CERT")?),
        )
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<String, String> {
        let body = body.map(Value::to_string).unwrap_or_default();
        let (host, _) = crate::transport::service_address(&self.url);
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nGrpc-Metadata-macaroon: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.macaroon_hex,
            body.len()
        );
        let answer = crate::transport::exchange_pinned(
            &self.url,
            request.as_bytes(),
            Duration::from_secs(90),
            &self.tls_cert,
        )?;
        let (status, text) = http_body(&answer)?;
        if !(200..300).contains(&status) {
            return Err(format!("LND answered {status} to {path}: {}", text.trim()));
        }
        Ok(text)
    }

    fn call_json(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let text = self.call(method, path, body)?;
        serde_json::from_str(&text).map_err(|_| format!("LND's answer to {path} is not JSON"))
    }

    /// The node's public key.
    ///
    /// # Errors
    /// When the node cannot be reached or answers badly.
    pub fn node_id(&self) -> Result<[u8; 33], String> {
        let info = self.call_json("GET", "/v1/getinfo", None)?;
        info["identity_pubkey"]
            .as_str()
            .and_then(decode_hex)
            .and_then(|key| key.try_into().ok())
            .ok_or_else(|| "LND shows no identity key".to_owned())
    }

    /// Make an invoice for `amount_sats`, payable for `expiry_seconds`.
    /// What is returned is read back from the invoice itself.
    ///
    /// # Errors
    /// When the node refuses, or its invoice does not decode to what was
    /// asked for.
    pub fn add_invoice(
        &self,
        amount_sats: u64,
        expiry_seconds: u32,
        memo: &str,
    ) -> Result<CreatedInvoice, String> {
        self.add_invoice_described(amount_sats, expiry_seconds, memo, None)
    }

    /// [`LndRest::add_invoice`], committing to `description_hash` in place
    /// of a memo when one is given, as LNURL-pay requires.
    ///
    /// # Errors
    /// As [`LndRest::add_invoice`].
    pub fn add_invoice_described(
        &self,
        amount_sats: u64,
        expiry_seconds: u32,
        memo: &str,
        description_hash: Option<[u8; 32]>,
    ) -> Result<CreatedInvoice, String> {
        let mut asked = json!({
            "value": amount_sats.to_string(),
            "expiry": expiry_seconds.to_string(),
        });
        match description_hash {
            Some(hash) => asked["description_hash"] = json!(encode_base64(&hash)),
            None => asked["memo"] = json!(memo),
        }
        let answer = self.call_json("POST", "/v1/invoices", Some(&asked))?;
        let bolt11 = answer["payment_request"]
            .as_str()
            .ok_or("LND made no invoice")?
            .to_owned();
        let decoded = decode_bolt11(&bolt11)
            .map_err(|_| "LND's invoice does not decode")?
            .invoice;
        let shown_hash = answer["r_hash"].as_str().and_then(decode_base64);
        if shown_hash.as_deref() != Some(decoded.payment_hash.as_slice())
            || decoded.amount_sats != amount_sats
        {
            return Err("LND's invoice is not for what was asked".to_owned());
        }
        Ok(CreatedInvoice {
            bolt11,
            payment_hash: decoded.payment_hash,
            amount_sats: decoded.amount_sats,
            created_at: decoded.created_at,
            expires_at: decoded.expires_at,
            payee_node_id: decoded.payee_node_id,
        })
    }

    /// Whether the invoice with this payment hash was paid, from the node
    /// that made it. A settled invoice comes with its preimage, checked
    /// against the hash.
    ///
    /// # Errors
    /// When the node cannot be reached or shows a preimage that does not
    /// match.
    pub fn invoice_state(
        &self,
        payment_hash: [u8; 32],
    ) -> Result<(InvoicePaymentStatus, Option<[u8; 32]>), String> {
        let answer = self.call_json("GET", &format!("/v1/invoice/{}", hex(&payment_hash)), None)?;
        let amount = answer["value"]
            .as_str()
            .and_then(|text| text.parse::<u64>().ok())
            .unwrap_or_default();
        match answer["state"].as_str() {
            Some("SETTLED") => {
                let preimage: [u8; 32] = answer["r_preimage"]
                    .as_str()
                    .and_then(decode_base64)
                    .and_then(|bytes| bytes.try_into().ok())
                    .ok_or("LND shows a settled invoice with no preimage")?;
                if <[u8; 32]>::from(Sha256::digest(preimage)) != payment_hash {
                    return Err("LND's preimage does not match the payment hash".to_owned());
                }
                let paid = answer["amt_paid_sat"]
                    .as_str()
                    .and_then(|text| text.parse::<u64>().ok())
                    .unwrap_or(amount);
                Ok((
                    InvoicePaymentStatus::Settled {
                        payment_hash,
                        amount_sats: paid,
                    },
                    Some(preimage),
                ))
            }
            Some("OPEN" | "ACCEPTED") => Ok((InvoicePaymentStatus::Pending, None)),
            _ => Ok((InvoicePaymentStatus::Unknown, None)),
        }
    }

    /// Pay `bolt11`, waiting until the payment succeeds or fails.
    ///
    /// # Errors
    /// When the payment fails, or the preimage it returns does not hash to
    /// the invoice's payment hash.
    pub fn pay(&self, bolt11: &str, fee_limit_sats: u64) -> Result<Payment, String> {
        let decoded = decode_bolt11(bolt11)
            .map_err(|_| "not a valid invoice")?
            .invoice;
        let text = self.call(
            "POST",
            "/v2/router/send",
            Some(&json!({
                "payment_request": bolt11,
                "timeout_seconds": 60,
                "fee_limit_sat": fee_limit_sats.to_string(),
            })),
        )?;
        // The answer is a stream: one JSON object per update.
        let mut last = Value::Null;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            if let Ok(update) = serde_json::from_str::<Value>(line) {
                if update["error"].is_object() {
                    return Err(format!("LND could not pay: {}", update["error"]["message"]));
                }
                last = update["result"].clone();
                if last["status"] == "SUCCEEDED" || last["status"] == "FAILED" {
                    break;
                }
            }
        }
        if last["status"] != "SUCCEEDED" {
            return Err(format!(
                "the payment did not succeed: {}",
                last["failure_reason"].as_str().unwrap_or("no answer")
            ));
        }
        let preimage: [u8; 32] = last["payment_preimage"]
            .as_str()
            .and_then(decode_hex)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or("LND paid but shows no preimage")?;
        if <[u8; 32]>::from(Sha256::digest(preimage)) != decoded.payment_hash {
            return Err("the preimage LND returned does not match the invoice".to_owned());
        }
        let fee_sats = last["fee_sat"]
            .as_str()
            .and_then(|text| text.parse().ok())
            .unwrap_or_default();
        Ok(Payment {
            payment_hash: decoded.payment_hash,
            preimage,
            fee_sats,
        })
    }

    /// Cancel an open invoice.
    ///
    /// # Errors
    /// When the node refuses.
    pub fn cancel(&self, payment_hash: [u8; 32]) -> Result<(), String> {
        self.call(
            "POST",
            "/v2/invoices/cancel",
            Some(&json!({"payment_hash": encode_base64(&payment_hash)})),
        )
        .map(|_| ())
    }
}

impl LightningInvoiceBackend for LndRest {
    fn create_invoice(
        &self,
        amount_sats: u64,
        lifetime_seconds: u32,
    ) -> Result<CreatedInvoice, LightningError> {
        self.add_invoice(amount_sats, lifetime_seconds, "ABSL order")
            .map_err(|_| LightningError::Unavailable)
    }

    fn cancel_invoice(&self, payment_hash: [u8; 32]) -> Result<(), LightningError> {
        self.cancel(payment_hash)
            .map_err(|_| LightningError::Unavailable)
    }

    fn lookup_payment(
        &self,
        payment_hash: [u8; 32],
    ) -> Result<InvoicePaymentStatus, LightningError> {
        self.invoice_state(payment_hash)
            .map(|(status, _)| status)
            .map_err(|_| LightningError::Unavailable)
    }
}

/// The status and body of an HTTP answer, with a chunked body put back
/// together.
fn http_body(answer: &[u8]) -> Result<(u16, String), String> {
    let text = String::from_utf8_lossy(answer);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or("LND's answer is not HTTP")?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or("LND's answer has no status")?;
    let chunked = head.lines().any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });
    if !chunked {
        return Ok((status, body.to_owned()));
    }
    let mut rest = body;
    let mut joined = String::new();
    while let Some((size, after)) = rest.split_once("\r\n") {
        let size = usize::from_str_radix(size.trim().split(';').next().unwrap_or("0"), 16)
            .map_err(|_| "LND's chunked answer is malformed")?;
        if size == 0 || after.len() < size {
            break;
        }
        joined.push_str(&after[..size]);
        rest = after[size..].trim_start_matches("\r\n");
    }
    Ok((status, joined))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(text.get(index..index + 2)?, 16).ok())
        .collect()
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let value = chunk
            .iter()
            .enumerate()
            .fold(0_u32, |value, (index, byte)| {
                value | (u32::from(*byte) << (16 - 8 * index))
            });
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(char::from(
                    BASE64[((value >> (18 - 6 * index)) & 63) as usize],
                ));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Standard or URL-safe base64, padded or not.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut bits = 0_u32;
    let mut count = 0;
    let mut out = Vec::new();
    for character in text.bytes() {
        let value = match character {
            b'A'..=b'Z' => character - b'A',
            b'a'..=b'z' => character - b'a' + 26,
            b'0'..=b'9' => character - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push(u8::try_from((bits >> count) & 0xff).ok()?);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_and_reads_lnds_forms() {
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0xff; 32]] {
            assert_eq!(decode_base64(&encode_base64(bytes)).unwrap(), bytes);
        }
        assert_eq!(
            decode_base64("_-8").unwrap(),
            decode_base64("/+8=").unwrap()
        );
    }

    #[test]
    fn a_chunked_answer_is_put_back_together() {
        let answer = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n3\r\n:1}\r\n0\r\n\r\n";
        assert_eq!(http_body(answer).unwrap(), (200, "{\"a\":1}".to_owned()));
        let plain = b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(http_body(plain).unwrap(), (404, "{}".to_owned()));
    }
}
