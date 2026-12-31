//! Commands for what a provider does before and during its orders, and for
//! its admission, rails and leaving; and the key holders' seat record.
//!
//! As with the pool commands, every command that signs a transaction
//! rebuilds it, or the signature hash, from what it knows itself (the pool's
//! entry file, the order's notes, the payer's committed script) and refuses
//! when the service shows something else.

use std::time::{SystemTime, UNIX_EPOCH};

use absl_adapters::{
    bitcoin_script::committee_threshold,
    bitcoin_tx::script_spend_sighash_at,
    bolt11::{InvoiceNetwork, decode_bolt11},
    note_refund::{Note, note_refund_fee},
};
use absl_engine::committee::REFUND_FEE_LEVELS_SAT_PER_VB;
use absl_protocol::{
    committee_seat::{
        CommitteeSeatV1, ProviderAdmissionV1, SeatHolderClass, SignedCommitteeSeatV1,
        SignedProviderAdmissionV1,
    },
    evidence::{EvidenceParty, EvidenceV1, SignedEvidenceV1, seal_context, seal_statement},
    fiat_offer::{DeliveryClass, DeliveryKind, FiatOfferV1, SignedFiatOfferV1, rail_id},
    invoice_binding::{InvoiceBindingV1, SignedInvoiceBindingV1},
    order_intent::SignedOrderIntentV1,
    pool_block::{PoolBlockDecision, SignedPoolBlockV1},
    pool_lifecycle::{PoolOrderActionKind, PoolOrderActionV1},
    pool_registration::SignedPoolRegistrationV1,
    provider_rails::{ListedRail, ProviderRailsV1, RailProof, SignedProviderRailsV1},
    relay_access::{RelayAccessV1, SignedRelayAccessV1},
    terms::TermsV2,
};
use miniscript::bitcoin::{
    Amount, OutPoint, TxOut, Txid,
    hashes::{Hash, sha256},
};
use secp256k1::SecretKey;
use serde_json::{Value, json};

use crate::provider::{
    fixed32, load_pool, post_signed, public_key, raw_transaction, refused, sign,
};
use crate::{daemon_flag, decode_hex, flag, hex, post, refuse_unknown, request};

const RELAY_ACCESS_HEADER: &str = "x-absl-relay-access";

fn now() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .map_err(|_| "the system clock is before 1970".to_owned())
}

fn required<'a>(arguments: &'a [String], name: &str) -> Result<&'a str, String> {
    flag(arguments, name)?.ok_or_else(|| format!("{name} is required"))
}

fn number(arguments: &[String], name: &str, default: u64) -> Result<u64, String> {
    match flag(arguments, name)? {
        None => Ok(default),
        Some(text) => text
            .parse()
            .map_err(|_| format!("{name} must be a whole number")),
    }
}

fn key(name: &str) -> Result<SecretKey, String> {
    absl_protocol::keyfile::load_from_env(name)
}

fn random32() -> Result<[u8; 32], String> {
    let mut bytes = [0; 32];
    getrandom::getrandom(&mut bytes).map_err(|_| "no randomness available")?;
    Ok(bytes)
}

fn post_json(daemon: &str, path: &str, body: &Value) -> Result<(u16, Value), String> {
    post(daemon, path, &[], &body.to_string())
}

fn expect(answer: (u16, Value), wanted: &[u16]) -> Result<Value, String> {
    if wanted.contains(&answer.0) {
        Ok(answer.1)
    } else {
        Err(refused(answer.0, &answer.1))
    }
}

fn encode_err<T>(what: &'static str) -> impl Fn(T) -> String {
    move |_| format!("cannot make the {what}")
}

// ---------------------------------------------------------------------------
// Admission, rails and seats

/// `abslctl provider-admission`: the provider signs its half of its
/// admission. Writes the record and the signature for the registrar.
pub fn provider_admission_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(
        arguments,
        &[
            "--chain-genesis",
            "--registrar-key",
            "--identity",
            "--days",
            "--out",
        ],
    )?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    let at = now()?;
    let days = number(arguments, "--days", 30)?;
    let record = ProviderAdmissionV1 {
        chain_genesis_hash: fixed32(required(arguments, "--chain-genesis")?, "--chain-genesis")?,
        provider_key: public_key(&secret),
        registrar_key: fixed32(required(arguments, "--registrar-key")?, "--registrar-key")?,
        identity_commitment: fixed32(required(arguments, "--identity")?, "--identity")?,
        registered_at: at - 60,
        valid_until: at - 60 + days * 86_400,
    };
    let signature = record
        .provider_signature(&secret)
        .map_err(|error| format!("the admission is not valid: {error:?}"))?;
    let half = format!(
        "{}\n{}\n",
        hex(&record.encode().map_err(encode_err("admission"))?),
        hex(&signature)
    );
    let out = required(arguments, "--out")?;
    write_new(out, &half)?;
    println!("Admission for provider {}", hex(&record.provider_key));
    println!("  valid for      {days} days");
    println!("  signed by you; written to {out}");
    println!(
        "Give the file to the registrar, who runs `abslctl admit-provider --admission {out}`."
    );
    Ok(())
}

/// `abslctl admit-provider`: the registrar checks the provider's half,
/// countersigns and hands the admission to the service.
pub fn admit_provider_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--admission", "--daemon"])?;
    let path = required(arguments, "--admission")?;
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))?;
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let record = lines
        .next()
        .and_then(decode_hex)
        .and_then(|bytes| ProviderAdmissionV1::decode(&bytes).ok())
        .ok_or("the admission file does not hold an admission record")?;
    let provider_signature: [u8; 64] = lines
        .next()
        .and_then(decode_hex)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or("the admission file does not hold the provider's signature")?;
    let registrar = key("ABSL_SEQUENCER_KEY")?;
    let signed = SignedProviderAdmissionV1::countersign(record, provider_signature, &registrar)
        .map_err(|error| format!("refused: {error:?}"))?;
    let daemon = daemon_flag(arguments)?;
    expect(
        post_json(
            &daemon,
            "/v1/providers",
            &json!({"record_hex": hex(&signed.encode().map_err(encode_err("admission"))?)}),
        )?,
        &[200, 201],
    )?;
    println!("Admitted provider {}", hex(&signed.record.provider_key));
    Ok(())
}

fn proof(name: &str) -> Result<RailProof, String> {
    match name {
        "operator" | "operator_statement" => Ok(RailProof::OperatorStatement),
        "bank" | "bank_statement" => Ok(RailProof::BankStatement),
        "biller" | "biller_receipt" => Ok(RailProof::BillerReceipt),
        _ => Err(format!(
            "unknown proof `{name}`: use operator, bank or biller"
        )),
    }
}

/// `abslctl publish-rails`: the provider signs and publishes the rails it
/// pays out on, each `name:CURRENCY:proof`.
pub fn publish_rails_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--chain-genesis", "--rail", "--daemon"])?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    let provider_key = public_key(&secret);
    let daemon = daemon_flag(arguments)?;
    let rails = crate::provider::flags(arguments, "--rail")
        .into_iter()
        .map(|text| {
            let parts: Vec<&str> = text.split(':').collect();
            let [name, currency, kind] = parts[..] else {
                return Err(format!("--rail {text}: give name:CURRENCY:proof"));
            };
            let currency: [u8; 3] = currency
                .as_bytes()
                .try_into()
                .map_err(|_| format!("--rail {text}: the currency is three letters"))?;
            Ok(ListedRail {
                name: name.to_owned(),
                currency,
                proof: proof(kind)?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if rails.is_empty() {
        return Err("give at least one --rail name:CURRENCY:proof".to_owned());
    }
    let path = format!("/v1/providers/{}/rails", hex(&provider_key));
    let (code, current) = request("GET", &daemon, &path, &[], "")?;
    let sequence = if code == 200 {
        current["sequence"].as_u64().unwrap_or(0) + 1
    } else {
        1
    };
    let list = SignedProviderRailsV1::sign(
        ProviderRailsV1 {
            chain_genesis_hash: fixed32(
                required(arguments, "--chain-genesis")?,
                "--chain-genesis",
            )?,
            provider_key,
            sequence,
            issued_at: now()?,
            rails,
        },
        &secret,
    )
    .map_err(|error| format!("the rails are not valid: {error:?}"))?;
    let answer = expect(
        post_json(
            &daemon,
            &path,
            &json!({"record_hex": hex(&list.encode().map_err(encode_err("rails"))?)}),
        )?,
        &[200, 201],
    )?;
    println!("Published rails, list {sequence}:");
    for rail in answer["rails"].as_array().into_iter().flatten() {
        println!(
            "  {}  {}  proof: {}",
            rail["name"].as_str().unwrap_or_default(),
            rail["currency"].as_str().unwrap_or_default(),
            rail["proof"].as_str().unwrap_or_default()
        );
    }
    Ok(())
}

/// `abslctl seat`: a key holder signs its seat on a provider's pool with its
/// operator key and its committee key. Prints the record for the provider's
/// seats file.
pub fn seat_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(
        arguments,
        &["--chain-genesis", "--pool-provider-key", "--class", "--out"],
    )?;
    let operator = key("ABSL_OPERATOR_KEY")?;
    let committee = key("ABSL_COMMITTEE_KEY")?;
    let class = match flag(arguments, "--class")?.unwrap_or("provider") {
        "provider" => SeatHolderClass::Provider,
        "payer" | "wallet" => SeatHolderClass::Wallet,
        other => return Err(format!("unknown --class `{other}`: use provider or payer")),
    };
    let seat = SignedCommitteeSeatV1::sign(
        CommitteeSeatV1 {
            chain_genesis_hash: fixed32(
                required(arguments, "--chain-genesis")?,
                "--chain-genesis",
            )?,
            pool_provider_key: fixed32(
                required(arguments, "--pool-provider-key")?,
                "--pool-provider-key",
            )?,
            operator_key: public_key(&operator),
            committee_key: public_key(&committee),
            class,
            issued_at: now()? - 30,
        },
        &operator,
        &committee,
    )
    .map_err(|error| format!("the seat is not valid: {error:?}"))?;
    let text = hex(&seat.encode().map_err(encode_err("seat"))?);
    match flag(arguments, "--out")? {
        Some(out) => {
            write_new(out, &format!("{text}\n"))?;
            println!(
                "Seat signed by operator {} and committee key {}",
                hex(&seat.record.operator_key),
                hex(&seat.record.committee_key)
            );
            println!("  written to {out}: give it to the provider for its seats file");
        }
        None => println!("{text}"),
    }
    Ok(())
}

fn write_new(path: &str, text: &str) -> Result<(), String> {
    use std::io::Write;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|error| format!("cannot write {path} (it must not exist yet): {error}"))
}

// ---------------------------------------------------------------------------
// An order, as the provider sees it

/// The order as the private relay shows it to the provider, with every
/// record checked.
struct Order {
    intent: SignedOrderIntentV1,
    block: SignedPoolBlockV1,
    registration: SignedPoolRegistrationV1,
    queue_sequence: u64,
    request_commitment: [u8; 32],
    relayed: Value,
}

fn order_path(pool: &[u8; 32], order: &[u8; 32]) -> String {
    format!("/v1/pools/{}/orders/{}", hex(pool), hex(order))
}

fn relayed_order(
    daemon: &str,
    pool_id: [u8; 32],
    order_id: [u8; 32],
    secret: &SecretKey,
) -> Result<Order, String> {
    let access = SignedRelayAccessV1::sign(
        RelayAccessV1 {
            pool_id,
            order_id,
            party_key: public_key(secret),
            issued_at: now()?,
        },
        secret,
    )
    .map_err(|error| format!("cannot sign the relay access: {error:?}"))?;
    let header = hex(&access.encode().map_err(encode_err("relay access"))?);
    let relayed = expect(
        request(
            "GET",
            daemon,
            &format!("{}/relay", order_path(&pool_id, &order_id)),
            &[(RELAY_ACCESS_HEADER, header)],
            "",
        )?,
        &[200],
    )?;
    let field = |name: &str| {
        relayed[name]
            .as_str()
            .and_then(decode_hex)
            .ok_or_else(|| format!("the relay sent no {name}"))
    };
    let intent = SignedOrderIntentV1::decode(&field("intent_hex")?)
        .map_err(|_| "the relayed order request is not valid")?;
    let block = SignedPoolBlockV1::decode(&field("signed_pool_block_hex")?)
        .map_err(|_| "the relayed block is not valid")?;
    let registration = SignedPoolRegistrationV1::decode(&field("signed_pool_registration_hex")?)
        .map_err(|_| "the relayed pool registration is not valid")?;
    if registration.record.provider_key != public_key(secret)
        || intent.intent.pool_id != pool_id
        || intent.intent.order_id != order_id
        || block.block.pool_id != pool_id
        || registration.record.sequencer_key != block.block.sequencer_key
    {
        return Err("the relay shows an order of another pool or provider".to_owned());
    }
    let request_commitment = intent
        .request_commitment()
        .map_err(|_| "cannot compute the order's commitment")?;
    let entry = block
        .block
        .entries
        .iter()
        .find(|entry| {
            entry.order_id == order_id
                && entry.request_commitment == request_commitment
                && entry.sats_amount == intent.intent.sats_amount
                && entry.decision == PoolBlockDecision::Accepted
        })
        .ok_or("the block does not accept this order")?;
    Ok(Order {
        queue_sequence: entry.queue_sequence,
        intent,
        block,
        registration,
        request_commitment,
        relayed,
    })
}

fn pool_and_order(arguments: &[String]) -> Result<([u8; 32], [u8; 32]), String> {
    Ok((
        fixed32(required(arguments, "--pool")?, "--pool")?,
        fixed32(required(arguments, "--order")?, "--order")?,
    ))
}

/// `abslctl presign-refund`: the provider signs the order's refund in
/// advance at every fee level, after checking each one against the pool's
/// entry file, the order's notes and the payer's committed script, and
/// recomputing what it signs.
pub fn presign_refund_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(
        arguments,
        &[
            "--pool",
            "--order",
            "--pool-file",
            "--salt",
            "--script",
            "--daemon",
        ],
    )?;
    let (pool_id, order_id) = pool_and_order(arguments)?;
    let pool = load_pool(required(arguments, "--pool-file")?)?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    if public_key(&secret) != pool.provider_key {
        return Err("ABSL_PROVIDER_KEY_FILE is not this pool's provider key".to_owned());
    }
    let daemon = daemon_flag(arguments)?;
    let order = relayed_order(&daemon, pool_id, order_id, &secret)?;
    let salt = fixed32(required(arguments, "--salt")?, "--salt")?;
    let script_bytes = decode_hex(required(arguments, "--script")?).ok_or("--script is not hex")?;
    // The payer's script must open the commitment in its signed order.
    absl_protocol::refund::verify_refund_opening(
        &order.intent.intent.chain_genesis_hash,
        &order.intent.intent.refund_commitment,
        &salt,
        &script_bytes,
    )
    .map_err(|_| "this salt and script do not open the payer's refund commitment: refused")?;
    let path = order_path(&pool_id, &order_id);
    // The notes the service gave the order; each must be a note of this
    // pool, checked against the pool's own list.
    let listed = expect(
        request("GET", &daemon, &format!("{path}/notes"), &[], "")?,
        &[200],
    )?;
    let notes = listed["notes"]
        .as_array()
        .ok_or("the service listed no notes for the order")?
        .iter()
        .map(|note| -> Result<Note, String> {
            let txid: Txid = note["txid"]
                .as_str()
                .and_then(|text| text.parse().ok())
                .ok_or("a note has no txid")?;
            Ok(Note {
                outpoint: OutPoint {
                    txid,
                    vout: u32::try_from(note["vout"].as_u64().ok_or("a note has no vout")?)
                        .map_err(|_| "a note's vout is too large")?,
                },
                value_sats: note["value_sats"].as_u64().ok_or("a note has no value")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let threshold = committee_threshold(pool.committee_keys.len())
        .ok_or("the pool has a number of key holders no stage allows")?;
    let body = json!({
        "intent_hex": hex(&order.intent.encode().map_err(encode_err("order request"))?),
        "salt_hex": hex(&salt),
        "script_pubkey_hex": hex(&script_bytes),
    });
    let theirs = expect(
        post_json(&daemon, &format!("{path}/refund-presign/levels"), &body)?,
        &[200],
    )?;
    let theirs = theirs["levels"]
        .as_array()
        .ok_or("the service sent no refund levels")?;
    let rates: Vec<u64> = theirs
        .iter()
        .filter_map(|level| level["feerate"].as_u64())
        .collect();
    if rates != REFUND_FEE_LEVELS_SAT_PER_VB {
        return Err("the service shows other fee levels than the rules give: refused".to_owned());
    }
    let mut signatures = Vec::new();
    let mut fees = Vec::new();
    for shown in theirs {
        let feerate = shown["feerate"].as_u64().unwrap_or_default();
        let transaction = raw_transaction(shown)?;
        // Inputs: exactly the order's notes, each at the pool's script.
        let mut spent_outpoints: Vec<OutPoint> = transaction
            .input
            .iter()
            .map(|input| input.previous_output)
            .collect();
        let mut note_outpoints: Vec<OutPoint> = notes.iter().map(|note| note.outpoint).collect();
        spent_outpoints.sort();
        note_outpoints.sort();
        if spent_outpoints != note_outpoints {
            return Err("a refund spends other coins than the order's notes: refused".to_owned());
        }
        let prevouts: Vec<TxOut> = transaction
            .input
            .iter()
            .map(|input| {
                let note = notes
                    .iter()
                    .find(|note| note.outpoint == input.previous_output)
                    .ok_or("a refund input is not one of the order's notes")?;
                Ok(TxOut {
                    value: Amount::from_sat(note.value_sats),
                    script_pubkey: pool.script.clone(),
                })
            })
            .collect::<Result<_, String>>()?;
        // Output 0: the order's full amount to the payer's committed script.
        // Every other output: back to the pool's own script.
        let first = transaction
            .output
            .first()
            .ok_or("a refund has no outputs")?;
        if first.script_pubkey.as_bytes() != script_bytes.as_slice()
            || first.value.to_sat() != order.intent.intent.sats_amount
        {
            return Err(
                "a refund does not pay the payer the order's full amount: refused".to_owned(),
            );
        }
        if transaction.output[1..]
            .iter()
            .any(|output| output.script_pubkey != pool.script)
        {
            return Err(
                "a refund sends the rest somewhere other than the pool: refused".to_owned(),
            );
        }
        let spent: u64 = prevouts.iter().map(|prevout| prevout.value.to_sat()).sum();
        let paid: u64 = transaction
            .output
            .iter()
            .map(|output| output.value.to_sat())
            .sum();
        let fee = spent
            .checked_sub(paid)
            .ok_or("a refund pays out more than its notes hold")?;
        let ceiling = note_refund_fee(
            pool.committee_keys.len(),
            threshold,
            notes.len(),
            script_bytes.len(),
            feerate,
        )
        .and_then(|fee| fee.checked_add(feerate * 43 * transaction.output.len() as u64 + 546))
        .ok_or("cannot bound the refund's fee")?;
        if Some(fee) != shown["fee_sats"].as_u64() || fee > ceiling {
            return Err(format!(
                "the refund at {feerate} sat/vB pays a miner fee of {fee} sats, more than its rate allows or than the service states: refused"
            ));
        }
        let mine = (0..transaction.input.len())
            .map(|index| {
                script_spend_sighash_at(&transaction, &prevouts, &pool.leaf, index)
                    .ok_or("cannot compute a refund's signature hash")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let shown_hashes: Vec<String> = shown["sighashes"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if shown_hashes != mine.iter().map(|sighash| hex(sighash)).collect::<Vec<_>>() {
            return Err(
                "the service asks for signatures on something other than these refunds: refused"
                    .to_owned(),
            );
        }
        signatures.push(
            mine.iter()
                .map(|sighash| hex(&sign(&secret, *sighash)))
                .collect::<Vec<_>>(),
        );
        fees.push((feerate, fee));
    }
    let mut signed = body;
    signed["signatures_hex"] = json!(signatures);
    expect(
        post_json(&daemon, &format!("{path}/refund-presign"), &signed)?,
        &[200, 201],
    )?;
    println!("Refund signed in advance for order {}", hex(&order_id));
    for (feerate, fee) in fees {
        println!(
            "  {feerate:>3} sat/vB: {} sats to the payer, miner fee {fee} sats, from {} note(s)",
            order.intent.intent.sats_amount,
            notes.len()
        );
    }
    println!(
        "  checked: each spends only the order's notes, pays the payer's committed script the full amount and the rest back to the pool"
    );
    Ok(())
}

/// `abslctl send-package`: the provider binds its Lightning invoice to the
/// accepted order and signs what it will deliver, then sends both for the
/// payer.
pub fn send_package_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(
        arguments,
        &[
            "--pool",
            "--order",
            "--invoice",
            "--rail",
            "--currency",
            "--local-amount",
            "--recipient-commitment",
            "--window",
            "--kind",
            "--parameter-set",
            "--key-epoch",
            "--offer-seconds",
            "--daemon",
        ],
    )?;
    let (pool_id, order_id) = pool_and_order(arguments)?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    let provider_key = public_key(&secret);
    let daemon = daemon_flag(arguments)?;
    let order = relayed_order(&daemon, pool_id, order_id, &secret)?;
    let intent = &order.intent.intent;
    let invoice_text = required(arguments, "--invoice")?;
    let read =
        decode_bolt11(invoice_text).map_err(|_| "--invoice is not a valid BOLT11 invoice")?;
    if read.network != InvoiceNetwork::Signet {
        return Err("the invoice is not for Signet".to_owned());
    }
    let invoice = read.invoice;
    if invoice.amount_sats != intent.sats_amount {
        return Err(format!(
            "the invoice is for {} sats; the order is for {}",
            invoice.amount_sats, intent.sats_amount
        ));
    }
    let window =
        u32::try_from(number(arguments, "--window", 900)?).map_err(|_| "--window is too large")?;
    let class = if window <= DeliveryClass::Fast.max_window_seconds() {
        DeliveryClass::Fast
    } else {
        DeliveryClass::Standard
    };
    let terms = TermsV2 {
        chain_genesis_hash: intent.chain_genesis_hash,
        order_id,
        invoice_payment_hash: invoice.payment_hash,
        sats_amount: intent.sats_amount,
        invoice_created_at: invoice.created_at,
        invoice_expiry: invoice.expires_at,
        window_seconds: window,
        refund_onchain_commit: intent.refund_commitment,
        collateral_set_hash: pool_id,
        collateral_policy_hash: order.registration.record.collateral_policy_hash,
        provider_key_epoch: number(arguments, "--key-epoch", 1)?,
        log_key_ref: provider_key,
        ln_payee_node_id: invoice.payee_node_id,
        parameter_set_hash: fixed32(required(arguments, "--parameter-set")?, "--parameter-set")?,
    };
    let terms_digest = terms
        .digest()
        .map_err(|error| format!("the Terms are not valid: {error:?}"))?;
    let binding = SignedInvoiceBindingV1::sign(
        InvoiceBindingV1 {
            chain_genesis_hash: intent.chain_genesis_hash,
            pool_id,
            accepted_block_hash: order
                .block
                .block
                .block_hash()
                .map_err(|_| "cannot hash the block")?,
            block_sequence: order.block.block.sequence,
            queue_sequence: order.queue_sequence,
            order_id,
            sats_amount: intent.sats_amount,
            request_commitment: order.request_commitment,
            terms_digest,
            provider_key,
        },
        &secret,
    )
    .map_err(|error| format!("cannot sign the binding: {error:?}"))?;
    let currency: [u8; 3] = required(arguments, "--currency")?
        .as_bytes()
        .try_into()
        .map_err(|_| "--currency is three letters, for example TZS")?;
    let issued_at = now()?;
    let offer = SignedFiatOfferV1::sign(
        FiatOfferV1 {
            chain_genesis_hash: intent.chain_genesis_hash,
            pool_id,
            order_id,
            sats_amount: intent.sats_amount,
            request_commitment: order.request_commitment,
            terms_digest,
            provider_key,
            payer_key: order.intent.wallet_key,
            currency,
            local_amount_minor: number(arguments, "--local-amount", 0)?,
            rail_id: rail_id(required(arguments, "--rail")?)
                .map_err(|_| "--rail is not a rail name")?,
            delivery_kind: match flag(arguments, "--kind")?.unwrap_or("money") {
                "money" => DeliveryKind::Money,
                "service" => DeliveryKind::Service,
                other => return Err(format!("unknown --kind `{other}`: use money or service")),
            },
            delivery_class: class,
            delivery_window_seconds: window,
            recipient_commitment: fixed32(
                required(arguments, "--recipient-commitment")?,
                "--recipient-commitment",
            )?,
            issued_at,
            expires_at: issued_at + number(arguments, "--offer-seconds", 120)?,
        },
        &secret,
    )
    .map_err(|error| format!("the offer is not valid: {error:?}"))?;
    // The same checks the payer's wallet makes, before anything is sent.
    binding
        .record
        .verify_accepted_intent(&order.block.block, &order.intent, &terms)
        .map_err(|error| format!("the package does not bind this order: {error:?}"))?;
    offer
        .offer
        .verify_for_order(&order.intent, &terms, &binding.record)
        .map_err(|error| format!("the offer does not fit the order: {error:?}"))?;
    let path = order_path(&pool_id, &order_id);
    expect(
        post_json(
            &daemon,
            &format!("{path}/package"),
            &json!({
                "invoice_bolt11": invoice_text,
                "terms_hex": hex(&terms.encode().map_err(encode_err("Terms"))?),
                "signed_invoice_binding_hex": hex(&binding.encode().map_err(encode_err("binding"))?),
                "signed_fiat_offer_hex": hex(&offer.encode().map_err(encode_err("offer"))?),
            }),
        )?,
        &[200, 201],
    )?;
    println!("Package sent for order {}", hex(&order_id));
    println!(
        "  invoice   {} sats, payable until {}",
        invoice.amount_sats, invoice.expires_at
    );
    println!(
        "  offer     {} {} on {}, delivered within {window} s, open for {} s",
        offer.offer.local_amount_minor,
        String::from_utf8_lossy(&currency),
        required(arguments, "--rail")?,
        offer.offer.expires_at - issued_at
    );
    Ok(())
}

/// `abslctl report-paid`: the provider reports the local money paid.
pub fn report_paid_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--pool", "--order", "--daemon"])?;
    let (pool_id, order_id) = pool_and_order(arguments)?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    let daemon = daemon_flag(arguments)?;
    let order = relayed_order(&daemon, pool_id, order_id, &secret)?;
    if order.relayed["accepted_fiat_offer_hex"].is_null() {
        return Err("the payer has not accepted the offer yet: do not pay out".to_owned());
    }
    let action = PoolOrderActionV1::sign(
        order.intent.intent.chain_genesis_hash,
        pool_id,
        order.block.block.sequence,
        order.queue_sequence,
        order_id,
        order.intent.intent.sats_amount,
        order.request_commitment,
        PoolOrderActionKind::FiatPaid,
        &secret,
    )
    .map_err(|error| format!("cannot sign the report: {error:?}"))?;
    expect(
        post_json(
            &daemon,
            &format!("{}/actions", order_path(&pool_id, &order_id)),
            &json!({"record_hex": hex(&action.encode().map_err(encode_err("report"))?)}),
        )?,
        &[200, 201],
    )?;
    println!(
        "Reported paid: order {}. The payer has 30 minutes to appeal.",
        hex(&order_id)
    );
    Ok(())
}

/// `abslctl file-statement`: the provider seals its statement to the
/// round's drawn judges and files it.
pub fn file_statement_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--pool", "--order", "--statement", "--daemon"])?;
    let (pool_id, order_id) = pool_and_order(arguments)?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    let daemon = daemon_flag(arguments)?;
    let statement_path = required(arguments, "--statement")?;
    let statement = std::fs::read(statement_path)
        .map_err(|error| format!("cannot read {statement_path}: {error}"))?;
    let path = order_path(&pool_id, &order_id);
    let judging = expect(
        request("GET", &daemon, &format!("{path}/judging"), &[], "")?,
        &[200],
    )?;
    let round = u8::try_from(
        judging["round"]
            .as_u64()
            .ok_or("the case has no round yet")?,
    )
    .map_err(|_| "the round is out of range")?;
    let judges: Vec<[u8; 32]> = judging["judges"]
        .as_array()
        .ok_or("no judges are drawn yet")?
        .iter()
        .map(|judge| {
            fixed32(
                judge["judge_key"].as_str().unwrap_or_default(),
                "a judge key",
            )
        })
        .collect::<Result<_, _>>()?;
    let registration = expect(
        request(
            "GET",
            &daemon,
            &format!("/v1/pools/{}/registration", hex(&pool_id)),
            &[],
            "",
        )?,
        &[200],
    )?;
    let registration = registration["signed_pool_registration_hex"]
        .as_str()
        .and_then(decode_hex)
        .and_then(|bytes| SignedPoolRegistrationV1::decode(&bytes).ok())
        .ok_or("the service sent no pool registration")?;
    let one_time = SecretKey::from_slice(&random32()?).map_err(|_| "cannot make a one-time key")?;
    let nonce: [u8; 12] = random32()?[..12].try_into().map_err(|_| "no nonce")?;
    let sealed = seal_statement(
        &statement,
        &judges,
        &seal_context(&pool_id, &order_id, round, EvidenceParty::Provider),
        &one_time,
        random32()?,
        nonce,
    )
    .map_err(|error| format!("cannot seal the statement: {error:?}"))?;
    let record = SignedEvidenceV1::sign(
        EvidenceV1 {
            chain_genesis_hash: registration.record.chain_genesis_hash,
            pool_id,
            order_id,
            round,
            party: EvidenceParty::Provider,
            party_key: public_key(&secret),
            statement_hash: sha256::Hash::hash(&statement).to_byte_array(),
            bundle_hash: sha256::Hash::hash(&sealed).to_byte_array(),
            issued_at: now()?,
        },
        &secret,
    )
    .map_err(|error| format!("cannot sign the evidence record: {error:?}"))?;
    let answer = expect(
        post_json(
            &daemon,
            &format!("{path}/evidence"),
            &json!({
                "record_hex": hex(&record.encode().map_err(encode_err("evidence record"))?),
                "bundle_hex": hex(&sealed),
            }),
        )?,
        &[200, 201],
    )?;
    println!(
        "Statement filed for round {round}, sealed to {} judge(s); only they can open it",
        answer["sealed_to"]
            .as_array()
            .map_or(judges.len(), Vec::len)
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Leaving

/// `abslctl leave`: the provider asks to leave. The pool takes no new
/// orders; payers have the exit window to appeal.
pub fn leave_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--pool", "--daemon"])?;
    let pool_id = fixed32(required(arguments, "--pool")?, "--pool")?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    let daemon = daemon_flag(arguments)?;
    let answer = expect(
        post_signed(
            &daemon,
            &format!("/v1/pools/{}/exit", hex(&pool_id)),
            &json!({}),
            &secret,
        )?,
        &[200, 201],
    )?;
    println!("Leaving pool {}: it takes no new orders.", hex(&pool_id));
    if let Some(after) = answer["release_after"].as_u64() {
        println!(
            "  payers may appeal until {after}; then, with nothing open, run `abslctl release`"
        );
    }
    Ok(())
}

/// The release out for signing, checked against the pool: every input a
/// free note of the pool, one output to `payout`, the fee the one stated.
/// Returns the signature hashes recomputed here.
fn checked_release(
    daemon: &str,
    pool_id: &[u8; 32],
    pool: &crate::provider::Pool,
    payout: &[u8],
) -> Result<(Vec<[u8; 32]>, Value), String> {
    let exit = expect(
        request(
            "GET",
            daemon,
            &format!("/v1/pools/{}/exit", hex(pool_id)),
            &[],
            "",
        )?,
        &[200],
    )?;
    let release = &exit["release"];
    if release.is_null() {
        return Err("no release is out for signing".to_owned());
    }
    let transaction = raw_transaction(release)?;
    let renewal = expect(
        request(
            "GET",
            daemon,
            &format!("/v1/pools/{}/renewal", hex(pool_id)),
            &[],
            "",
        )?,
        &[200],
    )?;
    let notes = renewal["notes"]
        .as_array()
        .ok_or("the service listed no notes")?;
    let prevouts = transaction
        .input
        .iter()
        .map(|input| {
            notes
                .iter()
                .find(|note| {
                    note["txid"].as_str() == Some(&input.previous_output.txid.to_string())
                        && note["vout"].as_u64() == Some(u64::from(input.previous_output.vout))
                        && note["held_by_an_order"] == false
                })
                .and_then(|note| note["value_sats"].as_u64())
                .map(|value| TxOut {
                    value: Amount::from_sat(value),
                    script_pubkey: pool.script.clone(),
                })
                .ok_or_else(|| {
                    format!(
                        "input {} is not a free note of the pool",
                        input.previous_output
                    )
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let free = notes
        .iter()
        .filter(|note| note["held_by_an_order"] == false)
        .count();
    if prevouts.len() != free {
        return Err("the release leaves some of the pool's free notes out: refused".to_owned());
    }
    if transaction.output.len() != 1 || transaction.output[0].script_pubkey.as_bytes() != payout {
        return Err(
            "the release pays somewhere other than the provider's payout script: refused"
                .to_owned(),
        );
    }
    let spent: u64 = prevouts.iter().map(|prevout| prevout.value.to_sat()).sum();
    let paid = transaction.output[0].value.to_sat();
    if paid > spent || Some(spent - paid) != release["miner_fee_sats"].as_u64() {
        return Err("the release's fee is not the one the service states: refused".to_owned());
    }
    let sighashes = (0..transaction.input.len())
        .map(|index| {
            script_spend_sighash_at(&transaction, &prevouts, &pool.leaf, index)
                .ok_or("cannot compute the release's signature hash")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let shown: Vec<String> = release["sighashes"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if shown
        != sighashes
            .iter()
            .map(|sighash| hex(sighash))
            .collect::<Vec<_>>()
    {
        return Err(
            "the service asks for signatures on something other than this release: refused"
                .to_owned(),
        );
    }
    Ok((sighashes, exit))
}

fn send_release_signatures(
    daemon: &str,
    pool_id: &[u8; 32],
    secret: &SecretKey,
    sighashes: &[[u8; 32]],
) -> Result<Value, String> {
    let signatures: Vec<String> = sighashes
        .iter()
        .map(|sighash| hex(&sign(secret, *sighash)))
        .collect();
    expect(
        post_json(
            daemon,
            &format!("/v1/pools/{}/exit/signatures", hex(pool_id)),
            &json!({"committee_key_hex": hex(&public_key(secret)), "signatures_hex": signatures}),
        )?,
        &[200, 202],
    )
}

/// `abslctl release`: after the window, the provider opens the release of
/// its notes to its own payout script, checks it and signs it.
pub fn release_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(
        arguments,
        &[
            "--pool",
            "--pool-file",
            "--payout-script",
            "--feerate",
            "--daemon",
        ],
    )?;
    let pool_id = fixed32(required(arguments, "--pool")?, "--pool")?;
    let pool = load_pool(required(arguments, "--pool-file")?)?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    if public_key(&secret) != pool.provider_key {
        return Err("ABSL_PROVIDER_KEY_FILE is not this pool's provider key".to_owned());
    }
    let daemon = daemon_flag(arguments)?;
    let payout_hex = required(arguments, "--payout-script")?;
    let payout = decode_hex(payout_hex).ok_or("--payout-script is not hex")?;
    let mut body = json!({"payout_script_pubkey_hex": payout_hex});
    if let Some(rate) = flag(arguments, "--feerate")? {
        body["feerate_sat_per_vb"] =
            json!(rate.parse::<u64>().map_err(|_| "--feerate is a number")?);
    }
    let (code, answer) = post_signed(
        &daemon,
        &format!("/v1/pools/{}/exit/release", hex(&pool_id)),
        &body,
        &secret,
    )?;
    if !matches!(code, 200 | 201) {
        return Err(refused(code, &answer));
    }
    let (sighashes, exit) = checked_release(&daemon, &pool_id, &pool, &payout)?;
    let signed = send_release_signatures(&daemon, &pool_id, &secret, &sighashes)?;
    println!("Release of pool {}", hex(&pool_id));
    println!(
        "  checked: {} free note(s), {} sats to your payout script, miner fee {} sats",
        sighashes.len(),
        exit["release"]["released_sats"],
        exit["release"]["miner_fee_sats"]
    );
    println!(
        "Signed. Key holders so far: {} of {} needed; each signs with `abslctl sign-release`.",
        signed["release"]["signers"]
            .as_array()
            .map_or(0, Vec::len)
            .saturating_sub(1),
        signed["release"]["signatures_needed"]
    );
    Ok(())
}

/// `abslctl sign-release`: a key holder, or the provider again after a fee
/// bump, checks the release and signs it.
pub fn sign_release_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(
        arguments,
        &[
            "--pool",
            "--pool-file",
            "--payout-script",
            "--as-provider",
            "--daemon",
        ],
    )?;
    let pool_id = fixed32(required(arguments, "--pool")?, "--pool")?;
    let pool = load_pool(required(arguments, "--pool-file")?)?;
    let as_provider = arguments.iter().any(|argument| argument == "--as-provider");
    let secret = if as_provider {
        key("ABSL_PROVIDER_KEY")?
    } else {
        key("ABSL_COMMITTEE_KEY")?
    };
    let me = public_key(&secret);
    if (as_provider && me != pool.provider_key)
        || (!as_provider && !pool.committee_keys.contains(&me))
    {
        return Err("this key is not the pool's provider or one of its key holders".to_owned());
    }
    let daemon = daemon_flag(arguments)?;
    let payout =
        decode_hex(required(arguments, "--payout-script")?).ok_or("--payout-script is not hex")?;
    let (sighashes, _) = checked_release(&daemon, &pool_id, &pool, &payout)?;
    let signed = send_release_signatures(&daemon, &pool_id, &secret, &sighashes)?;
    println!(
        "Signed the release of pool {}: {} input(s). Complete: {}",
        hex(&pool_id),
        sighashes.len(),
        signed["release"]["complete"]
    );
    Ok(())
}

/// The notes the service gave an order, as listed by its notes route.
fn order_notes(daemon: &str, path: &str) -> Result<Vec<Note>, String> {
    let listed = expect(
        request("GET", daemon, &format!("{path}/notes"), &[], "")?,
        &[200],
    )?;
    listed["notes"]
        .as_array()
        .ok_or("the service listed no notes for the order")?
        .iter()
        .map(|note| -> Result<Note, String> {
            let txid: Txid = note["txid"]
                .as_str()
                .and_then(|text| text.parse().ok())
                .ok_or("a note has no txid")?;
            Ok(Note {
                outpoint: OutPoint {
                    txid,
                    vout: u32::try_from(note["vout"].as_u64().ok_or("a note has no vout")?)
                        .map_err(|_| "a note's vout is too large")?,
                },
                value_sats: note["value_sats"].as_u64().ok_or("a note has no value")?,
            })
        })
        .collect()
}

/// The block entry that accepted `order_id`, from the pool's blocks, each
/// checked as signed by `sequencer_key`.
fn accepted_entry(
    daemon: &str,
    pool_id: &[u8; 32],
    order_id: &[u8; 32],
    sequencer_key: &[u8; 32],
) -> Result<absl_protocol::pool_block::PoolBlockEntryV1, String> {
    for sequence in 1_u64.. {
        let (status, shown) = request(
            "GET",
            daemon,
            &format!("/v1/pools/{}/blocks/{sequence}", hex(pool_id)),
            &[],
            "",
        )?;
        if status == 404 {
            break;
        }
        let shown = expect((status, shown), &[200])?;
        let block = SignedPoolBlockV1::decode(
            &shown["block_hex"]
                .as_str()
                .and_then(decode_hex)
                .ok_or("a block is not hex")?,
        )
        .map_err(|_| format!("block {sequence} is not a valid record"))?;
        if block.block.pool_id != *pool_id
            || block.block.sequencer_key != *sequencer_key
            || block.verify().is_err()
        {
            return Err(format!(
                "block {sequence} is not signed by this pool's sequencer key: refused"
            ));
        }
        if let Some(entry) = block.block.entries.iter().find(|entry| {
            entry.order_id == *order_id && entry.decision == PoolBlockDecision::Accepted
        }) {
            return Ok(entry.clone());
        }
    }
    Err("no block of this pool accepts the order: refused".to_owned())
}

/// `abslctl sign-refund`: a key holder signs an order's refund only after
/// checking it itself: the judges' decision is a full refund, signed by the
/// sequencer; the payer's signed request is the one a block accepted, and
/// its refund commitment opens to the script the refund pays; the refund
/// pays that script the order's full amount from the order's own notes,
/// sends the rest back to the pool, and pays no more fee than the highest
/// level allows. The signature hashes are recomputed, never taken.
pub fn sign_refund_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(
        arguments,
        &[
            "--pool",
            "--order",
            "--pool-file",
            "--sequencer-key",
            "--daemon",
        ],
    )?;
    let (pool_id, order_id) = pool_and_order(arguments)?;
    let pool = load_pool(required(arguments, "--pool-file")?)?;
    let sequencer_key = fixed32(required(arguments, "--sequencer-key")?, "--sequencer-key")?;
    let secret = key("ABSL_COMMITTEE_KEY")?;
    let me = public_key(&secret);
    if !pool.committee_keys.contains(&me) {
        return Err("ABSL_COMMITTEE_KEY_FILE is not one of this pool's key holders".to_owned());
    }
    let daemon = daemon_flag(arguments)?;
    let path = order_path(&pool_id, &order_id);

    // The decision: a full refund, signed by the sequencer, for this order.
    let judging = expect(
        request("GET", &daemon, &format!("{path}/judging"), &[], "")?,
        &[200],
    )?;
    let decision = absl_protocol::judge_vote::SignedJudgeDecisionV1::decode(
        &judging["decision"]["decision_hex"]
            .as_str()
            .and_then(decode_hex)
            .ok_or("the order has no published decision: refused")?,
    )
    .map_err(|_| "the decision is not a valid record: refused")?;
    if decision.verify().is_err()
        || decision.record.sequencer_key != sequencer_key
        || decision.record.pool_id != pool_id
        || decision.record.order_id != order_id
        || decision.record.outcome != absl_protocol::judge_vote::JudgeOutcome::Refund
    {
        return Err(
            "the published decision is not a full refund signed by this sequencer for this order: refused"
                .to_owned(),
        );
    }

    // The refund out for signing, and the opening of its destination.
    let signing = expect(
        request("GET", &daemon, &format!("{path}/refund"), &[], "")?,
        &[200],
    )?;
    if signing["orders"].as_array().map_or(0, Vec::len) > 1 {
        return Err("the refund pays several orders at once: refused".to_owned());
    }
    let opening = &signing["refund_opening"];
    let opening_field = |name: &str| {
        opening[name]
            .as_str()
            .and_then(decode_hex)
            .ok_or_else(|| format!("the service shows no {name} for the refund: refused"))
    };
    let intent = SignedOrderIntentV1::decode(&opening_field("intent_hex")?)
        .map_err(|_| "the payer's order request is not valid: refused")?;
    let salt: [u8; 32] = opening_field("salt_hex")?
        .try_into()
        .map_err(|_| "the salt is not 32 bytes: refused")?;
    let script_bytes = opening_field("script_pubkey_hex")?;
    if intent.intent.pool_id != pool_id || intent.intent.order_id != order_id {
        return Err("the order request shown is for another order: refused".to_owned());
    }
    let entry = accepted_entry(&daemon, &pool_id, &order_id, &sequencer_key)?;
    let commitment = intent
        .request_commitment()
        .map_err(|_| "cannot compute the order request's commitment")?;
    if entry.request_commitment != commitment || entry.sats_amount != intent.intent.sats_amount {
        return Err(
            "the order request shown is not the one the block accepted: refused".to_owned(),
        );
    }
    absl_protocol::refund::verify_refund_opening(
        &intent.intent.chain_genesis_hash,
        &intent.intent.refund_commitment,
        &salt,
        &script_bytes,
    )
    .map_err(|_| "the refund's destination is not the script the payer committed to: refused")?;

    // The transaction itself.
    let transaction = raw_transaction(&signing)?;
    let notes = order_notes(&daemon, &path)?;
    let mut spent: Vec<OutPoint> = transaction
        .input
        .iter()
        .map(|input| input.previous_output)
        .collect();
    let mut held: Vec<OutPoint> = notes.iter().map(|note| note.outpoint).collect();
    spent.sort();
    held.sort();
    if spent != held {
        return Err("the refund spends other coins than the order's notes: refused".to_owned());
    }
    let prevouts: Vec<TxOut> = transaction
        .input
        .iter()
        .map(|input| {
            let note = notes
                .iter()
                .find(|note| note.outpoint == input.previous_output)
                .ok_or("a refund input is not one of the order's notes")?;
            Ok(TxOut {
                value: Amount::from_sat(note.value_sats),
                script_pubkey: pool.script.clone(),
            })
        })
        .collect::<Result<_, String>>()?;
    let first = transaction
        .output
        .first()
        .ok_or("the refund has no outputs: refused")?;
    if first.script_pubkey.as_bytes() != script_bytes.as_slice()
        || first.value.to_sat() != entry.sats_amount
        || signing["refund_sats"].as_u64() != Some(entry.sats_amount)
    {
        return Err(
            "the refund does not pay the payer the order's full amount: refused".to_owned(),
        );
    }
    if transaction.output[1..]
        .iter()
        .any(|output| output.script_pubkey != pool.script)
    {
        return Err("the refund sends the rest somewhere other than the pool: refused".to_owned());
    }
    let total_in: u64 = prevouts.iter().map(|prevout| prevout.value.to_sat()).sum();
    let total_out: u64 = transaction
        .output
        .iter()
        .map(|output| output.value.to_sat())
        .sum();
    let fee = total_in
        .checked_sub(total_out)
        .ok_or("the refund pays out more than its notes hold: refused")?;
    let threshold = committee_threshold(pool.committee_keys.len())
        .ok_or("the pool has a number of key holders no stage allows")?;
    let highest = *REFUND_FEE_LEVELS_SAT_PER_VB
        .iter()
        .max()
        .ok_or("no fee levels")?;
    let ceiling = note_refund_fee(
        pool.committee_keys.len(),
        threshold,
        notes.len(),
        script_bytes.len(),
        highest,
    )
    .and_then(|fee| fee.checked_add(highest * 43 * transaction.output.len() as u64 + 546))
    .ok_or("cannot bound the refund's fee")?;
    if Some(fee) != signing["miner_fee_sats"].as_u64() || fee > ceiling {
        return Err(format!(
            "the refund pays a miner fee of {fee} sats, more than the highest level allows or than the service states: refused"
        ));
    }
    let mine = (0..transaction.input.len())
        .map(|index| {
            script_spend_sighash_at(&transaction, &prevouts, &pool.leaf, index)
                .ok_or("cannot compute the refund's signature hash")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let shown: Vec<String> = signing["sighashes"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if shown != mine.iter().map(|sighash| hex(sighash)).collect::<Vec<_>>() {
        return Err(
            "the service asks for signatures on something other than this refund: refused"
                .to_owned(),
        );
    }
    let signatures: Vec<String> = mine
        .iter()
        .map(|sighash| hex(&sign(&secret, *sighash)))
        .collect();
    let signed = expect(
        post_json(
            &daemon,
            &format!("{path}/refund/signatures"),
            &json!({"committee_key_hex": hex(&me), "signatures_hex": signatures}),
        )?,
        &[202],
    )?;
    println!("Signed the refund of order {}", hex(&order_id));
    println!(
        "  checked: a full refund the judges decided; {} sats to the script the payer committed to, from the order's {} note(s); miner fee {fee} sats",
        entry.sats_amount,
        notes.len()
    );
    println!("  complete: {}", signed["complete"]);
    Ok(())
}

/// The move out for signing, checked against what the signer knows: every
/// free note of the pool goes in first, at the pool's script; the
/// provider's coins follow; the outputs are twenty equal notes at the new
/// pool's script and at most one change output to the provider's own
/// script, which takes nothing from the pool's notes. Returns the
/// signature hashes of the pool's notes.
fn checked_move(
    daemon: &str,
    pool_id: &[u8; 32],
    pool: &crate::provider::Pool,
    target_script: &[u8],
    change_script: Option<&[u8]>,
) -> Result<(Vec<[u8; 32]>, Value), String> {
    let exit = expect(
        request(
            "GET",
            daemon,
            &format!("/v1/pools/{}/exit", hex(pool_id)),
            &[],
            "",
        )?,
        &[200],
    )?;
    let release = &exit["release"];
    let moving = &exit["move"];
    if release.is_null() || moving.is_null() {
        return Err("no move is out for signing".to_owned());
    }
    let transaction = raw_transaction(release)?;
    let note_inputs = usize::try_from(moving["note_inputs"].as_u64().ok_or("no note count")?)
        .map_err(|_| "too many notes")?;
    let renewal = expect(
        request(
            "GET",
            daemon,
            &format!("/v1/pools/{}/renewal", hex(pool_id)),
            &[],
            "",
        )?,
        &[200],
    )?;
    let notes = renewal["notes"]
        .as_array()
        .ok_or("the service listed no notes")?;
    let free = notes
        .iter()
        .filter(|note| note["held_by_an_order"] == false)
        .count();
    if note_inputs != free || transaction.input.len() <= note_inputs {
        return Err(
            "the move does not take every free note of the pool, then the provider's coin: refused"
                .to_owned(),
        );
    }
    // The pool's notes: their value from the pool's own note list.
    let mut prevouts = Vec::new();
    for input in &transaction.input[..note_inputs] {
        let value = notes
            .iter()
            .find(|note| {
                note["txid"].as_str() == Some(&input.previous_output.txid.to_string())
                    && note["vout"].as_u64() == Some(u64::from(input.previous_output.vout))
                    && note["held_by_an_order"] == false
            })
            .and_then(|note| note["value_sats"].as_u64())
            .ok_or_else(|| {
                format!(
                    "input {} is not a free note of the pool",
                    input.previous_output
                )
            })?;
        prevouts.push(TxOut {
            value: Amount::from_sat(value),
            script_pubkey: pool.script.clone(),
        });
    }
    // The provider's coins: as the service read them. A wrong reading only
    // makes the signatures invalid; it cannot move the pool's notes.
    let shown_prevouts = moving["prevouts"]
        .as_array()
        .ok_or("the service lists no prevouts for the move")?;
    if shown_prevouts.len() != transaction.input.len() {
        return Err("the move's prevouts do not match its inputs: refused".to_owned());
    }
    for shown in &shown_prevouts[note_inputs..] {
        let script = shown["script_pubkey_hex"]
            .as_str()
            .and_then(decode_hex)
            .ok_or("a coin has no script")?;
        if script == pool.script.as_bytes() {
            return Err("the move takes another of the pool's coins: refused".to_owned());
        }
        prevouts.push(TxOut {
            value: Amount::from_sat(shown["value_sats"].as_u64().ok_or("a coin has no value")?),
            script_pubkey: miniscript::bitcoin::ScriptBuf::from_bytes(script),
        });
    }
    let notes_in: u64 = prevouts[..note_inputs]
        .iter()
        .map(|prevout| prevout.value.to_sat())
        .sum();
    let coins_in: u64 = prevouts[note_inputs..]
        .iter()
        .map(|prevout| prevout.value.to_sat())
        .sum();
    // Outputs: twenty equal notes at the new script, then any change.
    let new_notes: Vec<&TxOut> = transaction
        .output
        .iter()
        .filter(|output| output.script_pubkey.as_bytes() == target_script)
        .collect();
    let note_sats = moving["target_note_sats"].as_u64().unwrap_or_default();
    if new_notes.len() != 20
        || new_notes
            .iter()
            .any(|output| output.value.to_sat() != note_sats)
        || transaction.output[..20]
            .iter()
            .any(|output| output.script_pubkey.as_bytes() != target_script)
    {
        return Err(
            "the move does not make twenty equal notes at the new pool's script: refused"
                .to_owned(),
        );
    }
    let mut change = 0_u64;
    for output in &transaction.output[20..] {
        if change_script != Some(output.script_pubkey.as_bytes()) {
            return Err(
                "the move pays somewhere other than the new pool and your change script: refused"
                    .to_owned(),
            );
        }
        change += output.value.to_sat();
    }
    let total_out = note_sats * 20 + change;
    let fee = (notes_in + coins_in)
        .checked_sub(total_out)
        .ok_or("the move pays out more than it takes in: refused")?;
    if Some(fee) != release["miner_fee_sats"].as_u64() {
        return Err("the move's fee is not the one the service states: refused".to_owned());
    }
    // Every sat of the old notes stays collateral: the change and the fee
    // come from the provider's coins only.
    if change + fee > coins_in {
        return Err("the move takes some of the pool's notes as change or fee: refused".to_owned());
    }
    let sighashes = (0..note_inputs)
        .map(|index| {
            script_spend_sighash_at(&transaction, &prevouts, &pool.leaf, index)
                .ok_or("cannot compute the move's signature hash")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let shown: Vec<String> = release["sighashes"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if shown
        != sighashes
            .iter()
            .map(|sighash| hex(sighash))
            .collect::<Vec<_>>()
    {
        return Err(
            "the service asks for signatures on something other than this move: refused".to_owned(),
        );
    }
    Ok((sighashes, exit))
}

fn coin_flags(arguments: &[String]) -> Result<Vec<Value>, String> {
    let mut coins = Vec::new();
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        if argument == "--coin" {
            let given = rest.next().ok_or("--coin needs <txid>:<vout>")?;
            let (txid, vout) = given.split_once(':').ok_or("--coin needs <txid>:<vout>")?;
            let vout: u32 = vout.parse().map_err(|_| "--coin has a bad vout")?;
            coins.push(json!({"txid": txid, "vout": vout}));
        }
    }
    if coins.is_empty() {
        return Err(
            "--coin is required: the provider's own coin that makes up the new stage".to_owned(),
        );
    }
    Ok(coins)
}

/// `abslctl move-up`: after the leaving window, the provider asks to move
/// its free notes and coins of its own to twenty notes under new key
/// holders, at the next stage. It checks the move and signs for its notes.
pub fn move_up_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(
        arguments,
        &[
            "--pool",
            "--pool-file",
            "--target-script",
            "--target-key-holders",
            "--coin",
            "--change-script",
            "--daemon",
        ],
    )?;
    let pool_id = fixed32(required(arguments, "--pool")?, "--pool")?;
    let pool = load_pool(required(arguments, "--pool-file")?)?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    if public_key(&secret) != pool.provider_key {
        return Err("ABSL_PROVIDER_KEY_FILE is not this pool's provider key".to_owned());
    }
    let daemon = daemon_flag(arguments)?;
    let target =
        decode_hex(required(arguments, "--target-script")?).ok_or("--target-script is not hex")?;
    let change =
        decode_hex(required(arguments, "--change-script")?).ok_or("--change-script is not hex")?;
    let holders = number(arguments, "--target-key-holders", 0)?;
    let body = json!({
        "target_script_pubkey_hex": hex(&target),
        "target_key_holders": holders,
        "inputs": coin_flags(arguments)?,
        "change_script_pubkey_hex": hex(&change),
    });
    let (status, answer) = post_signed(
        &daemon,
        &format!("/v1/pools/{}/exit/move", hex(&pool_id)),
        &body,
        &secret,
    )?;
    if status != 201 {
        return Err(refused(status, &answer));
    }
    let (sighashes, exit) = checked_move(&daemon, &pool_id, &pool, &target, Some(&change))?;
    send_release_signatures(&daemon, &pool_id, &secret, &sighashes)?;
    println!("Move of pool {}", hex(&pool_id));
    println!(
        "  checked: {} free note(s) and your coin(s) to twenty notes of {} sats at the new pool's script; miner fee {} sats from your coins",
        sighashes.len(),
        exit["move"]["target_note_sats"],
        exit["release"]["miner_fee_sats"]
    );
    println!(
        "  Signed for the notes. Key holders sign with `abslctl sign-move`; then sign your coin with your wallet:"
    );
    println!(
        "    bitcoin-cli -signet signrawtransactionwithwallet {}",
        exit["release"]["raw_transaction_hex"]
            .as_str()
            .unwrap_or_default()
    );
    println!(
        "  and send it: abslctl move-finish --pool {} --signed-tx <hex from the wallet>",
        hex(&pool_id)
    );
    Ok(())
}

/// `abslctl sign-move`: a key holder (or, with `--as-provider`, the
/// provider again, after a fee bump) checks the move and signs for the
/// pool's notes.
pub fn sign_move_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(
        arguments,
        &[
            "--pool",
            "--pool-file",
            "--target-script",
            "--change-script",
            "--as-provider",
            "--daemon",
        ],
    )?;
    let pool_id = fixed32(required(arguments, "--pool")?, "--pool")?;
    let pool = load_pool(required(arguments, "--pool-file")?)?;
    let as_provider = arguments.iter().any(|argument| argument == "--as-provider");
    let secret = if as_provider {
        key("ABSL_PROVIDER_KEY")?
    } else {
        key("ABSL_COMMITTEE_KEY")?
    };
    let me = public_key(&secret);
    if (as_provider && me != pool.provider_key)
        || (!as_provider && !pool.committee_keys.contains(&me))
    {
        return Err("this key is not the pool's provider or one of its key holders".to_owned());
    }
    let daemon = daemon_flag(arguments)?;
    let target =
        decode_hex(required(arguments, "--target-script")?).ok_or("--target-script is not hex")?;
    let change = flag(arguments, "--change-script")?
        .map(|text| decode_hex(text).ok_or("--change-script is not hex"))
        .transpose()?;
    let (sighashes, _) = checked_move(&daemon, &pool_id, &pool, &target, change.as_deref())?;
    let signed = send_release_signatures(&daemon, &pool_id, &secret, &sighashes)?;
    println!(
        "Signed the move of pool {}: {} note(s). Notes complete: {}",
        hex(&pool_id),
        sighashes.len(),
        signed["release"]["complete"]
    );
    Ok(())
}

/// `abslctl move-finish`: the provider sends its wallet's signature on its
/// own coin.
pub fn move_finish_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--pool", "--signed-tx", "--daemon"])?;
    let pool_id = fixed32(required(arguments, "--pool")?, "--pool")?;
    let daemon = daemon_flag(arguments)?;
    let given = required(arguments, "--signed-tx")?;
    let raw = std::fs::read_to_string(given)
        .map(|text| text.trim().to_owned())
        .unwrap_or_else(|_| given.to_owned());
    let raw = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|value| value["hex"].as_str().map(str::to_owned))
        .unwrap_or(raw);
    let signed: miniscript::bitcoin::Transaction = miniscript::bitcoin::consensus::deserialize(
        &decode_hex(&raw).ok_or("--signed-tx is not transaction hex")?,
    )
    .map_err(|_| "--signed-tx does not decode as a transaction")?;
    let secret = key("ABSL_PROVIDER_KEY")?;
    let exit = expect(
        request(
            "GET",
            &daemon,
            &format!("/v1/pools/{}/exit", hex(&pool_id)),
            &[],
            "",
        )?,
        &[200],
    )?;
    let note_inputs = usize::try_from(
        exit["move"]["note_inputs"]
            .as_u64()
            .ok_or("no move is out")?,
    )
    .map_err(|_| "too many notes")?;
    let inputs: Vec<Value> = signed
        .input
        .iter()
        .enumerate()
        .skip(note_inputs)
        .map(|(index, input)| {
            json!({
                "index": index,
                "witness": input.witness.iter().map(hex).collect::<Vec<_>>(),
            })
        })
        .collect();
    if inputs.is_empty()
        || inputs
            .iter()
            .any(|input| input["witness"].as_array().is_none_or(Vec::is_empty))
    {
        return Err("the wallet did not sign every one of your coins".to_owned());
    }
    let (status, answer) = post_signed(
        &daemon,
        &format!("/v1/pools/{}/exit/move/witnesses", hex(&pool_id)),
        &json!({"inputs": inputs}),
        &secret,
    )?;
    if status != 202 {
        return Err(refused(status, &answer));
    }
    if answer["release"]["signed_transaction_hex"].is_string() {
        println!(
            "Complete: the service broadcasts it. Move transaction {}",
            answer["release"]["txid"].as_str().unwrap_or_default()
        );
    } else {
        println!("Your coin's signature is in; the move still waits for the key holders.");
    }
    Ok(())
}

/// `abslctl lnd-invoice`: the provider's LND node makes an invoice for an
/// order. Prints the invoice and its payment hash; give the invoice to
/// `send-package --invoice`.
pub fn lnd_invoice_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--sats", "--expiry", "--memo"])?;
    let sats = number(arguments, "--sats", 0)?;
    if sats == 0 {
        return Err("--sats is required".to_owned());
    }
    let expiry =
        u32::try_from(number(arguments, "--expiry", 600)?).map_err(|_| "--expiry is too large")?;
    let memo = flag(arguments, "--memo")?.unwrap_or("ABSL order");
    let node = absl_adapters::lnd::LndRest::from_env()?;
    let invoice = node.add_invoice(sats, expiry, memo)?;
    println!("{}", invoice.bolt11);
    eprintln!(
        "Invoice for {sats} sats from node {}, payment hash {}, payable until {}",
        hex(&invoice.payee_node_id),
        hex(&invoice.payment_hash),
        invoice.expires_at
    );
    Ok(())
}

/// `abslctl lnd-pay`: the payer's LND node pays an invoice and prints the
/// preimage, the payer's proof that it paid.
pub fn lnd_pay_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--invoice", "--fee-limit"])?;
    let invoice = required(arguments, "--invoice")?;
    let fee_limit = number(arguments, "--fee-limit", 100)?;
    let node = absl_adapters::lnd::LndRest::from_env()?;
    let paid = node.pay(invoice, fee_limit)?;
    println!("{}", hex(&paid.preimage));
    eprintln!(
        "Paid: payment hash {}, routing fee {} sats. The preimage above proves it.",
        hex(&paid.payment_hash),
        paid.fee_sats
    );
    Ok(())
}

/// `abslctl lnd-invoice-state`: whether an invoice the provider's node made
/// was paid, read from that node.
pub fn lnd_invoice_state_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--payment-hash"])?;
    let hash = fixed32(required(arguments, "--payment-hash")?, "--payment-hash")?;
    let node = absl_adapters::lnd::LndRest::from_env()?;
    match node.invoice_state(hash)? {
        (
            absl_adapters::lightning::InvoicePaymentStatus::Settled { amount_sats, .. },
            Some(preimage),
        ) => {
            println!("settled {amount_sats} sats, preimage {}", hex(&preimage));
        }
        (absl_adapters::lightning::InvoicePaymentStatus::Pending, _) => {
            println!("open: not paid yet")
        }
        _ => println!("unknown or cancelled"),
    }
    Ok(())
}

/// Split `http://host:port/path` or `https://host:port/path` into the
/// service and the path the request helper takes.
fn split_url(url: &str) -> Result<(String, String), String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("{url} is not an http:// or https:// address"))?;
    let (host, path) = rest
        .split_once('/')
        .map_or((rest, String::from("/")), |(host, path)| {
            (host, format!("/{path}"))
        });
    let host = if host.contains(':') {
        host.to_owned()
    } else if scheme == "https" {
        format!("{host}:443")
    } else {
        format!("{host}:80")
    };
    match scheme {
        "https" => Ok((format!("https://{host}"), path)),
        "http" => Ok((host, path)),
        _ => Err(format!("{url} is not an http:// or https:// address")),
    }
}

fn get_url(url: &str) -> Result<Value, String> {
    let (service, path) = split_url(url)?;
    let (status, answer) = request("GET", &service, &path, &[], "")?;
    if status != 200 || answer["status"] == "ERROR" {
        return Err(format!(
            "{url} refused: {}",
            answer["reason"].as_str().unwrap_or("no reason given")
        ));
    }
    Ok(answer)
}

/// `abslctl lnurl-invoice`: ask a provider's LNURL-pay link for an invoice,
/// as a wallet does. Prints the invoice, then its LUD-21 verify URL.
pub fn lnurl_invoice_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--lnurl", "--sats"])?;
    let link = required(arguments, "--lnurl")?;
    let sats = number(arguments, "--sats", 0)?;
    let pay = get_url(link)?;
    if pay["tag"] != "payRequest" {
        return Err(format!("{link} is not an LNURL-pay link"));
    }
    let millisats = sats.checked_mul(1000).ok_or("--sats is too large")?;
    let lowest = pay["minSendable"].as_u64().unwrap_or(0);
    let highest = pay["maxSendable"].as_u64().unwrap_or(0);
    if sats == 0 || millisats < lowest || millisats > highest {
        return Err(format!(
            "{sats} sats is outside the link's range, {} to {} sats",
            lowest / 1000,
            highest / 1000
        ));
    }
    let callback = pay["callback"].as_str().ok_or("the link has no callback")?;
    let joiner = if callback.contains('?') { '&' } else { '?' };
    let answer = get_url(&format!("{callback}{joiner}amount={millisats}"))?;
    let bolt11 = answer["pr"].as_str().ok_or("the link gave no invoice")?;
    let decoded = absl_adapters::bolt11::decode_bolt11(bolt11)
        .map_err(|_| "the link's invoice does not decode")?;
    if decoded.invoice.amount_sats != sats {
        return Err("the link's invoice is for another amount".to_owned());
    }
    let verify = answer["verify"]
        .as_str()
        .ok_or("the link gives no LUD-21 verify URL")?;
    println!("{bolt11}");
    println!("{verify}");
    Ok(())
}

/// `abslctl lnurl-verify`: ask a LUD-21 verify URL whether the invoice was
/// paid, and check its answer: the invoice it names has this payment hash,
/// and the preimage it shows hashes to it.
pub fn lnurl_verify_command(arguments: &[String]) -> Result<(), String> {
    refuse_unknown(arguments, &["--verify", "--payment-hash"])?;
    let url = required(arguments, "--verify")?;
    let hash = fixed32(required(arguments, "--payment-hash")?, "--payment-hash")?;
    let answer = get_url(url)?;
    let decoded = answer["pr"]
        .as_str()
        .and_then(|bolt11| absl_adapters::bolt11::decode_bolt11(bolt11).ok())
        .ok_or("the verify answer names no valid invoice")?;
    if decoded.invoice.payment_hash != hash {
        return Err("the verify URL answers for another invoice".to_owned());
    }
    if answer["settled"] != true {
        println!("not settled");
        return Ok(());
    }
    let preimage = answer["preimage"]
        .as_str()
        .and_then(decode_hex)
        .ok_or("settled, but no preimage shown")?;
    let hashed: [u8; 32] = sha2_digest(&preimage);
    if hashed != hash {
        return Err("the preimage shown does not match the payment hash: refused".to_owned());
    }
    println!(
        "settled {} sats, preimage {}",
        decoded.invoice.amount_sats,
        hex(&preimage)
    );
    Ok(())
}

fn sha2_digest(bytes: &[u8]) -> [u8; 32] {
    use miniscript::bitcoin::hashes::{Hash, sha256};
    sha256::Hash::hash(bytes).to_byte_array()
}
