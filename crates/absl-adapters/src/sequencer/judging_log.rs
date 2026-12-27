//! A pool's judging log (`ABSL-JLOG/1`): every draw, deadline change, filed
//! statement record, vote and decision, chained by hash. The key holders
//! pin its length and last hash in each block they sign.

use absl_protocol::judging_log::{DrawStep, JudgingEntryV1, next_log_hash};

use super::*;

/// How many entries the pool's judging log has and its hash after the last.
pub(super) fn judging_position(
    connection: &Connection,
    pool_id: PoolId,
) -> Result<(u64, [u8; 32]), SequencerStoreError> {
    let last: Option<(i64, Vec<u8>)> = connection
        .query_row(
            "SELECT sequence, log_hash FROM sequencer_judging_log WHERE pool_id=?1 ORDER BY sequence DESC LIMIT 1",
            params![pool_id.as_slice()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match last {
        Some((sequence, hash)) => Ok((positive(sequence)?, fixed::<32>(&hash, "log hash")?)),
        None => Ok((0, [0; 32])),
    }
}

/// Add an entry at the end of the pool's judging log.
pub(super) fn append_judging_entry(
    connection: &Connection,
    pool_id: PoolId,
    entry: &JudgingEntryV1,
) -> Result<(), SequencerStoreError> {
    let bytes = entry.encode()?;
    let (count, previous) = judging_position(connection, pool_id)?;
    let hash = next_log_hash(&previous, &bytes);
    connection.execute(
        "INSERT INTO sequencer_judging_log(pool_id, sequence, entry, log_hash) VALUES(?1, ?2, ?3, ?4)",
        params![
            pool_id.as_slice(),
            to_i64(count + 1)?,
            bytes.as_slice(),
            hash.as_slice()
        ],
    )?;
    Ok(())
}

/// The entry for a draw as the service stored it.
pub(super) fn draw_entry(
    order_id: [u8; 32],
    draw: &JudgeDraw,
    entropy: [u8; 32],
) -> JudgingEntryV1 {
    let mut judges: Vec<[u8; 32]> = draw.judges.iter().map(|(key, _)| *key).collect();
    judges.sort_unstable();
    JudgingEntryV1::Draw {
        order_id,
        round: draw.round,
        step: match draw.step {
            JudgeStep::OutsideJudges { attempt: 1 } => DrawStep::OutsideJudges,
            JudgeStep::OutsideJudges { .. } => DrawStep::OutsideJudgesAgain,
            JudgeStep::KeyHolders => DrawStep::KeyHolders,
            JudgeStep::KeyHoldersSecondVote => DrawStep::KeyHoldersSecondVote,
        },
        entropy,
        opened_at: draw.opened_at,
        deadline: draw.deadline,
        judges,
    }
}

/// Record the round's deadline in the log if it changed since `before`.
pub(super) fn note_deadline(
    connection: &Connection,
    pool_id: PoolId,
    order_id: [u8; 32],
    round: u8,
    before: u64,
    now: u64,
) -> Result<(), SequencerStoreError> {
    let deadline: i64 = connection.query_row(
        "SELECT deadline FROM sequencer_judge_draws WHERE pool_id=?1 AND order_id=?2 AND round=?3",
        params![pool_id.as_slice(), order_id.as_slice(), i64::from(round)],
        |row| row.get(0),
    )?;
    let deadline = positive(deadline)?;
    if deadline != before {
        append_judging_entry(
            connection,
            pool_id,
            &JudgingEntryV1::Deadline {
                order_id,
                round,
                deadline,
                changed_at: now,
            },
        )?;
    }
    Ok(())
}

/// One entry of the log as stored: its number, bytes and the log's hash
/// after it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JudgingLogEntry {
    pub sequence: u64,
    pub entry: Vec<u8>,
    pub log_hash: [u8; 32],
}

impl SqliteSequencerStore {
    /// The pool's judging log from entry `from` (counted from 1) on, at most
    /// 1,000 entries.
    pub fn judging_log(
        &self,
        pool_id: PoolId,
        from: u64,
    ) -> Result<Vec<JudgingLogEntry>, SequencerStoreError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| SequencerStoreError::LockPoisoned)?;
        let mut statement = connection.prepare(
            "SELECT sequence, entry, log_hash FROM sequencer_judging_log WHERE pool_id=?1 AND sequence>=?2 ORDER BY sequence LIMIT 1000",
        )?;
        let rows = statement
            .query_map(params![pool_id.as_slice(), to_i64(from.max(1))?], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(sequence, entry, hash)| {
                Ok(JudgingLogEntry {
                    sequence: positive(sequence)?,
                    entry,
                    log_hash: fixed::<32>(&hash, "log hash")?,
                })
            })
            .collect()
    }

    /// How many entries the pool's judging log has, its hash, and how many
    /// the key holders have pinned so far.
    pub fn judging_log_position(
        &self,
        pool_id: PoolId,
    ) -> Result<(u64, [u8; 32], u64), SequencerStoreError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| SequencerStoreError::LockPoisoned)?;
        let (count, hash) = judging_position(&connection, pool_id)?;
        Ok((count, hash, pinned_judging(&connection, pool_id)?))
    }
}

pub(super) fn pinned_judging(
    connection: &Connection,
    pool_id: PoolId,
) -> Result<u64, SequencerStoreError> {
    let pinned: Option<i64> = connection
        .query_row(
            "SELECT judging_count FROM sequencer_pinned_judging WHERE pool_id=?1",
            params![pool_id.as_slice()],
            |row| row.get(0),
        )
        .optional()?;
    pinned.map_or(Ok(0), |count| {
        u64::try_from(count).map_err(|_| SequencerStoreError::IntegerRange)
    })
}
