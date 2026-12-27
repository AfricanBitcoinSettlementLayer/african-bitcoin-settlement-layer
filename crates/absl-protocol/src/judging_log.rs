//! Draft ABSL-JLOG/1: a pool's judging log.
//!
//! Everything that happens while a case is judged is one entry in a log per
//! pool, in the order the service recorded it: each draw with the judges it
//! asked and their deadline, each change of that deadline, each side's filed
//! statement record, each vote with the time it came in, and each decision.
//! Entries are chained by hash, like the order events, and the pool's key
//! holders pin the log's length and last hash in every block they sign
//! (`ABSL-BLOCKSIGN/1`). So once a block is signed, the service cannot
//! quietly drop a vote, move a deadline or replace a draw: the log the key
//! holders pinned would no longer match.
//!
//! The log holds no statement: a filing entry carries only the signed
//! record, which commits to the sealed statement by its hash.

use sha2::{Digest, Sha256};

use crate::{
    errors::ProtocolError,
    evidence::{SIGNED_EVIDENCE_V1_LEN, SignedEvidenceV1},
    judge_vote::{
        SIGNED_JUDGE_DECISION_V1_LEN, SIGNED_JUDGE_VOTE_V1_LEN, SignedJudgeDecisionV1,
        SignedJudgeVoteV1,
    },
};

pub const JUDGING_ENTRY_V1_TAG: &[u8; 16] = b"ABSL-JLOG/1\0\0\0\0\0";
const LINK_DOMAIN: &[u8] = b"ABSL/JLOG/1/link\0";
/// How long judges have to vote once the statements are in (or the
/// statement window has closed). A round's votes open this long before its
/// deadline.
pub const JUDGE_ANSWER_WINDOW_SECONDS: u64 = 12 * 60 * 60;
/// Most judges one draw can ask: the key holders at stage three.
pub const MAX_DRAW_JUDGES: usize = 9;

/// Who a draw asked, by the same numbers the service stores.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DrawStep {
    OutsideJudges = 1,
    OutsideJudgesAgain = 2,
    KeyHolders = 3,
    KeyHoldersSecondVote = 4,
}

impl DrawStep {
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            1 => Some(Self::OutsideJudges),
            2 => Some(Self::OutsideJudgesAgain),
            3 => Some(Self::KeyHolders),
            4 => Some(Self::KeyHoldersSecondVote),
            _ => None,
        }
    }

    pub const fn outside(self) -> bool {
        matches!(self, Self::OutsideJudges | Self::OutsideJudgesAgain)
    }
}

/// One entry of a pool's judging log.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JudgingEntryV1 {
    /// A draw was opened: the judges asked, in key order.
    Draw {
        order_id: [u8; 32],
        round: u8,
        step: DrawStep,
        /// The Bitcoin block hash the draw was made from.
        entropy: [u8; 32],
        opened_at: u64,
        deadline: u64,
        judges: Vec<[u8; 32]>,
    },
    /// The round's deadline moved: the statements are all in, or a side's
    /// statement is late and the window was extended once.
    Deadline {
        order_id: [u8; 32],
        round: u8,
        deadline: u64,
        changed_at: u64,
    },
    /// A side filed its statement (the signed record only).
    Filing {
        filing: SignedEvidenceV1,
        filed_at: u64,
    },
    /// A judge's vote came in and was counted.
    Vote {
        vote: SignedJudgeVoteV1,
        received_at: u64,
    },
    /// The case was decided.
    Decision { decision: SignedJudgeDecisionV1 },
}

impl JudgingEntryV1 {
    pub fn order_id(&self) -> [u8; 32] {
        match self {
            Self::Draw { order_id, .. } | Self::Deadline { order_id, .. } => *order_id,
            Self::Filing { filing, .. } => filing.record.order_id,
            Self::Vote { vote, .. } => vote.record.order_id,
            Self::Decision { decision } => decision.record.order_id,
        }
    }

    /// When the service says the entry happened.
    pub fn dated(&self) -> u64 {
        match self {
            Self::Draw { opened_at, .. } => *opened_at,
            Self::Deadline { changed_at, .. } => *changed_at,
            Self::Filing { filed_at, .. } => *filed_at,
            Self::Vote { received_at, .. } => *received_at,
            Self::Decision { decision } => decision.record.decided_at,
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        let mut out = Vec::with_capacity(16 + 1 + 400);
        out.extend_from_slice(JUDGING_ENTRY_V1_TAG);
        match self {
            Self::Draw {
                order_id,
                round,
                step,
                entropy,
                opened_at,
                deadline,
                judges,
            } => {
                let mut sorted = judges.clone();
                sorted.sort_unstable();
                sorted.dedup();
                if sorted != *judges
                    || judges.is_empty()
                    || judges.len() > MAX_DRAW_JUDGES
                    || !(1..=4).contains(round)
                    || *entropy == [0; 32]
                    || *opened_at == 0
                    || deadline <= opened_at
                {
                    return Err(ProtocolError::InvalidJudgingEntry);
                }
                out.push(1);
                out.extend_from_slice(order_id);
                out.push(*round);
                out.push(*step as u8);
                out.extend_from_slice(entropy);
                out.extend_from_slice(&opened_at.to_be_bytes());
                out.extend_from_slice(&deadline.to_be_bytes());
                out.push(judges.len() as u8);
                for judge in judges {
                    out.extend_from_slice(judge);
                }
            }
            Self::Deadline {
                order_id,
                round,
                deadline,
                changed_at,
            } => {
                if !(1..=4).contains(round) || *changed_at == 0 || *deadline == 0 {
                    return Err(ProtocolError::InvalidJudgingEntry);
                }
                out.push(2);
                out.extend_from_slice(order_id);
                out.push(*round);
                out.extend_from_slice(&deadline.to_be_bytes());
                out.extend_from_slice(&changed_at.to_be_bytes());
            }
            Self::Filing { filing, filed_at } => {
                if *filed_at == 0 {
                    return Err(ProtocolError::InvalidJudgingEntry);
                }
                out.push(3);
                out.extend_from_slice(&filing.encode()?);
                out.extend_from_slice(&filed_at.to_be_bytes());
            }
            Self::Vote { vote, received_at } => {
                if *received_at == 0 {
                    return Err(ProtocolError::InvalidJudgingEntry);
                }
                out.push(4);
                out.extend_from_slice(&vote.encode()?);
                out.extend_from_slice(&received_at.to_be_bytes());
            }
            Self::Decision { decision } => {
                out.push(5);
                out.extend_from_slice(&decision.encode()?);
            }
        }
        Ok(out)
    }

    /// Decode and verify an entry: every signed record inside must verify.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() < 17 || &bytes[..16] != JUDGING_ENTRY_V1_TAG {
            return Err(ProtocolError::InvalidJudgingEntry);
        }
        let body = &bytes[17..];
        let field = |at: usize| -> Result<[u8; 32], ProtocolError> {
            body.get(at..at + 32)
                .and_then(|slice| slice.try_into().ok())
                .ok_or(ProtocolError::WrongLength)
        };
        let number = |at: usize| -> Result<u64, ProtocolError> {
            body.get(at..at + 8)
                .and_then(|slice| slice.try_into().ok())
                .map(u64::from_be_bytes)
                .ok_or(ProtocolError::WrongLength)
        };
        let entry = match bytes[16] {
            1 => {
                let count = usize::from(*body.get(82).ok_or(ProtocolError::WrongLength)?);
                if body.len() != 83 + 32 * count {
                    return Err(ProtocolError::WrongLength);
                }
                Self::Draw {
                    order_id: field(0)?,
                    round: body[32],
                    step: DrawStep::from_byte(body[33])
                        .ok_or(ProtocolError::InvalidJudgingEntry)?,
                    entropy: field(34)?,
                    opened_at: number(66)?,
                    deadline: number(74)?,
                    judges: (0..count)
                        .map(|index| field(83 + 32 * index))
                        .collect::<Result<_, _>>()?,
                }
            }
            2 => {
                if body.len() != 32 + 1 + 16 {
                    return Err(ProtocolError::WrongLength);
                }
                Self::Deadline {
                    order_id: field(0)?,
                    round: body[32],
                    deadline: number(33)?,
                    changed_at: number(41)?,
                }
            }
            3 => {
                if body.len() != SIGNED_EVIDENCE_V1_LEN + 8 {
                    return Err(ProtocolError::WrongLength);
                }
                let filing = SignedEvidenceV1::decode(&body[..SIGNED_EVIDENCE_V1_LEN])?;
                filing.verify()?;
                Self::Filing {
                    filing,
                    filed_at: number(SIGNED_EVIDENCE_V1_LEN)?,
                }
            }
            4 => {
                if body.len() != SIGNED_JUDGE_VOTE_V1_LEN + 8 {
                    return Err(ProtocolError::WrongLength);
                }
                let vote = SignedJudgeVoteV1::decode(&body[..SIGNED_JUDGE_VOTE_V1_LEN])?;
                vote.verify()?;
                Self::Vote {
                    vote,
                    received_at: number(SIGNED_JUDGE_VOTE_V1_LEN)?,
                }
            }
            5 => {
                if body.len() != SIGNED_JUDGE_DECISION_V1_LEN {
                    return Err(ProtocolError::WrongLength);
                }
                Self::Decision {
                    decision: SignedJudgeDecisionV1::decode(body)?,
                }
            }
            _ => return Err(ProtocolError::InvalidJudgingEntry),
        };
        // Re-encoding must give the same bytes: one encoding per entry.
        if entry.encode()? != bytes {
            return Err(ProtocolError::InvalidJudgingEntry);
        }
        Ok(entry)
    }
}

/// The hash of the log after `entry`, given the hash before it (all zero
/// before the first entry).
pub fn next_log_hash(previous: &[u8; 32], entry: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(LINK_DOMAIN);
    hash.update(previous);
    hash.update(entry);
    hash.finalize().into()
}

/// The hash of a whole log, from its first entry.
pub fn log_hash<'a>(entries: impl IntoIterator<Item = &'a [u8]>) -> [u8; 32] {
    entries
        .into_iter()
        .fold([0; 32], |hash, entry| next_log_hash(&hash, entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draw_round_trips_and_its_judges_must_be_in_key_order() {
        let draw = JudgingEntryV1::Draw {
            order_id: [7; 32],
            round: 1,
            step: DrawStep::OutsideJudges,
            entropy: [9; 32],
            opened_at: 100,
            deadline: 200,
            judges: vec![[1; 32], [2; 32], [3; 32]],
        };
        let bytes = draw.encode().unwrap();
        assert_eq!(JudgingEntryV1::decode(&bytes).unwrap(), draw);
        let unsorted = JudgingEntryV1::Draw {
            order_id: [7; 32],
            round: 1,
            step: DrawStep::OutsideJudges,
            entropy: [9; 32],
            opened_at: 100,
            deadline: 200,
            judges: vec![[2; 32], [1; 32]],
        };
        assert!(unsorted.encode().is_err());
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(JudgingEntryV1::decode(&longer).is_err());
    }

    #[test]
    fn the_log_hash_changes_when_any_entry_changes() {
        let first = JudgingEntryV1::Deadline {
            order_id: [7; 32],
            round: 1,
            deadline: 500,
            changed_at: 300,
        }
        .encode()
        .unwrap();
        let mut second = first.clone();
        *second.last_mut().unwrap() ^= 1;
        assert_ne!(log_hash([first.as_slice()]), log_hash([second.as_slice()]));
        assert_eq!(log_hash(std::iter::empty::<&[u8]>()), [0; 32]);
    }
}
