// Replay a pool's public record from the service and check it, trusting only
// the sequencer's public key: the second implementation of
// `abslctl check-pool`.

import { type Bytes, equal, fail, hex, unhex } from "./bytes.ts";
import {
  type JudgingEntry,
  Body,
  Outcome,
  checkLog,
  decodeBlockSignature,
  decodeDecision,
  decodeVote,
  drawOutsideJudges,
  votesCommitment,
} from "./judging.ts";
import {
  ActionKind,
  BlockDecision,
  type OrderEvent,
  type PoolBlock,
  decodeLedgerHead,
  decodeOrderEvent,
  decodePoolBlock,
  decodePoolRegistration,
  decodeSeat,
  decodeTakeover,
  netBase,
  outsideJudgesPerCase,
  threshold,
  verifyCountersignature,
} from "./records.ts";

/** Where the record is read from: a path such as `/v1/pools/<id>/blocks/1`. */
export interface Source {
  get(path: string): Promise<{ status: number; body: any }>;
}

export interface Report {
  checked: string[];
  notChecked: string[];
}

/** A service reached over HTTP or HTTPS. */
export function httpSource(base: string): Source {
  const root = base.startsWith("http") ? base.replace(/\/$/, "") : `http://${base}`;
  return {
    async get(path) {
      const answer = await fetch(root + path);
      const text = await answer.text();
      return { status: answer.status, body: text ? JSON.parse(text) : null };
    },
  };
}

async function fetchOk(source: Source, path: string): Promise<any> {
  const { status, body } = await source.get(path);
  if (status !== 200) fail(`GET ${path} answered HTTP ${status}`);
  return body;
}

const short = (bytes: Bytes) => hex(bytes).slice(0, 12);

export async function checkPool(source: Source, poolHex: string, sequencerHex: string): Promise<Report> {
  const report: Report = { checked: [], notChecked: [] };
  const pool = `/v1/pools/${poolHex}`;
  const sequencerKey = unhex(sequencerHex);

  // ---- Registration and seats -------------------------------------------
  const registration = decodePoolRegistration(unhex((await fetchOk(source, `${pool}/registration`)).signed_pool_registration_hex));
  if (!equal(registration.sequencerKey, sequencerKey)) fail("the registration is signed by a different sequencer key");
  if (hex(registration.poolId) !== poolHex) fail("the registration is for a different pool");
  report.checked.push(`registration: signed by the sequencer key; collateral ${registration.collateralSats} sats`);

  const seats = ((await fetchOk(source, `${pool}/committee`)).seats ?? []).map((seat: any) => decodeSeat(unhex(seat.record_hex)));
  const committeeKeys = new Set<string>();
  for (const seat of seats) {
    if (!equal(seat.chain, registration.chain) || !equal(seat.poolProviderKey, registration.providerKey)) {
      fail("a seat was issued for another pool or chain");
    }
    if (equal(seat.operatorKey, registration.providerKey)) fail("the provider holds a seat on its own pool");
    if (committeeKeys.has(hex(seat.committeeKey))) fail("two seats use the same committee key");
    committeeKeys.add(hex(seat.committeeKey));
  }
  const seatOperators = new Set(seats.map((seat: any) => hex(seat.operatorKey)));
  const needed = seats.length > 0 ? threshold(seats.length) : 0;
  if (seats.length > 0) report.checked.push(`committee: ${seats.length} seats, each signed by its operator and its committee key; ${needed} must sign`);

  // ---- A takeover switches the key that signs later events ----------------
  const takeoverAnswer = await source.get(`${pool}/takeover`);
  let carried: { key: Bytes; after: bigint } | null = null;
  if (takeoverAnswer.status === 200 && typeof takeoverAnswer.body?.carried_events === "number") {
    const confirmations = (takeoverAnswer.body.confirmations_hex ?? []).map((text: string) => decodeTakeover(unhex(text)));
    const newKey = confirmations[0]?.newSequencerKey ?? fail("a takeover with no confirmations");
    const by = new Set<string>();
    for (const confirmation of confirmations) {
      if (!equal(confirmation.poolId, registration.poolId) || !equal(confirmation.oldSequencerKey, sequencerKey) || !equal(confirmation.newSequencerKey, newKey) || !committeeKeys.has(hex(confirmation.committeeKey))) {
        fail("a takeover confirmation is not one of this pool's key holders' for this standby");
      }
      by.add(hex(confirmation.committeeKey));
    }
    if (by.size < needed) fail(`the takeover has ${by.size} confirmations; the pool needs ${needed}`);
    carried = { key: newKey, after: BigInt(takeoverAnswer.body.carried_events) };
    report.checked.push(`takeover: ${by.size} key holders confirmed standby ${short(newKey)}; its key signs after event ${carried.after}`);
  }
  const eventKey = (sequence: bigint) => (carried && sequence > carried.after ? carried.key : sequencerKey);

  // ---- Blocks and the key holders' signatures -----------------------------
  const headAnswer = await fetchOk(source, `${pool}/head`);
  const headSequence = BigInt(headAnswer?.sequence ?? 0);
  const blocks: PoolBlock[] = [];
  const eventPins: { block: bigint; count: bigint; hash: Bytes }[] = [];
  const judgingPins: { block: bigint; count: bigint; hash: Bytes }[] = [];
  const accepted = new Map<string, { sats: bigint; block: bigint }>();
  for (let sequence = 1n; sequence <= headSequence; sequence++) {
    const block = decodePoolBlock(unhex((await fetchOk(source, `${pool}/blocks/${sequence}`)).block_hex));
    if (!equal(block.sequencerKey, sequencerKey)) fail(`block ${sequence} is signed by a different sequencer key`);
    if (!equal(block.poolId, registration.poolId) || !equal(block.chain, registration.chain) || block.sequence !== sequence) {
      fail(`block ${sequence} belongs to another pool, chain or position`);
    }
    if (block.netBaseSats !== netBase(registration) || block.aggregateCapSats !== registration.aggregateCapSats) {
      fail(`block ${sequence} states a net base or order limit the registration does not`);
    }
    const previous = blocks.at(-1);
    if (previous) {
      if (!equal(block.previousBlockHash, previous.blockHash) || block.activeExposureBefore > previous.activeExposureAfter) {
        fail(`block ${sequence} does not follow block ${sequence - 1n}`);
      }
    }
    for (const entry of block.entries) {
      if (entry.decision !== BlockDecision.Accepted) continue;
      const id = hex(entry.orderId);
      if (accepted.has(id)) fail(`order ${id.slice(0, 12)} is accepted twice`);
      accepted.set(id, { sats: entry.satsAmount, block: sequence });
    }
    if (needed > 0) {
      const signed = await source.get(`${pool}/blocks/${sequence}/signatures`);
      if (signed.status === 200) {
        const by = new Set<string>();
        for (const text of signed.body.signatures_hex ?? []) {
          const signature = decodeBlockSignature(unhex(text));
          if (signature.blockSequence !== sequence || !equal(signature.blockHash, block.blockHash) || !equal(signature.poolId, registration.poolId) || !committeeKeys.has(hex(signature.committeeKey))) {
            fail(`block ${sequence}: a signature is not one of this pool's key holders' on this block`);
          }
          for (const [pins, count, hash] of [
            [eventPins, signature.eventCount, signature.eventHash],
            [judgingPins, signature.judgingCount, signature.judgingHash],
          ] as const) {
            const last = pins.at(-1);
            if (last && last.block === sequence) {
              if (last.count !== count || !equal(last.hash, hash)) fail(`block ${sequence}: its key holders pin different records`);
            } else {
              pins.push({ block: sequence, count, hash });
            }
          }
          by.add(hex(signature.committeeKey));
        }
        if (by.size < needed) fail(`block ${sequence} is signed by ${by.size} key holders; the pool needs ${needed}`);
      }
    }
    blocks.push(block);
  }
  if (blocks.length > 0 && !equal(blocks.at(-1)!.blockHash, unhex(headAnswer.block_hash))) {
    fail("the head the service states is not the hash of its last block");
  }
  report.checked.push(`blocks: ${blocks.length} signed by the sequencer key, each linked to the one before; ${accepted.size} orders accepted`);
  if (eventPins.length > 0) report.checked.push(`blocks: each signed by at least ${needed} of the pool's key holders`);

  // ---- Order events ---------------------------------------------------------
  const events: OrderEvent[] = [];
  for (const text of (await fetchOk(source, `${pool}/events`)).events ?? []) {
    const event = decodeOrderEvent(unhex(text), eventKey(BigInt(events.length + 1)));
    const previous = events.at(-1);
    if (event.eventSequence !== BigInt(events.length + 1) || (previous && !equal(event.previousEventHash, previous.eventHash))) {
      fail(`event ${events.length + 1} does not follow the one before`);
    }
    if (!equal(event.poolId, registration.poolId)) fail(`event ${events.length + 1} is for another pool`);
    const order = accepted.get(hex(event.orderId));
    if (!order || order.sats !== event.satsAmount) fail(`event ${events.length + 1} names an order no block accepted`);
    events.push(event);
  }
  report.checked.push(`events: ${events.length} signed, in an unbroken chain, each for an accepted order`);
  let lastEventPin = 0n;
  for (const pin of eventPins) {
    if (pin.count < lastEventPin) fail(`block ${pin.block} pins fewer order events than the block before it`);
    lastEventPin = pin.count;
    const expected = pin.count === 0n ? new Uint8Array(32) : (events[Number(pin.count) - 1]?.eventHash ?? fail(`block ${pin.block} pins events the record does not hold`));
    if (!equal(expected, pin.hash)) fail(`block ${pin.block} pins order events that are not the record's`);
  }
  if (eventPins.length > 0) report.checked.push(`order events: the key holders pinned ${lastEventPin} of ${events.length}`);

  // ---- The judging log --------------------------------------------------------
  let logEntries: JudgingEntry[] = [];
  const firstPage = await source.get(`${pool}/judging/log?from=1`);
  if (firstPage.status === 200) {
    const items: { entry: Bytes; logHash: Bytes }[] = [];
    let page = firstPage.body;
    while (page.entries?.length) {
      for (const item of page.entries) items.push({ entry: unhex(item.entry_hex), logHash: unhex(item.log_hash) });
      page = await fetchOk(source, `${pool}/judging/log?from=${items.length + 1}`);
    }
    const log = checkLog(items);
    logEntries = log.entries;
    let last = 0n;
    for (const pin of judgingPins) {
      if (pin.count < last) fail(`block ${pin.block} pins fewer judging entries than the block before it`);
      last = pin.count;
      const expected = pin.count === 0n ? new Uint8Array(32) : (log.hashes[Number(pin.count) - 1] ?? fail(`block ${pin.block} pins judging entries the log does not hold`));
      if (!equal(expected, pin.hash)) fail(`block ${pin.block} pins a judging log that is not the service's`);
    }
    report.checked.push(`judging log: ${log.entries.length} entries, chained; the key holders pinned ${last}; every vote by a drawn judge; every decision is its round's votes`);
  }

  // ---- Decisions ----------------------------------------------------------------
  const appealed = [...new Set(events.filter((event) => event.kind === ActionKind.Appeal).map((event) => hex(event.orderId)))];
  let decided = 0;
  let draws = 0;
  for (const order of appealed) {
    const { status, body } = await source.get(`${pool}/orders/${order}/judging`);
    if (status !== 200 || !body?.decision) continue;
    const decision = decodeDecision(unhex(body.decision.decision_hex));
    if (!equal(decision.poolId, registration.poolId) || hex(decision.orderId) !== order) fail(`order ${order.slice(0, 12)}: the decision is for another order`);
    const votes = (body.decision.votes_hex ?? []).map((text: string) => decodeVote(unhex(text)));
    if (!equal(votesCommitment(votes), decision.votesCommitment)) fail(`order ${order.slice(0, 12)}: the decision is not its votes`);
    const judges: Bytes[] = (body.judges ?? []).map((judge: any) => unhex(judge.judge_key));
    for (const vote of votes) {
      if (vote.round !== decision.round || !judges.some((judge) => equal(judge, vote.judgeKey))) {
        fail(`order ${order.slice(0, 12)}: a vote is not by a judge of the deciding round`);
      }
    }
    if (votes.filter((vote: any) => vote.outcome === decision.outcome).length !== decision.votesFor) {
      fail(`order ${order.slice(0, 12)}: the decision miscounts its votes`);
    }
    if (decision.body === Body.OutsideJudges) {
      const candidates = await fetchOk(source, `${pool}/orders/${order}/judging/candidates`);
      const list = (candidates.rounds ?? []).find((item: any) => item.round === decision.round)?.candidates ?? fail(`order ${order.slice(0, 12)}: no list for the deciding round`);
      const listed = list.map(unhex);
      if (listed.some((key: Bytes) => seatOperators.has(hex(key)) || equal(key, registration.providerKey))) {
        fail(`order ${order.slice(0, 12)}: the list names a key holder or the provider`);
      }
      const drawn = drawOutsideJudges(unhex(body.draw_entropy), registration.poolId, unhex(order), decision.round, listed, outsideJudgesPerCase(seats.length));
      const asked = [...judges].sort((a, b) => (hex(a) < hex(b) ? -1 : 1));
      if (drawn.length !== asked.length || drawn.some((key, i) => !equal(key, asked[i]!))) {
        fail(`order ${order.slice(0, 12)}: the judges asked are not the ones the draw picks from the published list`);
      }
      draws++;
    }
    const logged = logEntries.find((entry) => entry.kind === "decision" && hex(entry.decision.orderId) === order);
    if (logEntries.length > 0 && (!logged || logged.kind !== "decision" || !equal(logged.decision.bytes, decision.bytes))) {
      fail(`order ${order.slice(0, 12)}: the decision the service shows is not the one in the judging log`);
    }
    if (decision.outcome === Outcome.Refund) {
      const refund = await source.get(`${pool}/orders/${order}/refund`);
      if (refund.status === 200 && BigInt(refund.body.refund_sats ?? -1) !== accepted.get(order)?.sats) {
        fail(`order ${order.slice(0, 12)}: the refund is not the order's full amount`);
      }
    }
    decided++;
  }
  report.checked.push(`judging: ${appealed.length} appeals, ${decided} decided, each decision its votes${draws ? `; ${draws} draw(s) repeated from the published list` : ""}`);

  // ---- The signed head ------------------------------------------------------------
  const signedHead = await source.get(`${pool}/head/signed`);
  if (signedHead.status === 200) {
    const head = decodeLedgerHead(unhex(signedHead.body.head_hex));
    if (!equal(head.poolId, registration.poolId)) fail("the signed head is for another pool");
    const blockThere = head.blockSequence === 0n || equal(blocks[Number(head.blockSequence) - 1]?.blockHash ?? new Uint8Array(), head.blockHash);
    const eventThere = head.eventCount === 0n || equal(events[Number(head.eventCount) - 1]?.eventHash ?? new Uint8Array(), head.eventHash);
    if (!blockThere || !eventThere) fail("the record does not contain its own signed head");
    const counters = (signedHead.body.countersignatures ?? []).filter((item: any) =>
      verifyCountersignature(head, unhex(item.witness_key_hex), unhex(item.signature_hex)),
    ).length;
    report.checked.push(`head: block ${head.blockSequence}, event ${head.eventCount}; the record contains it; ${counters} good countersignature(s)`);
  } else {
    report.notChecked.push("that the record is complete: no signed head is published");
  }
  report.notChecked.push("anything on Bitcoin: use abslctl check-pool --node-rpc for that");
  return report;
}
