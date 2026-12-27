// The Rust code's checked-in vectors, read by this second implementation.
// Every record must decode, verify and link exactly as the Rust test says.

import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { equal, unhex } from "../src/bytes.ts";
import { checkLog, decodeBlockSignature } from "../src/judging.ts";
import {
  ActionKind,
  BlockDecision,
  decodeFault,
  decodeHandover,
  decodeLedgerHead,
  decodeOrderEvent,
  decodeOrderIntent,
  decodePoolBlock,
  decodePoolRegistration,
  decodeProviderRails,
  decodeStatementDelay,
  decodeTakeover,
} from "../src/records.ts";

const vectors = new URL("../../../spec/vectors/", import.meta.url);
const read = (path: string) => JSON.parse(readFileSync(new URL(path, vectors), "utf8"));

test("the core records vector decodes, verifies and links", () => {
  const v = read("core-records-v1/one-order-one-pool.json");
  const registration = decodePoolRegistration(unhex(v.pool_registration_hex));
  const sequencer = registration.sequencerKey;
  const intent = decodeOrderIntent(unhex(v.order_intent_hex));
  assert.ok(equal(intent.poolId, registration.poolId));
  const block = decodePoolBlock(unhex(v.pool_block_hex));
  assert.ok(equal(block.sequencerKey, sequencer));
  assert.equal(block.entries[0]!.decision, BlockDecision.Accepted);
  assert.ok(equal(block.entries[0]!.requestCommitment, intent.requestCommitment));
  const paid = decodeOrderEvent(unhex(v.fiat_paid_event_hex), sequencer);
  const appeal = decodeOrderEvent(unhex(v.appeal_event_hex), sequencer);
  assert.equal(paid.kind, ActionKind.FiatPaid);
  assert.equal(appeal.kind, ActionKind.Appeal);
  assert.ok(equal(appeal.previousEventHash, paid.eventHash));
  const head = decodeLedgerHead(unhex(v.ledger_head_hex));
  assert.ok(equal(head.eventHash, appeal.eventHash));
  assert.ok(equal(head.blockHash, block.blockHash));
  const fault = decodeFault(unhex(v.fault_hex));
  assert.equal(fault.conflict, "TwoEventsAtOnePosition");
  const handover = decodeHandover(unhex(v.handover_hex));
  assert.ok(equal(handover.faultHash, fault.faultHash));
  assert.ok(equal(handover.lastHeadHash, head.headHash));
  const takeover = decodeTakeover(unhex(v.takeover_hex));
  assert.ok(equal(takeover.lastHeadHash, head.headHash));
  decodeStatementDelay(unhex(v.statement_delay_hex));
  const rails = decodeProviderRails(unhex(v.provider_rails_hex));
  assert.deepEqual(rails.rails.map((rail) => rail.name), ["mobile-money", "bank-transfer"]);
});

test("a changed byte anywhere in a signed record is refused", () => {
  const v = read("core-records-v1/one-order-one-pool.json");
  for (const name of ["pool_registration_hex", "order_intent_hex", "pool_block_hex", "ledger_head_hex", "handover_hex", "takeover_hex"]) {
    const bytes = unhex(v[name]);
    for (const at of [20, Math.floor(bytes.length / 2), bytes.length - 1]) {
      const changed = bytes.slice();
      changed[at]! ^= 1;
      assert.throws(() => {
        if (name === "pool_registration_hex") decodePoolRegistration(changed);
        if (name === "order_intent_hex") decodeOrderIntent(changed);
        if (name === "pool_block_hex") decodePoolBlock(changed);
        if (name === "ledger_head_hex") decodeLedgerHead(changed);
        if (name === "handover_hex") decodeHandover(changed);
        if (name === "takeover_hex") decodeTakeover(changed);
      }, `${name} with byte ${at} changed`);
    }
  }
});

test("the judging log vector chains, and the key holder's signature pins it", () => {
  const v = read("judging-log-v1/three-judges.json");
  const log = checkLog(
    v.entries.map((item: { entry_hex: string; log_hash: string }) => ({ entry: unhex(item.entry_hex), logHash: unhex(item.log_hash) })),
  );
  assert.deepEqual(
    log.entries.map((entry) => entry.kind),
    ["draw", "filing", "filing", "deadline", "vote", "vote", "vote", "decision"],
  );
  const signature = decodeBlockSignature(unhex(v.block_signature_hex));
  assert.equal(signature.judgingCount, BigInt(log.entries.length));
  assert.ok(equal(signature.judgingHash, log.hashes.at(-1)!));
  assert.ok(equal(signature.judgingHash, unhex(v.log_hash)));
});

test("a judging log with an entry taken out no longer chains", () => {
  const v = read("judging-log-v1/three-judges.json");
  const items = v.entries.map((item: { entry_hex: string; log_hash: string }) => ({ entry: unhex(item.entry_hex), logHash: unhex(item.log_hash) }));
  items.splice(5, 1);
  assert.throws(() => checkLog(items));
});

test("the judge vote vector's decision commits to its votes", async () => {
  const { decodeVote, decodeDecision, votesCommitment } = await import("../src/judging.ts");
  const v = read("judge-vote-v1/two-of-three-decision.json");
  const votes = v.votes.map((vote: { signed_wire_hex: string }) => decodeVote(unhex(vote.signed_wire_hex)));
  const decision = decodeDecision(unhex(v.decision.signed_wire_hex));
  assert.ok(equal(decision.votesCommitment, votesCommitment(votes)));
});
