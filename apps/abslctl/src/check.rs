//! Replay a pool's public record and check it without trusting the sequencer.
//!
//! The checker reads only what the sequencer publishes: the signed
//! registration, the committee seats, every signed block, every signed order
//! event, and for each appealed order the judges, their signed votes and the
//! signed decision. It trusts one thing it is given from outside: the
//! sequencer's public key.
//!
//! What it proves is that the record it was shown is internally sound: the
//! sequencer signed all of it, nothing in it is out of order, every vote was
//! signed by a judge who was asked, and every decision follows from its
//! votes. What it cannot prove is listed in [`Report::not_checked`], above
//! all that the record is complete and is the same record others were shown.

use std::collections::{BTreeMap, BTreeSet};

use absl_engine::{
    committee::{
        CommitteeSeat, CommitteeStage, KeyHolderRuling, SeatClass, check_committee_composition,
        draw_outside_judges, key_holder_ruling, outside_judges_per_case, votes_to_decide,
    },
    lifecycle::PAID_APPEAL_WINDOW_SECONDS,
};
use absl_protocol::{
    block_signature::SignedBlockSignatureV1,
    committee_seat::{SeatHolderClass, SignedCommitteeSeatV1},
    judge_vote::{
        JudgeDecisionV1, JudgeOutcome, JudgingBody, SignedJudgeDecisionV1, SignedJudgeVoteV1,
    },
    judging_log::{JudgingEntryV1, next_log_hash},
    ledger_head::{JudgeListV1, SignedLedgerHeadV1, heads_conflict, judge_lists_commitment},
    pool_block::{PoolBlockDecision, SignedPoolBlockV1},
    pool_lifecycle::{
        PoolOrderActionKind, SignedPoolLifecycleEventV1, silent_provider_appeal_opens_at,
    },
    pool_registration::SignedPoolRegistrationV1,
    sequencer_takeover::SignedSequencerTakeoverV1,
};
use serde_json::Value;

/// Where the record is read from. The service answers with an HTTP status
/// and a JSON body.
pub trait Source {
    /// # Errors
    /// Returns a description when the source cannot be reached.
    fn get(&self, path: &str) -> Result<(u16, Value), String>;
}

/// A Bitcoin node of the checker's own, asked about what the record says
/// happened on Bitcoin.
pub trait Chain {
    /// The height of a block in the node's best chain, or `None` when the
    /// block is not in it. `hash` in the byte order blocks are hashed in.
    ///
    /// # Errors
    /// Returns a description when the node cannot be asked.
    fn block_height(&self, hash: &[u8; 32]) -> Result<Option<u32>, String>;
    /// A transaction's confirmations and the value of each output, or `None`
    /// when the node does not know it. `txid` as block explorers show it.
    ///
    /// # Errors
    /// Returns a description when the node cannot be asked.
    fn transaction(&self, txid: &str) -> Result<Option<(u64, Vec<u64>)>, String>;
    /// An unspent output's value in sats, its script as hex and its
    /// confirmations, or `None` when it is spent or unknown. `txid` as block
    /// explorers show it.
    ///
    /// # Errors
    /// Returns a description when the node cannot be asked.
    fn unspent(&self, txid: &str, vout: u32) -> Result<Option<(u64, String, u64)>, String>;
}

/// What a completed check found.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// One line per thing that was checked and held.
    pub checked: Vec<String>,
    /// What this check cannot establish.
    pub not_checked: Vec<String>,
    pub blocks: u64,
    pub orders_accepted: u64,
    pub events: u64,
    pub appeals: u64,
    pub decisions: u64,
    pub votes: u64,
    /// The pool's latest signed head, when one is published.
    pub head: Option<SignedLedgerHeadV1>,
    /// How many of the pool's key holders countersigned that head.
    pub head_countersigned_by: u64,
    /// How many key holders the pool has.
    pub key_holders: u64,
}

type Finding<T> = Result<T, String>;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn short(id: &[u8; 32]) -> String {
    hex(&id[..6])
}

fn unhex(text: &str) -> Finding<Vec<u8>> {
    if text.len() % 2 != 0 {
        return Err("a record is not valid hex".to_owned());
    }
    (0..text.len())
        .step_by(2)
        .map(|at| {
            text.get(at..at + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(|| "a record is not valid hex".to_owned())
        })
        .collect()
}

fn fixed32(text: &str) -> Finding<[u8; 32]> {
    unhex(text)?
        .try_into()
        .map_err(|_| "a key or hash is not 32 bytes".to_owned())
}

fn text<'a>(value: &'a Value, name: &str) -> Finding<&'a str> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("the service's answer has no `{name}`"))
}

fn fetch(source: &dyn Source, path: &str) -> Finding<Value> {
    let (status, body) = source.get(path)?;
    if status == 200 {
        Ok(body)
    } else {
        Err(format!("GET {path} answered HTTP {status}"))
    }
}

/// An order a block accepted.
struct Accepted {
    block_sequence: u64,
    queue_sequence: u64,
    sats: u64,
    request_commitment: [u8; 32],
    committed_at: u64,
}

/// Where an order stands as its events are replayed.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Stage {
    Open,
    Paid { at: u64 },
    Appealed,
    ReleasedUnappealed,
    ReleasedAfterAppeal,
}

/// Check one pool's public record against the sequencer key the caller
/// trusts.
///
/// # Errors
/// Returns the first thing found wrong, in plain words.
pub fn check_pool(
    source: &dyn Source,
    pool_id: [u8; 32],
    sequencer_key: [u8; 32],
) -> Finding<Report> {
    check_pool_against(source, pool_id, sequencer_key, &[])
}

/// [`check_pool`], and also check the record against signed heads the caller
/// holds from elsewhere, such as the head a key holder kept. A record that
/// does not contain such a head is hiding entries or is another record.
///
/// # Errors
/// Returns the first thing found wrong, in plain words.
#[allow(clippy::too_many_lines)]
pub fn check_pool_against(
    source: &dyn Source,
    pool_id: [u8; 32],
    sequencer_key: [u8; 32],
    kept_heads: &[SignedLedgerHeadV1],
) -> Finding<Report> {
    check_pool_on(source, pool_id, sequencer_key, kept_heads, None)
}

/// [`check_pool_against`], and with `chain`, also ask a Bitcoin node of the
/// checker's own: each draw's value is a real block mined after the appeal
/// was seen, and each refund the record calls paid is confirmed and pays
/// the order's amount.
///
/// # Errors
/// Returns the first thing found wrong, in plain words.
#[allow(clippy::too_many_lines)]
pub fn check_pool_on(
    source: &dyn Source,
    pool_id: [u8; 32],
    sequencer_key: [u8; 32],
    kept_heads: &[SignedLedgerHeadV1],
    chain: Option<&dyn Chain>,
) -> Finding<Report> {
    let mut report = Report::default();
    let pool = format!("/v1/pools/{}", hex(&pool_id));
    // The signed head is read first. The record is read after it, so an
    // honest record always contains it, however fast the pool is moving.
    let head_path = format!("{pool}/head/signed");
    let (head_status, served_head) = source.get(&head_path)?;

    // ---- Registration -------------------------------------------------
    let registration = SignedPoolRegistrationV1::decode(&unhex(text(
        &fetch(source, &format!("{pool}/registration"))?,
        "signed_pool_registration_hex",
    )?)?)
    .map_err(|_| "the registration is not a valid record")?;
    registration
        .verify()
        .map_err(|_| "the registration's signature is invalid")?;
    let registered = &registration.record;
    if registered.sequencer_key != sequencer_key {
        return Err("the registration is signed by a different sequencer key".to_owned());
    }
    if registered.pool_id != pool_id {
        return Err("the registration is for a different pool".to_owned());
    }
    registered
        .validate()
        .map_err(|_| "the registration breaks the format rules")?;
    let net_base = registered.net_base_sats();
    if registered.aggregate_cap_sats > net_base / 2 {
        return Err("the registered order limit is above half the net base".to_owned());
    }
    report.checked.push(format!(
        "registration: signed by the sequencer key; collateral {} sats, fee reserve {}, order limit {}",
        registered.collateral_sats, registered.fee_reserve_sats, registered.aggregate_cap_sats
    ));

    // ---- Committee seats ----------------------------------------------
    let committee = fetch(source, &format!("{pool}/committee"))?;
    let seats: Vec<SignedCommitteeSeatV1> = committee
        .get("seats")
        .and_then(Value::as_array)
        .ok_or("the committee answer has no seats list")?
        .iter()
        .map(|seat| {
            SignedCommitteeSeatV1::decode(&unhex(text(seat, "record_hex")?)?)
                .map_err(|_| "a committee seat is not a valid record".to_owned())
        })
        .collect::<Finding<_>>()?;
    let stage = if seats.is_empty() {
        None
    } else {
        Some(
            CommitteeStage::for_key_holders(seats.len())
                .ok_or_else(|| format!("{} key holders is not a committee stage", seats.len()))?,
        )
    };
    let mut committee_keys = BTreeSet::new();
    for seat in &seats {
        seat.verify()
            .map_err(|_| "a committee seat is not signed by its operator and its committee key")?;
        if seat.record.chain_genesis_hash != registered.chain_genesis_hash
            || seat.record.pool_provider_key != registered.provider_key
        {
            return Err("a committee seat was issued for another pool or chain".to_owned());
        }
        if !committee_keys.insert(seat.record.committee_key) {
            return Err("two seats use the same committee key".to_owned());
        }
    }
    let seat_operators: BTreeSet<[u8; 32]> =
        seats.iter().map(|seat| seat.record.operator_key).collect();
    if let Some(stage) = stage {
        check_committee_composition(
            stage,
            &registered.provider_key,
            &seats
                .iter()
                .map(|seat| CommitteeSeat {
                    operator_id: seat.record.operator_key,
                    class: match seat.record.class {
                        SeatHolderClass::Provider => SeatClass::Provider,
                        SeatHolderClass::Wallet => SeatClass::Wallet,
                    },
                })
                .collect::<Vec<_>>(),
        )
        .map_err(|rule| format!("the committee breaks a seat rule: {rule:?}"))?;
        report.checked.push(format!(
            "committee: stage {}, {} seats, each signed by its operator and its committee key; the provider holds none",
            stage.number(),
            seats.len()
        ));
    } else {
        report
            .checked
            .push("committee: the pool has no staged committee".to_owned());
    }

    // ---- Takeover ------------------------------------------------------
    // A pool whose service went silent is finished by one of its standbys.
    // Its order events up to the head the key holders named are the old
    // key's; every event after is the standby's, and so are later rulings
    // and heads. The switch counts only with enough key holders' signed
    // confirmations for that standby.
    let (takeover_status, takeover) = source.get(&format!("{pool}/takeover"))?;
    let mut carried: Option<([u8; 32], u64)> = None;
    if takeover_status == 200 {
        if let Some(events) = takeover.get("carried_events").and_then(Value::as_u64) {
            let threshold = stage
                .map(|stage| stage.rules().threshold)
                .ok_or("a takeover of a pool with no committee")?;
            let confirmations: Vec<SignedSequencerTakeoverV1> = takeover
                .get("confirmations_hex")
                .and_then(Value::as_array)
                .ok_or("the takeover answer has no confirmations")?
                .iter()
                .map(|text| {
                    SignedSequencerTakeoverV1::decode(&unhex(
                        text.as_str().ok_or("a confirmation is not text")?,
                    )?)
                    .map_err(|_| "a takeover confirmation is not a valid record".to_owned())
                })
                .collect::<Finding<_>>()?;
            let new_key = confirmations
                .first()
                .ok_or("a takeover with no confirmations")?
                .record
                .new_sequencer_key;
            let mut by = BTreeSet::new();
            for confirmation in &confirmations {
                confirmation
                    .verify()
                    .map_err(|_| "a takeover confirmation's signature is invalid")?;
                let record = &confirmation.record;
                if record.pool_id != pool_id
                    || record.chain_genesis_hash != registered.chain_genesis_hash
                    || record.old_sequencer_key != sequencer_key
                    || record.new_sequencer_key != new_key
                    || !committee_keys.contains(&record.committee_key)
                {
                    return Err(
                        "a takeover confirmation is not one of this pool's key holders' for this standby"
                            .to_owned(),
                    );
                }
                by.insert(record.committee_key);
            }
            if by.len() < threshold {
                return Err(format!(
                    "the takeover is confirmed by {} key holders; the pool's collateral needs {threshold}",
                    by.len()
                ));
            }
            report.checked.push(format!(
                "takeover: {} key holders confirmed standby {}; its key signs the record after event {events}",
                by.len(),
                hex(&new_key)
            ));
            carried = Some((new_key, events));
        }
    }
    let signs_later = |key: &[u8; 32]| carried.is_some_and(|(new_key, _)| new_key == *key);

    // ---- Blocks ---------------------------------------------------------
    let head = fetch(source, &format!("{pool}/head"))?;
    let head_sequence = head.get("sequence").and_then(Value::as_u64).unwrap_or(0);
    let mut blocks: Vec<SignedPoolBlockV1> = Vec::new();
    let mut accepted: BTreeMap<[u8; 32], Accepted> = BTreeMap::new();
    // Each block of a pool with key holders counts only with as many of
    // their signatures as the collateral needs (ABSL-BLOCKSIGN/1).
    let block_threshold = stage.map(|stage| stage.rules().threshold);
    let mut cosigned = 0_u64;
    let mut not_shown = 0_u64;
    // The order events each block pins: (block, event count, last hash).
    let mut pins: Vec<(u64, u64, [u8; 32])> = Vec::new();
    // The judging log each block pins: (block, entry count, log hash).
    let mut judging_pins: Vec<(u64, u64, [u8; 32])> = Vec::new();
    for sequence in 1..=head_sequence {
        let block = SignedPoolBlockV1::decode(&unhex(text(
            &fetch(source, &format!("{pool}/blocks/{sequence}"))?,
            "block_hex",
        )?)?)
        .map_err(|_| format!("block {sequence} is not a valid record"))?;
        block
            .verify()
            .map_err(|_| format!("block {sequence}: the signature is invalid"))?;
        let body = &block.block;
        if body.sequencer_key != sequencer_key {
            return Err(format!(
                "block {sequence} is signed by a different sequencer key"
            ));
        }
        if body.pool_id != pool_id
            || body.chain_genesis_hash != registered.chain_genesis_hash
            || body.sequence != sequence
        {
            return Err(format!(
                "block {sequence} belongs to another pool, chain or position"
            ));
        }
        body.validate()
            .map_err(|_| format!("block {sequence} breaks the format rules"))?;
        if let Some(threshold) = block_threshold {
            let (code, signed) = source.get(&format!("{pool}/blocks/{sequence}/signatures"))?;
            if code == 200 {
                let hash = body
                    .block_hash()
                    .map_err(|_| format!("block {sequence} cannot be hashed"))?;
                let mut by = BTreeSet::new();
                for text in signed
                    .get("signatures_hex")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        format!("block {sequence}: the signatures answer is malformed")
                    })?
                {
                    let signature = SignedBlockSignatureV1::decode(&unhex(
                        text.as_str()
                            .ok_or_else(|| format!("block {sequence}: a signature is not text"))?,
                    )?)
                    .map_err(|_| {
                        format!("block {sequence}: a key holder's signature is invalid")
                    })?;
                    let record = &signature.record;
                    if record.pool_id != pool_id
                        || record.chain_genesis_hash != registered.chain_genesis_hash
                        || record.block_sequence != sequence
                        || record.block_hash != hash
                        || !committee_keys.contains(&record.committee_key)
                    {
                        return Err(format!(
                            "block {sequence}: a signature is not one of this pool's key holders' on this block"
                        ));
                    }
                    by.insert(record.committee_key);
                    match pins.last() {
                        Some((at, count, hash)) if *at == sequence => {
                            if (*count, *hash) != (record.event_count, record.event_hash) {
                                return Err(format!(
                                    "block {sequence}: its key holders pin different order events"
                                ));
                            }
                        }
                        _ => pins.push((sequence, record.event_count, record.event_hash)),
                    }
                    match judging_pins.last() {
                        Some((at, count, hash)) if *at == sequence => {
                            if (*count, *hash) != (record.judging_count, record.judging_hash) {
                                return Err(format!(
                                    "block {sequence}: its key holders pin different judging logs"
                                ));
                            }
                        }
                        _ => {
                            judging_pins.push((sequence, record.judging_count, record.judging_hash))
                        }
                    }
                }
                if by.len() < threshold {
                    return Err(format!(
                        "block {sequence} is signed by {} key holders; the pool's collateral needs {threshold}",
                        by.len()
                    ));
                }
                cosigned += 1;
            } else {
                not_shown += 1;
            }
        }
        if body.net_base_sats != net_base
            || body.aggregate_cap_sats != registered.aggregate_cap_sats
        {
            return Err(format!(
                "block {sequence} states a net base or order limit the registration does not"
            ));
        }
        if let Some(previous) = blocks.last() {
            body.verify_successor_of(&previous.block)
                .map_err(|_| format!("block {sequence} does not follow block {}", sequence - 1))?;
        }
        let mut taken = 0_u64;
        for entry in &body.entries {
            if entry.decision != PoolBlockDecision::Accepted {
                continue;
            }
            taken = taken
                .checked_add(entry.sats_amount)
                .ok_or_else(|| format!("block {sequence}: accepted amounts overflow"))?;
            if accepted
                .insert(
                    entry.order_id,
                    Accepted {
                        block_sequence: sequence,
                        queue_sequence: entry.queue_sequence,
                        sats: entry.sats_amount,
                        request_commitment: entry.request_commitment,
                        committed_at: body.committed_at,
                    },
                )
                .is_some()
            {
                return Err(format!(
                    "order {} is accepted twice",
                    short(&entry.order_id)
                ));
            }
        }
        if body.active_exposure_before.checked_add(taken) != Some(body.active_exposure_after) {
            return Err(format!(
                "block {sequence}: open orders after the block are not those before it plus what it accepted"
            ));
        }
        blocks.push(block);
    }
    if let Some(threshold) = block_threshold {
        if cosigned > 0 {
            report.checked.push(format!(
                "blocks: {cosigned} each signed by at least {threshold} of the pool's key holders"
            ));
        }
        if not_shown > 0 {
            report.not_checked.push(format!(
                "that {not_shown} block(s) were signed by the pool's key holders: the service shows no key holders' signatures for them (a record from before blocks were signed together)"
            ));
        }
    }
    if let Some(last) = blocks.last() {
        let stated = fixed32(text(&head, "block_hash")?)?;
        if last
            .block
            .block_hash()
            .map_err(|_| "the last block cannot be hashed")?
            != stated
        {
            return Err("the head the service states is not the hash of its last block".to_owned());
        }
    }
    report.blocks = head_sequence;
    report.orders_accepted = accepted.len() as u64;
    report.checked.push(format!(
        "blocks: {head_sequence} signed by the sequencer key, each linked to the one before; {} orders accepted",
        accepted.len()
    ));

    // ---- Order events ---------------------------------------------------
    let events_answer = fetch(source, &format!("{pool}/events"))?;
    let events: Vec<SignedPoolLifecycleEventV1> = events_answer
        .get("events")
        .and_then(Value::as_array)
        .ok_or("the events answer has no events list")?
        .iter()
        .enumerate()
        .map(|(index, event)| {
            let bytes = unhex(event.as_str().ok_or("an event is not text")?)?;
            let signer = match carried {
                Some((new_key, events)) if index as u64 >= events => new_key,
                _ => sequencer_key,
            };
            let event = SignedPoolLifecycleEventV1::decode(&bytes, &signer).map_err(|_| {
                format!(
                    "event {} is not a valid record of this sequencer",
                    index + 1
                )
            })?;
            event
                .verify(&signer)
                .map_err(|_| format!("event {}: a signature is invalid", index + 1))?;
            Ok(event)
        })
        .collect::<Finding<_>>()?;
    let mut stages: BTreeMap<[u8; 32], Stage> = BTreeMap::new();
    let mut releases: Vec<u64> = Vec::new();
    let mut previous_hash = [0_u8; 32];
    for (index, event) in events.iter().enumerate() {
        let number = index as u64 + 1;
        let record = &event.record;
        let action = &record.action;
        if record.event_sequence != number || record.previous_event_hash != previous_hash {
            return Err(format!(
                "event {number} does not follow the event before it: one is missing, added or reordered"
            ));
        }
        previous_hash = event
            .event_hash()
            .map_err(|_| format!("event {number} cannot be hashed"))?;
        if action.pool_id != pool_id || action.chain_genesis_hash != registered.chain_genesis_hash {
            return Err(format!("event {number} belongs to another pool or chain"));
        }
        let order = accepted.get(&action.order_id).ok_or_else(|| {
            format!(
                "event {number} is about order {}, which no block accepted",
                short(&action.order_id)
            )
        })?;
        if action.accepted_block_sequence != order.block_sequence
            || action.queue_sequence != order.queue_sequence
            || action.sats_amount != order.sats
            || action.request_commitment != order.request_commitment
        {
            return Err(format!(
                "event {number} does not match the block entry of order {}",
                short(&action.order_id)
            ));
        }
        let at = record.appended_at;
        let stage = stages.entry(action.order_id).or_insert(Stage::Open);
        *stage = match (action.kind, *stage) {
            (PoolOrderActionKind::FiatPaid, Stage::Open) => {
                if action.actor_key != registered.provider_key {
                    return Err(format!(
                        "event {number}: fiat was reported paid by a key that is not the pool's provider"
                    ));
                }
                Stage::Paid { at }
            }
            (PoolOrderActionKind::Appeal, Stage::Paid { at: paid_at }) => {
                if at < paid_at || at > paid_at.saturating_add(PAID_APPEAL_WINDOW_SECONDS) {
                    return Err(format!(
                        "event {number}: the appeal was recorded outside the 30-minute window"
                    ));
                }
                report.appeals += 1;
                Stage::Appealed
            }
            (PoolOrderActionKind::Appeal, Stage::Open) => {
                if at < silent_provider_appeal_opens_at(order.committed_at) {
                    return Err(format!(
                        "event {number}: an appeal against a silent provider was recorded too early"
                    ));
                }
                report.appeals += 1;
                Stage::Appealed
            }
            (PoolOrderActionKind::Release, Stage::Paid { at: paid_at }) => {
                if at < paid_at.saturating_add(PAID_APPEAL_WINDOW_SECONDS) {
                    return Err(format!(
                        "event {number}: the order was closed before its appeal window ended"
                    ));
                }
                releases.push(order.sats);
                Stage::ReleasedUnappealed
            }
            (PoolOrderActionKind::Release, Stage::Appealed) => {
                releases.push(order.sats);
                Stage::ReleasedAfterAppeal
            }
            _ => {
                return Err(format!(
                    "event {number} is out of order for order {}",
                    short(&action.order_id)
                ));
            }
        };
    }
    report.events = events.len() as u64;
    report.checked.push(format!(
        "events: {} signed by the sequencer and by the provider or payer who acted, in an unbroken chain, each in a legal order and time",
        events.len()
    ));

    // ---- Order events pinned by the key holders -------------------------
    if !pins.is_empty() {
        let mut last = 0_u64;
        for (block, count, hash) in &pins {
            if *count < last {
                return Err(format!(
                    "block {block} pins fewer order events than the block before it"
                ));
            }
            last = *count;
            let expected = match usize::try_from(*count).map_err(|_| "event count")? {
                0 => [0; 32],
                count => events
                    .get(count - 1)
                    .ok_or_else(|| {
                        format!("block {block} pins order events the record does not hold")
                    })?
                    .event_hash()
                    .map_err(|_| "an event cannot be hashed".to_owned())?,
            };
            if expected != *hash {
                return Err(format!(
                    "block {block} pins order events that are not the record's"
                ));
            }
        }
        report.checked.push(format!(
            "order events: the key holders pinned {last} of {} with the blocks they signed",
            events.len()
        ));
        if (last as usize) < events.len() {
            report.not_checked.push(format!(
                "the times of the {} newest order event(s): no block the key holders signed pins them yet",
                events.len() - last as usize
            ));
        }
    }

    // ---- Open orders across blocks --------------------------------------
    // Between two blocks the total of open orders may only fall by orders
    // that were closed, and events record every closing in order.
    let mut closed = releases.iter();
    let mut carried = 0_u64;
    for block in &blocks {
        let body = &block.block;
        let mut fall = carried
            .checked_sub(body.active_exposure_before)
            .ok_or_else(|| {
                format!(
                    "block {}: open orders rose between blocks with nothing accepted",
                    body.sequence
                )
            })?;
        while fall > 0 {
            let sats = closed.next().ok_or_else(|| {
                format!(
                    "block {}: open orders fell by more than the orders that were closed",
                    body.sequence
                )
            })?;
            fall = fall.checked_sub(*sats).ok_or_else(|| {
                format!(
                    "block {}: open orders fell by an amount no closed order explains",
                    body.sequence
                )
            })?;
        }
        carried = body.active_exposure_after;
    }
    let open_now = carried.saturating_sub(closed.sum::<u64>());
    report.checked.push(format!(
        "open orders: every fall between blocks is explained by closed orders; {open_now} sats open now"
    ));

    // ---- Judging --------------------------------------------------------
    let threshold = stage.map(|stage| stage.rules().threshold);
    let mut outside_draws = 0_u64;
    let mut drawn_on_chain = 0_u64;
    let mut refunds_closed = 0_u64;
    let mut refunds_on_chain = 0_u64;
    for (order_id, stage_now) in &stages {
        if !matches!(stage_now, Stage::Appealed | Stage::ReleasedAfterAppeal) {
            continue;
        }
        let name = short(order_id);
        let path = format!("{pool}/orders/{}/judging", hex(order_id));
        let (status, judging) = source.get(&path)?;
        let decision_view = if status == 200 {
            judging
                .get("decision")
                .filter(|decision| !decision.is_null())
        } else if status == 404 {
            None
        } else {
            return Err(format!("GET {path} answered HTTP {status}"));
        };
        let Some(decision_view) = decision_view else {
            if *stage_now == Stage::ReleasedAfterAppeal {
                return Err(format!(
                    "order {name} was closed after an appeal, but no decision is published"
                ));
            }
            continue;
        };
        let judges: Vec<[u8; 32]> = judging
            .get("judges")
            .and_then(Value::as_array)
            .ok_or("the judging answer has no judges list")?
            .iter()
            .map(|judge| fixed32(text(judge, "judge_key")?))
            .collect::<Finding<_>>()?;
        let decision = SignedJudgeDecisionV1::decode(&unhex(text(decision_view, "decision_hex")?)?)
            .map_err(|_| format!("order {name}: the decision is not a valid record"))?;
        decision
            .verify()
            .map_err(|_| format!("order {name}: the decision's signature is invalid"))?;
        let ruling = &decision.record;
        if ruling.sequencer_key != sequencer_key && !signs_later(&ruling.sequencer_key) {
            return Err(format!(
                "order {name}: the decision is signed by a different sequencer key"
            ));
        }
        if ruling.pool_id != pool_id
            || ruling.order_id != *order_id
            || ruling.chain_genesis_hash != registered.chain_genesis_hash
        {
            return Err(format!("order {name}: the decision is for another order"));
        }
        let votes: Vec<SignedJudgeVoteV1> = decision_view
            .get("votes_hex")
            .and_then(Value::as_array)
            .ok_or("the decision has no votes list")?
            .iter()
            .map(|vote| {
                SignedJudgeVoteV1::decode(&unhex(vote.as_str().ok_or("a vote is not text")?)?)
                    .map_err(|_| {
                        format!("order {name}: a vote is not a valid record signed by the judge it names")
                    })
            })
            .collect::<Finding<_>>()?;
        let mut voters = BTreeSet::new();
        let (mut for_refund, mut for_no_refund) = (0_usize, 0_usize);
        for vote in &votes {
            vote.verify()
                .map_err(|_| format!("order {name}: a vote is not signed by the judge it names"))?;
            let cast = &vote.record;
            if cast.pool_id != pool_id
                || cast.order_id != *order_id
                || cast.chain_genesis_hash != registered.chain_genesis_hash
                || cast.round != ruling.round
            {
                return Err(format!(
                    "order {name}: a vote was cast for another order or round"
                ));
            }
            if !judges.contains(&cast.judge_key) {
                return Err(format!(
                    "order {name}: a vote comes from someone who was not asked to judge"
                ));
            }
            if !voters.insert(cast.judge_key) {
                return Err(format!("order {name}: a judge is counted twice"));
            }
            match cast.outcome {
                JudgeOutcome::Refund => for_refund += 1,
                JudgeOutcome::NoRefund => for_no_refund += 1,
            }
        }
        if JudgeDecisionV1::votes_commitment_for(&votes)
            .map_err(|_| format!("order {name}: the votes cannot be committed to"))?
            != ruling.votes_commitment
        {
            return Err(format!(
                "order {name}: the published votes are not the votes the decision commits to"
            ));
        }
        let counted = match ruling.outcome {
            JudgeOutcome::Refund => for_refund,
            JudgeOutcome::NoRefund => for_no_refund,
        };
        if usize::from(ruling.votes_for) != counted
            || usize::from(ruling.panel_size) != judges.len()
        {
            return Err(format!(
                "order {name}: the decision's count does not match the votes and judges published"
            ));
        }
        match ruling.body {
            JudgingBody::OutsideJudges => {
                if counted < votes_to_decide(judges.len()) {
                    return Err(format!(
                        "order {name}: the decision has no majority of its judges"
                    ));
                }
                if judges.iter().any(|judge| {
                    seat_operators.contains(judge) || *judge == registered.provider_key
                }) {
                    return Err(format!(
                        "order {name}: an outside judge holds one of the pool's keys or is its provider"
                    ));
                }
                // Repeat the draw from the published list.
                let stage = stage.ok_or("an outside-judge decision on a pool with no committee")?;
                let entropy = fixed32(text(&judging, "draw_entropy")?)?;
                let listed = fetch(
                    source,
                    &format!("{pool}/orders/{}/judging/candidates", hex(order_id)),
                )
                .map_err(|_| {
                    format!("order {name}: the list of who could be drawn is not published")
                })?;
                let mut lists: BTreeMap<u64, Vec<[u8; 32]>> = BTreeMap::new();
                for entry in listed
                    .get("rounds")
                    .and_then(Value::as_array)
                    .ok_or("the candidates answer has no rounds")?
                {
                    let round = entry
                        .get("round")
                        .and_then(Value::as_u64)
                        .ok_or("a candidates round has no number")?;
                    let keys = entry
                        .get("candidates")
                        .and_then(Value::as_array)
                        .ok_or("a candidates round has no list")?
                        .iter()
                        .map(|key| fixed32(key.as_str().ok_or("a candidate is not text")?))
                        .collect::<Finding<Vec<_>>>()?;
                    lists.insert(round, keys);
                }
                let candidates = lists.get(&u64::from(ruling.round)).ok_or_else(|| {
                    format!("order {name}: no list is published for the round that decided")
                })?;
                if candidates
                    .iter()
                    .any(|key| seat_operators.contains(key) || *key == registered.provider_key)
                {
                    return Err(format!(
                        "order {name}: the list of who could be drawn names a key holder or the provider"
                    ));
                }
                if ruling.round > 1 {
                    let first = lists.get(&1).ok_or_else(|| {
                        format!("order {name}: the first list of who could be drawn is missing")
                    })?;
                    if candidates.iter().any(|key| !first.contains(key)) {
                        return Err(format!(
                            "order {name}: a later list names someone who was not on the first list"
                        ));
                    }
                }
                let mut asked = judges.clone();
                asked.sort_unstable();
                if draw_outside_judges(
                    &entropy,
                    &pool_id,
                    order_id,
                    ruling.round,
                    candidates,
                    outside_judges_per_case(stage),
                ) != asked
                {
                    return Err(format!(
                        "order {name}: the judges asked are not the ones the draw picks from the published list"
                    ));
                }
                if let Some(chain) = chain {
                    let seen = listed
                        .get("seen_at_height")
                        .and_then(Value::as_u64)
                        .ok_or_else(|| {
                            format!("order {name}: the list does not say when the appeal was seen")
                        })?;
                    match chain.block_height(&entropy)? {
                        Some(height) if u64::from(height) > seen => {}
                        Some(_) => {
                            return Err(format!(
                                "order {name}: the draw's block is not newer than the list it drew from"
                            ));
                        }
                        None => {
                            return Err(format!(
                                "order {name}: the draw's value is not a block in your node's chain"
                            ));
                        }
                    }
                    drawn_on_chain += 1;
                }
                outside_draws += 1;
            }
            JudgingBody::KeyHolders | JudgingBody::KeyHoldersSecondVote => {
                if judges.iter().copied().collect::<BTreeSet<_>>() != seat_operators {
                    return Err(format!(
                        "order {name}: the key holders asked to judge are not the pool's seat holders"
                    ));
                }
                let threshold =
                    threshold.ok_or("a key-holder decision on a pool with no committee")?;
                let second = ruling.body == JudgingBody::KeyHoldersSecondVote;
                let follows = match key_holder_ruling(
                    judges.len(),
                    threshold,
                    for_refund,
                    for_no_refund,
                    second,
                ) {
                    KeyHolderRuling::NoRefund => ruling.outcome == JudgeOutcome::NoRefund,
                    KeyHolderRuling::Refund | KeyHolderRuling::BindingRefund => {
                        ruling.outcome == JudgeOutcome::Refund
                    }
                    KeyHolderRuling::Undecided | KeyHolderRuling::SecondVote => false,
                };
                if !follows {
                    return Err(format!(
                        "order {name}: the decision does not follow from the votes under the key-holder rule"
                    ));
                }
            }
        }
        report.decisions += 1;
        report.votes += votes.len() as u64;
        if *stage_now == Stage::ReleasedAfterAppeal && ruling.outcome == JudgeOutcome::Refund {
            let refund = fetch(source, &format!("{pool}/orders/{}/refund", hex(order_id)))
                .map_err(|_| {
                    format!("order {name} was closed as refunded, but no refund is published")
                })?;
            if !refund.get("paid_at").is_some_and(Value::is_u64) {
                return Err(format!(
                    "order {name} was closed as refunded before the service recorded the refund as paid"
                ));
            }
            if refund.get("refund_sats").and_then(Value::as_u64)
                != accepted.get(order_id).map(|order| order.sats)
            {
                return Err(format!(
                    "order {name}: the refund is not the order's full amount"
                ));
            }
            if let Some(chain) = chain {
                let txid = text(&refund, "txid")?;
                let sats = refund
                    .get("refund_sats")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                match chain.transaction(txid)? {
                    Some((confirmations, outputs)) if confirmations >= 6 => {
                        if !outputs.contains(&sats) {
                            return Err(format!(
                                "order {name}: the refund transaction on your node pays no output of the order's amount"
                            ));
                        }
                    }
                    Some((confirmations, _)) => {
                        return Err(format!(
                            "order {name} was closed as refunded, but its refund has {confirmations} confirmation(s) on your node"
                        ));
                    }
                    None => {
                        return Err(format!(
                            "order {name} was closed as refunded, but your node does not know its refund transaction"
                        ));
                    }
                }
                refunds_on_chain += 1;
            }
            refunds_closed += 1;
        }
    }
    report.checked.push(format!(
        "judging: {} appeals, {} decided; {} votes, each signed by a judge who was asked; every decision follows from its votes",
        report.appeals, report.decisions, report.votes
    ));
    if outside_draws > 0 {
        report.checked.push(format!(
            "draws: {outside_draws} outside-judge draw(s) repeated from the published list of who could be drawn; the judges asked are the ones it picks"
        ));
    }

    // ---- Judging log pinned by the key holders ---------------------------
    if judging_pins.iter().any(|(_, count, _)| *count > 0) {
        let mut log: Vec<(JudgingEntryV1, [u8; 32])> = Vec::new();
        let mut hash = [0; 32];
        loop {
            let page = fetch(
                source,
                &format!("{pool}/judging/log?from={}", log.len() + 1),
            )?;
            let entries = page
                .get("entries")
                .and_then(Value::as_array)
                .ok_or("the judging log answer has no entries")?;
            if entries.is_empty() {
                break;
            }
            for item in entries {
                let bytes = unhex(text(item, "entry_hex")?)?;
                let entry = JudgingEntryV1::decode(&bytes).map_err(|_| {
                    format!("judging log entry {}: not a valid entry", log.len() + 1)
                })?;
                hash = next_log_hash(&hash, &bytes);
                if fixed32(text(item, "log_hash")?)? != hash {
                    return Err(format!(
                        "judging log entry {}: the log's hashes do not chain",
                        log.len() + 1
                    ));
                }
                log.push((entry, hash));
            }
        }
        let mut last = 0_u64;
        for (block, count, pinned) in &judging_pins {
            if *count < last {
                return Err(format!(
                    "block {block} pins fewer judging entries than the block before it"
                ));
            }
            last = *count;
            let expected = match usize::try_from(*count).map_err(|_| "judging count")? {
                0 => [0; 32],
                count => {
                    log.get(count - 1)
                        .ok_or_else(|| {
                            format!("block {block} pins judging entries the log does not hold")
                        })?
                        .1
                }
            };
            if expected != *pinned {
                return Err(format!(
                    "block {block} pins a judging log that is not the service's"
                ));
            }
        }
        // Each logged decision is the votes logged for its round, by judges
        // that round drew, and is the decision the judging route shows.
        let mut logged_votes = 0_u64;
        for (entry, _) in &log {
            match entry {
                JudgingEntryV1::Vote { vote, .. } => {
                    let drawn = log.iter().any(|(entry, _)| {
                        matches!(entry, JudgingEntryV1::Draw { order_id, round, judges, .. }
                            if *order_id == vote.record.order_id
                                && *round == vote.record.round
                                && judges.contains(&vote.record.judge_key))
                    });
                    if !drawn {
                        return Err(format!(
                            "order {}: the judging log counts a vote by a judge its round did not draw",
                            short(&vote.record.order_id)
                        ));
                    }
                    logged_votes += 1;
                }
                JudgingEntryV1::Decision { decision } => {
                    let record = &decision.record;
                    let of_round: Vec<SignedJudgeVoteV1> = log
                        .iter()
                        .filter_map(|(entry, _)| match entry {
                            JudgingEntryV1::Vote { vote, .. }
                                if vote.record.order_id == record.order_id
                                    && vote.record.round == record.round =>
                            {
                                Some(vote.clone())
                            }
                            _ => None,
                        })
                        .collect();
                    if JudgeDecisionV1::votes_commitment_for(&of_round)
                        .map_err(|_| "a logged vote cannot be encoded")?
                        != record.votes_commitment
                    {
                        return Err(format!(
                            "order {}: the logged decision is not the votes logged for its round",
                            short(&record.order_id)
                        ));
                    }
                    let shown = fetch(
                        source,
                        &format!("{pool}/orders/{}/judging", hex(&record.order_id)),
                    )?;
                    let published = shown
                        .get("decision")
                        .and_then(|decision| decision.get("decision_hex"))
                        .and_then(Value::as_str)
                        .map(unhex)
                        .transpose()?;
                    if published.as_deref()
                        != Some(
                            decision
                                .encode()
                                .map_err(|_| "a logged decision cannot be encoded")?
                                .as_slice(),
                        )
                    {
                        return Err(format!(
                            "order {}: the decision the service shows is not the one in the judging log",
                            short(&record.order_id)
                        ));
                    }
                }
                _ => {}
            }
        }
        report.checked.push(format!(
            "judging log: {} entries, chained; the key holders pinned {last} with the blocks they signed; {logged_votes} vote(s) by drawn judges; every logged decision is its round's logged votes",
            log.len()
        ));
        if (last as usize) < log.len() {
            report.not_checked.push(format!(
                "the {} newest judging entr(ies): no block the key holders signed pins them yet",
                log.len() - last as usize
            ));
        }
    }

    // ---- Signed heads ----------------------------------------------------
    let mut lists: Vec<JudgeListV1> = Vec::new();
    for (order_id, stage_now) in &stages {
        if !matches!(stage_now, Stage::Appealed | Stage::ReleasedAfterAppeal) {
            continue;
        }
        let path = format!("{pool}/orders/{}/judging/candidates", hex(order_id));
        let (status, listed) = source.get(&path)?;
        if status == 404 {
            continue;
        }
        if status != 200 {
            return Err(format!("GET {path} answered HTTP {status}"));
        }
        for entry in listed
            .get("rounds")
            .and_then(Value::as_array)
            .ok_or("the candidates answer has no rounds")?
        {
            lists.push(JudgeListV1 {
                order_id: *order_id,
                round: entry
                    .get("round")
                    .and_then(Value::as_u64)
                    .and_then(|round| u8::try_from(round).ok())
                    .ok_or("a candidates round has no number")?,
                candidates: entry
                    .get("candidates")
                    .and_then(Value::as_array)
                    .ok_or("a candidates round has no list")?
                    .iter()
                    .map(|key| fixed32(key.as_str().ok_or("a candidate is not text")?))
                    .collect::<Finding<Vec<_>>>()?,
            });
        }
    }
    // A head is contained in the record when the record has, at the head's
    // position, exactly what the head names. The record may have moved on.
    let contains = |head: &SignedLedgerHeadV1, whose: &str| -> Finding<()> {
        head.verify()
            .map_err(|_| format!("{whose}: the signature is invalid"))?;
        let at = &head.record;
        if at.sequencer_key != sequencer_key && !signs_later(&at.sequencer_key) {
            return Err(format!("{whose} is signed by a different sequencer key"));
        }
        if at.pool_id != pool_id || at.chain_genesis_hash != registered.chain_genesis_hash {
            return Err(format!("{whose} is for another pool or chain"));
        }
        let missing = |what: &str| {
            format!(
                "the record shown does not contain {whose}: {what}. The sequencer is hiding entries or showing another record"
            )
        };
        let block_hash = match usize::try_from(at.block_sequence) {
            Ok(0) => blocks.first().map(|block| block.block.previous_block_hash),
            Ok(sequence) => Some(
                blocks
                    .get(sequence - 1)
                    .ok_or_else(|| missing("it has fewer blocks than the head"))?
                    .block
                    .block_hash()
                    .map_err(|_| "a block cannot be hashed".to_owned())?,
            ),
            Err(_) => return Err(missing("it has fewer blocks than the head")),
        };
        if block_hash.is_some_and(|hash| hash != at.block_hash) {
            return Err(missing("it has another block at the head's sequence"));
        }
        if at.event_count > 0 {
            let event = usize::try_from(at.event_count)
                .ok()
                .and_then(|count| events.get(count - 1))
                .ok_or_else(|| missing("it has fewer events than the head"))?;
            if event
                .event_hash()
                .map_err(|_| "an event cannot be hashed".to_owned())?
                != at.event_hash
            {
                return Err(missing("it has another event at the head's position"));
            }
        }
        let listed = lists.len() as u64;
        if at.judge_list_count > listed {
            return Err(missing("it has fewer judge lists than the head"));
        }
        if at.judge_list_count == listed
            && judge_lists_commitment(&lists) != at.judge_lists_commitment
        {
            return Err(missing(
                "its judge lists are not the ones the head commits to",
            ));
        }
        Ok(())
    };
    // Count the key holders whose countersignature on a head is valid.
    let countersigned = |head: &SignedLedgerHeadV1, view: &Value| -> Finding<u64> {
        let mut witnesses = BTreeSet::new();
        for entry in view
            .get("countersignatures")
            .and_then(Value::as_array)
            .ok_or("the head answer has no countersignatures list")?
        {
            let witness = fixed32(text(entry, "witness_key_hex")?)?;
            let signature: [u8; 64] = unhex(text(entry, "signature_hex")?)?
                .try_into()
                .map_err(|_| "a countersignature is not 64 bytes".to_owned())?;
            if !seat_operators.contains(&witness) {
                return Err(
                    "a head is countersigned by a key that holds no seat on this pool".to_owned(),
                );
            }
            head.verify_countersignature(&witness, &signature)
                .map_err(|_| "a countersignature on the head is invalid".to_owned())?;
            witnesses.insert(witness);
        }
        Ok(witnesses.len() as u64)
    };
    let describe = |head: &SignedLedgerHeadV1| {
        format!(
            "block {}, event {}, {} judge list(s), signed at Bitcoin height {}",
            head.record.block_sequence,
            head.record.event_count,
            head.record.judge_list_count,
            head.record.chain_height
        )
    };
    report.key_holders = seat_operators.len() as u64;
    let (status, served) = (head_status, served_head);
    let mut served_heads: Vec<SignedLedgerHeadV1> = Vec::new();
    if status == 200 {
        let decode = |view: &Value| -> Finding<SignedLedgerHeadV1> {
            SignedLedgerHeadV1::decode(&unhex(text(view, "head_hex")?)?)
                .map_err(|_| "the signed head is not a valid record".to_owned())
        };
        let latest = decode(&served)?;
        contains(&latest, "the head the service signed")?;
        let by = countersigned(&latest, &served)?;
        report.checked.push(format!(
            "head: the sequencer signed {}; the record contains it; countersigned by {by} of {} key holders",
            describe(&latest),
            report.key_holders
        ));
        report.head_countersigned_by = by;
        if let Some(view) = served
            .get("last_countersigned")
            .filter(|view| !view.is_null())
        {
            let witnessed = decode(view)?;
            if witnessed != latest {
                contains(&witnessed, "the last countersigned head")?;
                let by = countersigned(&witnessed, view)?;
                report.checked.push(format!(
                    "head: the last one key holders countersigned is {}, by {by} of {}; the record contains it",
                    describe(&witnessed),
                    report.key_holders
                ));
                served_heads.push(witnessed);
            }
        }
        served_heads.push(latest.clone());
        report.head = Some(latest);
    } else if status != 404 {
        return Err(format!("GET {head_path} answered HTTP {status}"));
    }
    for (number, kept) in kept_heads.iter().enumerate() {
        let whose = format!("kept head {}", number + 1);
        contains(kept, &whose)?;
        for served in &served_heads {
            if let Some(fault) = heads_conflict(kept, served)
                .map_err(|_| format!("{whose}: the signature is invalid"))?
            {
                return Err(format!(
                    "{whose} and the head the service shows now cannot both be true ({fault:?}): the two signed heads are a proof that the sequencer showed two records"
                ));
            }
        }
        report.checked.push(format!(
            "kept head {}: the record contains the head you hold ({})",
            number + 1,
            describe(kept)
        ));
    }

    // ---- The collateral on Bitcoin -------------------------------------
    // The script is rebuilt from the published keys, which must be the
    // registration's provider and the seats' committee keys; the coins must
    // be the ones the registration commits to, unspent, at that script.
    let mut collateral_checked = false;
    let (collateral_status, collateral) = source.get(&format!("{pool}/collateral"))?;
    let moved_to = collateral
        .get("moved_to_pool_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if let Some(successor) = &moved_to {
        report.checked.push(format!(
            "collateral: the coins have moved on to pool {}; check that pool for them",
            &successor[..successor.len().min(12)]
        ));
    }
    if collateral_status == 200 && moved_to.is_none() {
        use absl_adapters::{
            bitcoin_descriptor::build_block7_state_descriptors_v1,
            bitcoin_script::Block7KeyProfileV1,
        };
        use absl_protocol::pool_registration::{PoolOutPointV1, PoolRegistrationV1};
        let keys = |name: &str| -> Finding<Vec<[u8; 32]>> {
            collateral
                .get(name)
                .and_then(Value::as_array)
                .ok_or_else(|| format!("the collateral answer has no {name}"))?
                .iter()
                .map(|key| fixed32(key.as_str().ok_or("a key is not text")?))
                .collect()
        };
        let profile = Block7KeyProfileV1 {
            policy_version: collateral
                .get("policy_version")
                .and_then(Value::as_u64)
                .and_then(|version| u16::try_from(version).ok())
                .ok_or("the collateral answer has no policy version")?,
            network: text(&collateral, "network")?
                .parse()
                .map_err(|_| "the collateral answer names no known network")?,
            provider_key: fixed32(text(&collateral, "provider_key")?)?,
            backup_key: fixed32(text(&collateral, "backup_key")?)?,
            committee_keys: keys("committee_keys")?,
        };
        if profile.provider_key != registered.provider_key {
            return Err(
                "the collateral's provider key is not the registered provider's".to_owned(),
            );
        }
        let profile_keys: BTreeSet<[u8; 32]> = profile.committee_keys.iter().copied().collect();
        if !committee_keys.is_empty() && profile_keys != committee_keys {
            return Err(
                "the collateral's committee keys are not the seats' committee keys".to_owned(),
            );
        }
        let validated = profile
            .validate()
            .map_err(|_| "the collateral's keys do not make a valid script")?;
        let descriptors = build_block7_state_descriptors_v1(
            &validated,
            fixed32(text(&collateral, "nums_tweak")?)?,
        )
        .map_err(|_| "the collateral's script cannot be rebuilt")?;
        if descriptors.c.descriptor_hash != registered.collateral_policy_hash {
            return Err(
                "the collateral's script is not the one the registration commits to".to_owned(),
            );
        }
        let mut outpoints = Vec::new();
        let mut shown = Vec::new();
        for outpoint in collateral
            .get("outpoints")
            .and_then(Value::as_array)
            .ok_or("the collateral answer has no outpoints")?
        {
            let txid_text = text(outpoint, "txid")?;
            let vout = outpoint
                .get("vout")
                .and_then(Value::as_u64)
                .and_then(|vout| u32::try_from(vout).ok())
                .ok_or("an outpoint has no output number")?;
            let mut txid = fixed32(txid_text)?;
            txid.reverse();
            outpoints.push(PoolOutPointV1 { txid, vout });
            shown.push((txid_text.to_owned(), vout));
        }
        if PoolRegistrationV1::outpoint_set_commitment(&outpoints)
            .map_err(|_| "the collateral's coins cannot be committed to")?
            != registered.outpoint_set_commitment
        {
            return Err(
                "the collateral's coins are not the ones the registration commits to".to_owned(),
            );
        }
        if let Some(chain) = chain {
            let minimum = collateral
                .get("minimum_confirmations")
                .and_then(Value::as_u64)
                .unwrap_or(6);
            let mut total = 0_u64;
            for (txid, vout) in &shown {
                match chain.unspent(txid, *vout)? {
                    Some((value, script, confirmations)) => {
                        if script != descriptors.c.script_pubkey_hex {
                            return Err(format!(
                                "collateral coin {txid}:{vout} on your node is not locked to the pool's script"
                            ));
                        }
                        if confirmations < minimum {
                            return Err(format!(
                                "collateral coin {txid}:{vout} has {confirmations} confirmation(s) on your node; the pool needs {minimum}"
                            ));
                        }
                        total = total.saturating_add(value);
                    }
                    None => {
                        return Err(format!(
                            "collateral coin {txid}:{vout} is spent or unknown on your node"
                        ));
                    }
                }
            }
            if total < registered.collateral_sats {
                return Err(format!(
                    "the collateral on your node is {total} sats; the registration says {}",
                    registered.collateral_sats
                ));
            }
            report.checked.push(format!(
                "Bitcoin: the collateral is {} coin(s), {total} sats, unspent and at least {minimum} deep on your node, locked to the script rebuilt from the provider's and the seats' keys",
                shown.len()
            ));
            collateral_checked = true;
        } else {
            report.checked.push(format!(
                "collateral: the script rebuilt from the provider's and the seats' keys is the registered one, and the {} coin(s) published are the ones the registration commits to",
                shown.len()
            ));
        }
    }

    // ---- What this cannot establish -------------------------------------
    if report.head.is_none() && kept_heads.is_empty() {
        report.not_checked.push(
            "that the record is complete and is the one others were shown: a sequencer could hide the newest entries or show two versions, and no signed head is published to hold it to"
                .to_owned(),
        );
    } else {
        report.not_checked.push(
            "that the record is complete past the heads checked here: entries added after a head and then hidden do not show. Ask a key holder for the head it holds and check against it with --kept-head"
                .to_owned(),
        );
    }
    if chain.is_some() {
        if drawn_on_chain > 0 {
            report.checked.push(format!(
                "Bitcoin: {drawn_on_chain} draw value(s) are blocks in your node's chain, each mined after its appeal was seen"
            ));
        }
        if refunds_on_chain > 0 {
            report.checked.push(format!(
                "Bitcoin: {refunds_on_chain} refund(s) confirmed at least six times on your node, each paying the order's amount"
            ));
        }
        if !collateral_checked && moved_to.is_none() {
            report.not_checked.push(
                "the collateral itself on Bitcoin: the service does not publish it for this pool (its coins may have moved to a successor; check that pool)"
                    .to_owned(),
            );
        }
    } else {
        report.not_checked.push(
            "anything on Bitcoin: that the collateral exists, that the seats' keys are the keys in its script, that a draw value is a real block. Check with --node-rpc"
                .to_owned(),
        );
        if refunds_closed > 0 {
            report.not_checked.push(format!(
                "that the {refunds_closed} refund(s) the service records as paid are confirmed on Bitcoin; check with --node-rpc"
            ));
        }
    }
    if outside_draws > 0 {
        report.not_checked.push(format!(
            "that the list behind the {outside_draws} outside-judge draw(s) is complete and was fixed before the draw block: a payer that finds itself left off sends its registration to a key holder, who refuses blocks until the service shows why; only someone who read the list before that block can vouch for the timing"
        ));
    }
    report.not_checked.push(
        "that each appeal was signed by the order's own payer, and that seat holders were admitted: those records are private"
            .to_owned(),
    );
    Ok(report)
}
