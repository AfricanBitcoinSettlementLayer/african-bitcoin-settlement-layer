//! The key holder's checks on a pool's judging log (`ABSL-JLOG/1`) before it
//! signs a block that pins it.
//!
//! A judge whose vote the service does not record can send it to a key
//! holder (`POST /v1/votes`). The key holder hands it to the service and
//! keeps it. It refuses to sign a block when the log shows that vote should
//! have been counted and was not: the judge was drawn in that round, the
//! vote came while the round's votes were open and before its deadline, and
//! the round has since ended without it, or the service said it recorded the
//! vote two minutes ago and the log still lacks it.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use absl_protocol::{
    block_signature::{MAX_EVENT_AGE_SECONDS, MAX_ORDER_WAIT_SECONDS},
    evidence::EvidenceParty,
    judge_vote::{JudgeDecisionV1, JudgeOutcome, SignedJudgeVoteV1},
    judging_log::{JUDGE_ANSWER_WINDOW_SECONDS, JudgingEntryV1, next_log_hash},
};
use serde_json::{Value, json};

use crate::{decode_hex, hex, request};

/// A vote a judge sent this key holder.
#[derive(Clone)]
pub(crate) struct HeldVote {
    pub vote: SignedJudgeVoteV1,
    pub hex: String,
    pub received_at: u64,
    /// When the service last answered that it recorded the vote.
    pub accepted_at: Option<u64>,
}

/// Keyed by pool, order, round and judge.
pub(crate) type Votes = Arc<Mutex<HashMap<([u8; 32], [u8; 32], u8, [u8; 32]), HeldVote>>>;

/// Keep a vote a judge sent here. `Err` with the reason to answer.
pub(crate) fn keep_vote(
    record: &str,
    chain: [u8; 32],
    votes: &Votes,
    now: u64,
) -> Result<(), &'static str> {
    let vote = decode_hex(record)
        .and_then(|bytes| SignedJudgeVoteV1::decode(&bytes).ok())
        .ok_or("not a signed judge vote")?;
    if vote.verify().is_err() || vote.record.chain_genesis_hash != chain {
        return Err("the vote does not verify on this chain");
    }
    let key = (
        vote.record.pool_id,
        vote.record.order_id,
        vote.record.round,
        vote.record.judge_key,
    );
    let mut votes = votes.lock().map_err(|_| "busy")?;
    votes.entry(key).or_insert(HeldVote {
        vote,
        hex: record.to_owned(),
        received_at: now,
        accepted_at: None,
    });
    Ok(())
}

/// The pool's whole judging log, decoded, with the log's hash after each.
fn fetch_log(service: &str, pool: &str) -> Result<Vec<(JudgingEntryV1, [u8; 32])>, String> {
    let mut entries = Vec::new();
    let mut hash = [0; 32];
    loop {
        let from = entries.len() + 1;
        let (code, page) = request(
            "GET",
            service,
            &format!("/v1/pools/{pool}/judging/log?from={from}"),
            &[],
            "",
        )?;
        if code != 200 {
            return Err(format!("the judging log answered HTTP {code}"));
        }
        let listed = page["entries"].as_array().cloned().unwrap_or_default();
        if listed.is_empty() {
            return Ok(entries);
        }
        for item in listed {
            let bytes = item["entry_hex"]
                .as_str()
                .and_then(decode_hex)
                .ok_or("a judging log entry is not hex")?;
            let entry = JudgingEntryV1::decode(&bytes)
                .map_err(|_| "a judging log entry does not verify")?;
            hash = next_log_hash(&hash, &bytes);
            if item["log_hash"].as_str() != Some(hex(&hash).as_str()) {
                return Err("the judging log's hashes do not chain".to_owned());
            }
            entries.push((entry, hash));
        }
    }
}

/// The pool id an entry belongs to.
fn entry_pool(entry: &JudgingEntryV1) -> Option<[u8; 32]> {
    match entry {
        JudgingEntryV1::Filing { filing, .. } => Some(filing.record.pool_id),
        JudgingEntryV1::Vote { vote, .. } => Some(vote.record.pool_id),
        JudgingEntryV1::Decision { decision } => Some(decision.record.pool_id),
        JudgingEntryV1::Draw { .. } | JudgingEntryV1::Deadline { .. } => None,
    }
}

/// Hand the votes judges sent here for `pool` to the service, again each
/// round until the log holds them. Runs whether or not a block waits.
pub(crate) fn hand_over(
    service: &str,
    votes: &Votes,
    at: u64,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    // Held votes go to the service, again each round until it records them,
    // each to its own pool's order.
    let held: Vec<HeldVote> = votes
        .lock()
        .map_err(|_| "the votes are unusable")?
        .values()
        .cloned()
        .collect();
    let mut logs: HashMap<[u8; 32], Vec<(JudgingEntryV1, [u8; 32])>> = HashMap::new();
    for vote in &held {
        let pool_id = vote.vote.record.pool_id;
        if !logs.contains_key(&pool_id) {
            logs.insert(pool_id, fetch_log(service, &hex(&pool_id))?);
        }
    }
    let recorded = |vote: &SignedJudgeVoteV1| {
        logs.get(&vote.record.pool_id).is_some_and(|log| {
            log.iter().any(|(entry, _)| {
                matches!(entry, JudgingEntryV1::Vote { vote: logged, .. }
                if logged.record.order_id == vote.record.order_id
                    && logged.record.round == vote.record.round
                    && logged.record.judge_key == vote.record.judge_key)
            })
        })
    };
    for vote in &held {
        if recorded(&vote.vote) {
            continue;
        }
        let record = &vote.vote.record;
        let (code, _) = request(
            "POST",
            service,
            &format!(
                "/v1/pools/{}/orders/{}/judging/votes",
                hex(&record.pool_id),
                hex(&record.order_id)
            ),
            &[],
            &json!({"record_hex": vote.hex}).to_string(),
        )?;
        if code == 202 {
            let key = (
                record.pool_id,
                record.order_id,
                record.round,
                record.judge_key,
            );
            if let Some(kept) = votes
                .lock()
                .map_err(|_| "the votes are unusable")?
                .get_mut(&key)
            {
                kept.accepted_at.get_or_insert(at);
            }
            notes.push(format!(
                "handed {}'s vote on order {} to the service",
                &hex(&record.judge_key)[..12],
                &hex(&record.order_id)[..12]
            ));
        }
    }
    Ok(())
}

/// Check the judging log a block pins against the votes judges sent here.
/// `Ok(Some(reason))` when the block must be refused.
#[allow(clippy::too_many_arguments)]
pub(crate) fn check(
    service: &str,
    pool: &str,
    pool_id: [u8; 32],
    sequencer_key: [u8; 32],
    proposal: &Value,
    state: &Value,
    votes: &Votes,
    at: u64,
    new_draws: &mut Vec<JudgingEntryV1>,
) -> Result<Option<String>, String> {
    let held: Vec<HeldVote> = votes
        .lock()
        .map_err(|_| "the votes are unusable")?
        .values()
        .filter(|vote| vote.vote.record.pool_id == pool_id)
        .cloned()
        .collect();
    let log = fetch_log(service, pool)?;
    // The log the block pins must be the service's log.
    let count = proposal["judging_count"].as_u64().unwrap_or(0);
    let hash = proposal["judging_hash"].as_str().unwrap_or_default();
    let pinned_len = usize::try_from(count).map_err(|_| "judging count")?;
    let pinned_hash = match pinned_len {
        0 => [0; 32],
        count => {
            log.get(count - 1)
                .ok_or("the block pins more judging entries than the service lists")?
                .1
        }
    };
    let sequence = proposal["block_sequence"].as_u64().unwrap_or(0);
    if hex(&pinned_hash) != hash {
        return Ok(Some(format!(
            "REFUSED block {sequence}: the judging log it pins is not the service's log"
        )));
    }
    let pinned = &log[..pinned_len];
    let first_new = state["judging"][pool]["count"]
        .as_u64()
        .and_then(|count| usize::try_from(count).ok())
        .unwrap_or(0)
        .min(pinned_len);
    new_draws.extend(
        pinned[first_new..]
            .iter()
            .filter(|(entry, _)| matches!(entry, JudgingEntryV1::Draw { .. }))
            .map(|(entry, _)| entry.clone()),
    );
    // What this key holder pinned before may not have changed.
    if let (Some(before), Some(before_hash)) = (
        state["judging"][pool]["count"].as_u64(),
        state["judging"][pool]["hash"].as_str(),
    ) {
        let before = usize::try_from(before).map_err(|_| "judging count")?;
        let then = match before {
            0 => [0; 32],
            before => match pinned.get(before - 1) {
                Some((_, hash)) => *hash,
                None => {
                    return Ok(Some(format!(
                        "REFUSED block {sequence}: it pins fewer judging entries than this key holder pinned before"
                    )));
                }
            },
        };
        if hex(&then) != before_hash {
            return Ok(Some(format!(
                "REFUSED block {sequence}: the judging log was rewritten after this key holder pinned it"
            )));
        }
        // Each new entry: of this pool, dated no earlier than it could be,
        // and a decision only of the votes logged for its round.
        for (entry, _) in &pinned[before..] {
            if entry_pool(entry).is_some_and(|of| of != pool_id) {
                return Ok(Some(format!(
                    "REFUSED block {sequence}: its judging log holds a record of another pool"
                )));
            }
            let dated = entry.dated();
            if dated.saturating_add(MAX_EVENT_AGE_SECONDS) < at || dated > at + 5 {
                return Ok(Some(format!(
                    "REFUSED block {sequence}: a judging entry is dated {} s from now, outside what this key holder saw",
                    i128::from(dated) - i128::from(at)
                )));
            }
            if let JudgingEntryV1::Decision { decision } = entry {
                let round_votes: Vec<SignedJudgeVoteV1> = pinned
                    .iter()
                    .filter_map(|(entry, _)| match entry {
                        JudgingEntryV1::Vote { vote, .. }
                            if vote.record.order_id == decision.record.order_id
                                && vote.record.round == decision.record.round =>
                        {
                            Some(vote.clone())
                        }
                        _ => None,
                    })
                    .collect();
                let votes_for = round_votes
                    .iter()
                    .filter(|vote| vote.record.outcome == decision.record.outcome)
                    .count();
                if decision.record.sequencer_key != sequencer_key
                    || JudgeDecisionV1::votes_commitment_for(&round_votes)
                        .map_err(|error| error.to_string())?
                        != decision.record.votes_commitment
                    || votes_for != usize::from(decision.record.votes_for)
                {
                    return Ok(Some(format!(
                        "REFUSED block {sequence}: a decision in its judging log is not the votes logged for its round"
                    )));
                }
            }
            if let JudgingEntryV1::Vote { vote, .. } = entry {
                let drawn = pinned.iter().any(|(entry, _)| {
                    matches!(entry, JudgingEntryV1::Draw { order_id, round, judges, .. }
                        if *order_id == vote.record.order_id
                            && *round == vote.record.round
                            && judges.contains(&vote.record.judge_key))
                });
                if !drawn {
                    return Ok(Some(format!(
                        "REFUSED block {sequence}: its judging log counts a vote by a judge who was not drawn"
                    )));
                }
            }
        }
    }
    // No vote held here may be missing when it should have been counted.
    for vote in &held {
        let record = &vote.vote.record;
        let key = (
            record.pool_id,
            record.order_id,
            record.round,
            record.judge_key,
        );
        if pinned.iter().any(|(entry, _)| {
            matches!(entry, JudgingEntryV1::Vote { vote: logged, .. }
                if logged.record.order_id == record.order_id
                    && logged.record.round == record.round
                    && logged.record.judge_key == record.judge_key)
        }) {
            votes
                .lock()
                .map_err(|_| "the votes are unusable")?
                .remove(&key);
            continue;
        }
        if let Some(missing) = missing_vote(pinned, vote, at) {
            match missing {
                Missing::Counts => {
                    return Ok(Some(format!(
                        "REFUSED block {sequence}: the vote judge {} sent in time on order {} is not in the judging log",
                        &hex(&record.judge_key)[..12],
                        &hex(&record.order_id)[..12]
                    )));
                }
                Missing::Drop => {
                    votes
                        .lock()
                        .map_err(|_| "the votes are unusable")?
                        .remove(&key);
                }
            }
        }
    }
    Ok(None)
}

enum Missing {
    /// The vote should be in the log.
    Counts,
    /// The vote does not count: forget it.
    Drop,
}

/// Whether a held vote missing from `pinned` should be there. `None` while
/// it may still come.
fn missing_vote(
    pinned: &[(JudgingEntryV1, [u8; 32])],
    held: &HeldVote,
    at: u64,
) -> Option<Missing> {
    let record = &held.vote.record;
    let draw = pinned.iter().find_map(|(entry, _)| match entry {
        JudgingEntryV1::Draw {
            order_id,
            round,
            judges,
            deadline,
            ..
        } if *order_id == record.order_id && *round == record.round => {
            Some((judges.clone(), *deadline))
        }
        _ => None,
    });
    let Some((judges, first_deadline)) = draw else {
        // No such round in the log yet; forget it after a day.
        return (at > held.received_at + 24 * 60 * 60).then_some(Missing::Drop);
    };
    if !judges.contains(&record.judge_key) {
        return Some(Missing::Drop);
    }
    // When the round ended: a later draw for the order, or its decision.
    let ended = pinned.iter().find_map(|(entry, _)| match entry {
        JudgingEntryV1::Draw {
            order_id,
            round,
            opened_at,
            ..
        } if *order_id == record.order_id && *round > record.round => Some(*opened_at),
        JudgingEntryV1::Decision { decision } if decision.record.order_id == record.order_id => {
            Some(decision.record.decided_at)
        }
        _ => None,
    });
    // The round's deadline as it stood when it ended (or now).
    let until = ended.unwrap_or(at);
    let deadline = pinned
        .iter()
        .filter_map(|(entry, _)| match entry {
            JudgingEntryV1::Deadline {
                order_id,
                round,
                deadline,
                changed_at,
            } if *order_id == record.order_id && *round == record.round && *changed_at <= until => {
                Some(*deadline)
            }
            _ => None,
        })
        .last()
        .unwrap_or(first_deadline);
    let votes_open = deadline.saturating_sub(JUDGE_ANSWER_WINDOW_SECONDS);
    // A vote for a side that filed nothing while the other side filed does
    // not count.
    let filed = |party: EvidenceParty| {
        pinned.iter().any(|(entry, _)| {
            matches!(entry, JudgingEntryV1::Filing { filing, .. }
                if filing.record.order_id == record.order_id
                    && filing.record.round == 1
                    && filing.record.party == party)
        })
    };
    let (provider, payer) = (filed(EvidenceParty::Provider), filed(EvidenceParty::Payer));
    let for_silent = matches!(
        (provider, payer, record.outcome),
        (true, false, JudgeOutcome::Refund) | (false, true, JudgeOutcome::NoRefund)
    );
    // Came after the deadline: it does not count.
    if held.received_at > deadline || for_silent {
        return Some(Missing::Drop);
    }
    // The service had two minutes from when the vote could be counted.
    let countable_from = held.received_at.max(votes_open);
    match ended {
        Some(end) if countable_from.saturating_add(MAX_ORDER_WAIT_SECONDS) <= end => {
            Some(Missing::Counts)
        }
        Some(_) => Some(Missing::Drop),
        None if held
            .accepted_at
            .is_some_and(|accepted| accepted.saturating_add(MAX_ORDER_WAIT_SECONDS) < at) =>
        {
            Some(Missing::Counts)
        }
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use absl_protocol::{
        judge_vote::{JudgeVoteV1, SignedJudgeVoteV1},
        judging_log::DrawStep,
    };
    use secp256k1::{Keypair, Secp256k1, SecretKey};

    fn judge(seed: u8) -> (SecretKey, [u8; 32]) {
        let secret = SecretKey::from_slice(&[seed; 32]).unwrap();
        let key = Keypair::from_secret_key(&Secp256k1::new(), &secret)
            .x_only_public_key()
            .0
            .serialize();
        (secret, key)
    }

    fn held(seed: u8, received_at: u64) -> HeldVote {
        let (secret, key) = judge(seed);
        let vote = SignedJudgeVoteV1::sign(
            JudgeVoteV1 {
                chain_genesis_hash: [1; 32],
                pool_id: [2; 32],
                order_id: [3; 32],
                round: 1,
                judge_key: key,
                outcome: JudgeOutcome::Refund,
                reasons_commitment: [4; 32],
                issued_at: received_at,
            },
            &secret,
        )
        .unwrap();
        HeldVote {
            hex: String::new(),
            vote,
            received_at,
            accepted_at: None,
        }
    }

    fn draw(round: u8, opened_at: u64, deadline: u64, seeds: &[u8]) -> (JudgingEntryV1, [u8; 32]) {
        let mut judges: Vec<[u8; 32]> = seeds.iter().map(|seed| judge(*seed).1).collect();
        judges.sort_unstable();
        (
            JudgingEntryV1::Draw {
                order_id: [3; 32],
                round,
                step: DrawStep::OutsideJudges,
                entropy: [5; 32],
                opened_at,
                deadline,
                judges,
            },
            [0; 32],
        )
    }

    const DAY: u64 = 2 * JUDGE_ANSWER_WINDOW_SECONDS;

    #[test]
    fn a_vote_sent_in_time_and_left_out_when_the_round_ended_counts_against_the_block() {
        // Votes open 12 hours before the deadline.
        let log = vec![
            draw(1, 1_000, 1_000 + DAY, &[7, 8, 9]),
            draw(2, 1_000 + DAY + 1, 1_000 + 2 * DAY, &[10, 11, 12]),
        ];
        let open = 1_000 + DAY - JUDGE_ANSWER_WINDOW_SECONDS;
        assert!(matches!(
            missing_vote(&log, &held(7, open + 10), open + DAY),
            Some(Missing::Counts)
        ));
        // Too late, or from a judge not drawn: it does not count.
        assert!(matches!(
            missing_vote(&log, &held(7, 1_000 + DAY + 5), open + DAY),
            Some(Missing::Drop)
        ));
        assert!(matches!(
            missing_vote(&log, &held(10, open + 10), open + DAY),
            Some(Missing::Drop)
        ));
        // Sent early, before the votes opened: it counts from their opening.
        assert!(matches!(
            missing_vote(&log, &held(8, 1_010), open + DAY),
            Some(Missing::Counts)
        ));
    }

    #[test]
    fn while_the_round_is_open_a_missing_vote_counts_only_two_minutes_after_the_service_took_it() {
        let log = vec![draw(1, 1_000, 1_000 + DAY, &[7, 8, 9])];
        let mut vote = held(7, 2_000);
        assert!(missing_vote(&log, &vote, 2_100).is_none());
        vote.accepted_at = Some(2_000);
        assert!(missing_vote(&log, &vote, 2_100).is_none());
        assert!(matches!(
            missing_vote(&log, &vote, 2_000 + MAX_ORDER_WAIT_SECONDS + 1),
            Some(Missing::Counts)
        ));
    }
}
