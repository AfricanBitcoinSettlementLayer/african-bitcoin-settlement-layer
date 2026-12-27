// Judging: votes, decisions, the judging log, the key holders' block
// signatures that pin it, and the draw of outside judges.

import {
  type Bytes,
  Reader,
  compare,
  domain,
  equal,
  fail,
  isXOnlyKey,
  isZero,
  requireSignature,
  sha256,
  tag,
  u8,
} from "./bytes.ts";
import { type Evidence, decodeEvidence } from "./records.ts";

export const Outcome = { Refund: 1, NoRefund: 2 } as const;
export const Body = { OutsideJudges: 1, KeyHolders: 2, KeyHoldersSecondVote: 3 } as const;

// ---- ABSL-JVOTE/1 ---------------------------------------------------------

export interface JudgeVote {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  orderId: Bytes;
  round: number;
  judgeKey: Bytes;
  outcome: number;
  reasonsCommitment: Bytes;
  issuedAt: bigint;
}

export const SIGNED_VOTE_LENGTH = 186 + 64;

export function decodeVote(bytes: Bytes): JudgeVote {
  if (bytes.length !== SIGNED_VOTE_LENGTH) fail("a signed vote is 250 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-JVOTE/1");
  const vote: JudgeVote = {
    bytes,
    chain: r.key(),
    poolId: r.key(),
    orderId: r.key(),
    round: r.byte(),
    judgeKey: r.key(),
    outcome: r.byte(),
    reasonsCommitment: r.key(),
    issuedAt: r.u64(),
  };
  const signature = r.take(64);
  r.end();
  if (
    [vote.chain, vote.poolId, vote.orderId, vote.reasonsCommitment].some(isZero) ||
    vote.issuedAt === 0n ||
    vote.round < 1 ||
    vote.round > 4 ||
    ![1, 2].includes(vote.outcome) ||
    !isXOnlyKey(vote.judgeKey)
  ) {
    fail("a vote breaks the format rules");
  }
  requireSignature(vote.judgeKey, sha256(domain("ABSL/JVOTE/1/sign"), bytes.slice(0, 186)), signature, "vote");
  return vote;
}

/** Commitment to every vote of a round: the signed votes in judge-key
 * order, hashed together. */
export function votesCommitment(votes: JudgeVote[]): Bytes {
  const sorted = [...votes].sort((a, b) => compare(a.judgeKey, b.judgeKey));
  return sha256(domain("ABSL/JDECISION/1/votes"), ...sorted.map((vote) => vote.bytes));
}

// ---- ABSL-JDECISION/1 -----------------------------------------------------

export interface JudgeDecision {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  orderId: Bytes;
  round: number;
  body: number;
  outcome: number;
  votesFor: number;
  panelSize: number;
  votesCommitment: Bytes;
  decidedAt: bigint;
  sequencerKey: Bytes;
}

export const SIGNED_DECISION_LENGTH = 189 + 64;

export function decodeDecision(bytes: Bytes): JudgeDecision {
  if (bytes.length !== SIGNED_DECISION_LENGTH) fail("a signed decision is 253 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-JDECISION/1");
  const decision: JudgeDecision = {
    bytes,
    chain: r.key(),
    poolId: r.key(),
    orderId: r.key(),
    round: r.byte(),
    body: r.byte(),
    outcome: r.byte(),
    votesFor: r.byte(),
    panelSize: r.byte(),
    votesCommitment: r.key(),
    decidedAt: r.u64(),
    sequencerKey: r.key(),
  };
  const signature = r.take(64);
  r.end();
  if (
    [decision.chain, decision.poolId, decision.orderId, decision.votesCommitment].some(isZero) ||
    decision.decidedAt === 0n ||
    decision.round < 1 ||
    decision.round > 4 ||
    ![1, 2, 3].includes(decision.body) ||
    ![1, 2].includes(decision.outcome) ||
    decision.panelSize === 0 ||
    decision.votesFor > decision.panelSize ||
    decision.votesFor * 2 <= decision.panelSize ||
    !isXOnlyKey(decision.sequencerKey)
  ) {
    fail("a decision breaks the format rules");
  }
  requireSignature(decision.sequencerKey, sha256(domain("ABSL/JDECISION/1/sign"), bytes.slice(0, 189)), signature, "decision");
  return decision;
}

// ---- ABSL-BLOCKSIGN/1 -----------------------------------------------------

export interface BlockSignature {
  chain: Bytes;
  poolId: Bytes;
  blockSequence: bigint;
  blockHash: Bytes;
  committeeKey: Bytes;
  signedAt: bigint;
  eventCount: bigint;
  eventHash: Bytes;
  judgingCount: bigint;
  judgingHash: Bytes;
}

export function decodeBlockSignature(bytes: Bytes): BlockSignature {
  if (bytes.length !== 240 + 64) fail("a key holder's block signature is 304 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-BLOCKSIGN/1");
  const record: BlockSignature = {
    chain: r.key(),
    poolId: r.key(),
    blockSequence: r.u64(),
    blockHash: r.key(),
    committeeKey: r.key(),
    signedAt: r.u64(),
    eventCount: r.u64(),
    eventHash: r.key(),
    judgingCount: r.u64(),
    judgingHash: r.key(),
  };
  const signature = r.take(64);
  r.end();
  if (
    isZero(record.chain) ||
    isZero(record.poolId) ||
    record.blockSequence === 0n ||
    isZero(record.blockHash) ||
    record.signedAt === 0n ||
    (record.eventCount === 0n) !== isZero(record.eventHash) ||
    (record.judgingCount === 0n) !== isZero(record.judgingHash) ||
    !isXOnlyKey(record.committeeKey)
  ) {
    fail("a block signature breaks the format rules");
  }
  requireSignature(record.committeeKey, sha256(domain("ABSL/BLOCKSIGN/1/sign"), bytes.slice(0, 240)), signature, "block signature");
  return record;
}

// ---- ABSL-JLOG/1 ----------------------------------------------------------

export const DrawStep = { OutsideJudges: 1, OutsideJudgesAgain: 2, KeyHolders: 3, KeyHoldersSecondVote: 4 } as const;
export const JUDGE_ANSWER_WINDOW_SECONDS = 12n * 60n * 60n;

export type JudgingEntry =
  | {
      kind: "draw";
      orderId: Bytes;
      round: number;
      step: number;
      entropy: Bytes;
      openedAt: bigint;
      deadline: bigint;
      judges: Bytes[];
    }
  | { kind: "deadline"; orderId: Bytes; round: number; deadline: bigint; changedAt: bigint }
  | { kind: "filing"; filing: Evidence; filedAt: bigint }
  | { kind: "vote"; vote: JudgeVote; receivedAt: bigint }
  | { kind: "decision"; decision: JudgeDecision };

export function entryOrder(entry: JudgingEntry): Bytes {
  switch (entry.kind) {
    case "draw":
    case "deadline":
      return entry.orderId;
    case "filing":
      return entry.filing.orderId;
    case "vote":
      return entry.vote.orderId;
    case "decision":
      return entry.decision.orderId;
  }
}

export function entryDated(entry: JudgingEntry): bigint {
  switch (entry.kind) {
    case "draw":
      return entry.openedAt;
    case "deadline":
      return entry.changedAt;
    case "filing":
      return entry.filedAt;
    case "vote":
      return entry.receivedAt;
    case "decision":
      return entry.decision.decidedAt;
  }
}

export function decodeJudgingEntry(bytes: Bytes): JudgingEntry {
  const r = new Reader(bytes);
  r.expectTag("ABSL-JLOG/1");
  const kind = r.byte();
  let entry: JudgingEntry;
  switch (kind) {
    case 1: {
      const orderId = r.key();
      const round = r.byte();
      const step = r.byte();
      const entropy = r.key();
      const openedAt = r.u64();
      const deadline = r.u64();
      const count = r.byte();
      const judges = Array.from({ length: count }, () => r.key());
      for (let i = 1; i < judges.length; i++) {
        if (compare(judges[i - 1]!, judges[i]!) >= 0) fail("a draw's judges are not in key order");
      }
      if (count === 0 || count > 9 || round < 1 || round > 4 || step < 1 || step > 4 || isZero(entropy) || openedAt === 0n || deadline <= openedAt) {
        fail("a draw entry breaks the format rules");
      }
      entry = { kind: "draw", orderId, round, step, entropy, openedAt, deadline, judges };
      break;
    }
    case 2: {
      entry = { kind: "deadline", orderId: r.key(), round: r.byte(), deadline: r.u64(), changedAt: r.u64() };
      if (entry.round < 1 || entry.round > 4 || entry.deadline === 0n || entry.changedAt === 0n) fail("a deadline entry breaks the format rules");
      break;
    }
    case 3: {
      entry = { kind: "filing", filing: decodeEvidence(r.take(282)), filedAt: r.u64() };
      if (entry.filedAt === 0n) fail("a filing entry has no time");
      break;
    }
    case 4: {
      entry = { kind: "vote", vote: decodeVote(r.take(SIGNED_VOTE_LENGTH)), receivedAt: r.u64() };
      if (entry.receivedAt === 0n) fail("a vote entry has no time");
      break;
    }
    case 5: {
      entry = { kind: "decision", decision: decodeDecision(r.take(SIGNED_DECISION_LENGTH)) };
      break;
    }
    default:
      fail("unknown judging log entry");
  }
  r.end();
  return entry;
}

/** The log's hash after `entry`, from the hash before it. */
export function nextLogHash(previous: Bytes, entry: Bytes): Bytes {
  return sha256(domain("ABSL/JLOG/1/link"), previous, entry);
}

export interface CheckedLog {
  entries: JudgingEntry[];
  /** The log's hash after each entry. */
  hashes: Bytes[];
}

/** Decode a whole log and check it chains to the hashes given with it. */
export function checkLog(items: { entry: Bytes; logHash?: Bytes }[]): CheckedLog {
  const entries: JudgingEntry[] = [];
  const hashes: Bytes[] = [];
  let hash: Bytes = new Uint8Array(32);
  items.forEach((item, index) => {
    entries.push(decodeJudgingEntry(item.entry));
    hash = nextLogHash(hash, item.entry);
    if (item.logHash && !equal(item.logHash, hash)) fail(`judging log entry ${index + 1}: the hashes do not chain`);
    hashes.push(hash);
  });
  // Every vote is by a judge its round drew; every decision is its round's votes.
  for (const entry of entries) {
    if (entry.kind === "vote") {
      const drawn = entries.some(
        (other) =>
          other.kind === "draw" &&
          equal(other.orderId, entry.vote.orderId) &&
          other.round === entry.vote.round &&
          other.judges.some((judge) => equal(judge, entry.vote.judgeKey)),
      );
      if (!drawn) fail("the judging log counts a vote by a judge its round did not draw");
    }
    if (entry.kind === "decision") {
      const d = entry.decision;
      const votes = entries.flatMap((other) =>
        other.kind === "vote" && equal(other.vote.orderId, d.orderId) && other.vote.round === d.round ? [other.vote] : [],
      );
      if (!equal(votesCommitment(votes), d.votesCommitment)) fail("a logged decision is not the votes logged for its round");
      if (votes.filter((vote) => vote.outcome === d.outcome).length !== d.votesFor) fail("a logged decision miscounts its votes");
    }
  }
  return { entries, hashes };
}

// ---- The draw -------------------------------------------------------------

/** The outside judges a draw picks: each candidate ranked by
 * SHA-256(domain || entropy || pool || order || round || key), the lowest
 * `count` taken, returned in key order. */
export function drawOutsideJudges(entropy: Bytes, poolId: Bytes, orderId: Bytes, round: number, candidates: Bytes[], count: number): Bytes[] {
  const ranked = candidates.map((key) => ({
    rank: sha256(domain("ABSL/JUDGE-DRAW/1"), entropy, poolId, orderId, u8(round), key),
    key,
  }));
  ranked.sort((a, b) => compare(a.rank, b.rank) || compare(a.key, b.key));
  const unique = ranked.filter((item, i) => i === 0 || !(equal(item.rank, ranked[i - 1]!.rank) && equal(item.key, ranked[i - 1]!.key)));
  return unique
    .slice(0, count)
    .map((item) => item.key)
    .sort(compare);
}

export { tag };
