//! The key holder's check that a judge list is complete and that each draw
//! was made from it.
//!
//! A registered payer who looks for its key on an order's judge list and
//! does not find it can send its registration to a key holder
//! (`POST /v1/payers`). Before the key holder signs a block that pins a draw
//! of outside judges, it repeats the draw from the published list and the
//! block hash, and for every payer that sent it a registration before the
//! draw and is not on the list it asks the service why
//! (`GET .../judging/candidates/{payer}`). The service must show the
//! registration that explains it: another key of the same business is on
//! the list, or the business is a party to the case or tied to the provider
//! or a seat holder. Otherwise the key holder refuses the block. A
//! suspension is the service's word, and is noted.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use crate::{decode_hex, hex, request};
use absl_engine::committee::draw_outside_judges;
use absl_protocol::{
    judging_log::{DrawStep, JudgingEntryV1},
    payer_registration::SignedPayerRegistrationV1,
    pool_lifecycle::{PoolOrderActionKind, SignedPoolLifecycleEventV1},
    pool_registration::SignedPoolRegistrationV1,
};

/// A registration a payer sent this key holder, with when it came.
#[derive(Clone)]
pub(crate) struct HeldPayer {
    pub registration: SignedPayerRegistrationV1,
    pub received_at: u64,
}

pub(crate) type Payers = Arc<Mutex<HashMap<[u8; 32], HeldPayer>>>;

/// Keep a registration a payer sent here.
pub(crate) fn keep_payer(
    record: &str,
    chain: [u8; 32],
    payers: &Payers,
    now: u64,
) -> Result<(), &'static str> {
    let registration = decode_hex(record)
        .and_then(|bytes| SignedPayerRegistrationV1::decode(&bytes).ok())
        .ok_or("not a signed payer registration")?;
    if registration.record.chain_genesis_hash != chain {
        return Err("the registration is for another chain");
    }
    let mut payers = payers.lock().map_err(|_| "busy")?;
    payers
        .entry(registration.record.payer_key)
        .or_insert(HeldPayer {
            registration,
            received_at: now,
        });
    Ok(())
}

fn key32(text: Option<&str>) -> Option<[u8; 32]> {
    text.and_then(decode_hex)
        .and_then(|bytes| bytes.try_into().ok())
}

/// The published list of who could be drawn in `round`.
fn listed(service: &str, pool: &str, order: &[u8; 32], round: u8) -> Result<Vec<[u8; 32]>, String> {
    let (code, answer) = request(
        "GET",
        service,
        &format!("/v1/pools/{pool}/orders/{}/judging/candidates", hex(order)),
        &[],
        "",
    )?;
    if code != 200 {
        return Ok(Vec::new());
    }
    Ok(answer["rounds"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|item| item["round"].as_u64() == Some(u64::from(round)))
        .and_then(|item| item["candidates"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|key| key32(key.as_str()))
        .collect())
}

/// The new draws of outside judges a block pins: each must be the draw the
/// list and the block hash give, and no payer this key holder knows may be
/// left off the first list without a reason the service can show.
/// `Ok(Some(reason))` when the block must be refused.
#[allow(clippy::too_many_arguments)]
pub(crate) fn check(
    service: &str,
    pool: &str,
    pool_id: [u8; 32],
    sequencer_key: [u8; 32],
    new_draws: &[JudgingEntryV1],
    payers: &Payers,
    sequence: u64,
    notes: &mut Vec<String>,
) -> Result<Option<String>, String> {
    let outside: Vec<&JudgingEntryV1> = new_draws
        .iter()
        .filter(|entry| matches!(entry, JudgingEntryV1::Draw { step, .. } if step.outside()))
        .collect();
    if outside.is_empty() {
        return Ok(None);
    }
    let held: Vec<HeldPayer> = payers
        .lock()
        .map_err(|_| "the payers are unusable")?
        .values()
        .cloned()
        .collect();
    // Who is a party or holds a seat, for the service's conflict answers.
    let (_, registration) = request(
        "GET",
        service,
        &format!("/v1/pools/{pool}/registration"),
        &[],
        "",
    )?;
    let provider_key = registration["signed_pool_registration_hex"]
        .as_str()
        .and_then(decode_hex)
        .and_then(|bytes| SignedPoolRegistrationV1::decode(&bytes).ok())
        .map(|signed| signed.record.provider_key)
        .ok_or("the pool's registration is not readable")?;
    let (_, committee) = request(
        "GET",
        service,
        &format!("/v1/pools/{pool}/committee"),
        &[],
        "",
    )?;
    let seats: Vec<[u8; 32]> = committee["seats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|seat| key32(seat["operator_key"].as_str()))
        .collect();
    let (_, events) = request("GET", service, &format!("/v1/pools/{pool}/events"), &[], "")?;
    let events: Vec<SignedPoolLifecycleEventV1> = events["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|text| decode_hex(text.as_str()?))
        .filter_map(|bytes| SignedPoolLifecycleEventV1::decode(&bytes, &sequencer_key).ok())
        .collect();
    for entry in outside {
        let JudgingEntryV1::Draw {
            order_id,
            round,
            step,
            entropy,
            opened_at,
            judges,
            ..
        } = entry
        else {
            continue;
        };
        let list = listed(service, pool, order_id, *round)?;
        let mut drawn =
            draw_outside_judges(entropy, &pool_id, order_id, *round, &list, judges.len());
        drawn.sort_unstable();
        if drawn != *judges {
            return Ok(Some(format!(
                "REFUSED block {sequence}: the judges drawn on order {} are not the draw its list and block give",
                &hex(order_id)[..12]
            )));
        }
        if *step != DrawStep::OutsideJudges {
            continue;
        }
        let appealing = events
            .iter()
            .find(|event| {
                event.record.action.order_id == *order_id
                    && event.record.action.kind == PoolOrderActionKind::Appeal
            })
            .map(|event| event.record.action.actor_key);
        for payer in &held {
            let record = &payer.registration.record;
            if payer.received_at >= *opened_at
                || payer.registration.verify_from(&sequencer_key).is_err()
                || !record.is_valid_at(*opened_at)
                || list.contains(&record.payer_key)
            {
                continue;
            }
            let (code, why) = request(
                "GET",
                service,
                &format!(
                    "/v1/pools/{pool}/orders/{}/judging/candidates/{}",
                    hex(order_id),
                    hex(&record.payer_key)
                ),
                &[],
                "",
            )?;
            let shown = why["registration_hex"]
                .as_str()
                .and_then(decode_hex)
                .and_then(|bytes| SignedPayerRegistrationV1::decode(&bytes).ok())
                .filter(|other| {
                    other.verify_from(&sequencer_key).is_ok()
                        && other.record.identity_commitment == record.identity_commitment
                });
            let explained = code == 200
                && match why["answer"].as_str() {
                    Some("same_business_listed") => shown
                        .as_ref()
                        .is_some_and(|other| list.contains(&other.record.payer_key)),
                    Some("conflict") => shown.as_ref().is_some_and(|other| {
                        let other = &other.record;
                        Some(other.payer_key) == appealing
                            || other.payer_key == provider_key
                            || other.affiliated_provider_key == provider_key
                            || seats.contains(&other.payer_key)
                            || seats.contains(&other.affiliated_provider_key)
                    }),
                    Some("suspended") => {
                        notes.push(format!(
                            "payer {} is off the judge list of order {}: the service says it is suspended",
                            &hex(&record.payer_key)[..12],
                            &hex(order_id)[..12]
                        ));
                        true
                    }
                    _ => false,
                };
            if !explained {
                return Ok(Some(format!(
                    "REFUSED block {sequence}: the judge list of order {} leaves out payer {} with no reason the service can show",
                    &hex(order_id)[..12],
                    &hex(&record.payer_key)[..12]
                )));
            }
        }
    }
    Ok(None)
}
