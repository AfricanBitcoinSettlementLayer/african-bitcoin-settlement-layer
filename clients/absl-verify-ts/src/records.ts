// Every ABSL signed record this checker reads, decoded from its bytes and
// verified. Written from spec/schemas/*.md: numbers are big-endian, keys
// are BIP340 x-only, each signature is over SHA-256(domain || record).

import {
  type Bytes,
  Reader,
  compare,
  concat,
  domain,
  equal,
  fail,
  isXOnlyKey,
  isZero,
  requireSignature,
  sha256,
  tag,
  u32,
  u64,
  u8,
} from "./bytes.ts";

function key(reader: Reader, what: string): Bytes {
  const value = reader.key();
  if (!isXOnlyKey(value)) fail(`${what} is not a valid public key`);
  return value;
}

// ---- ABSL-POOLREG/1 -------------------------------------------------------

export interface PoolOutPoint {
  /** Transaction hash in wire byte order. */
  txid: Bytes;
  vout: number;
}

export function outpointSetCommitment(outpoints: PoolOutPoint[]): Bytes {
  if (outpoints.length === 0) fail("no outpoints");
  const sorted = [...outpoints].sort((a, b) => compare(a.txid, b.txid) || a.vout - b.vout);
  for (let i = 1; i < sorted.length; i++) {
    if (equal(sorted[i]!.txid, sorted[i - 1]!.txid) && sorted[i]!.vout === sorted[i - 1]!.vout) {
      fail("an outpoint is listed twice");
    }
  }
  return sha256(
    domain("ABSL/OUTPOINT-SET/1"),
    u32(sorted.length),
    ...sorted.flatMap((outpoint) => [outpoint.txid, u32(outpoint.vout)]),
  );
}

export function derivePoolId(chain: Bytes, provider: Bytes, policy: Bytes, outpoints: Bytes): Bytes {
  return sha256(domain("ABSL/POOL-ID/1"), chain, provider, policy, outpoints);
}

export interface PoolRegistration {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  providerKey: Bytes;
  collateralPolicyHash: Bytes;
  outpointSetCommitment: Bytes;
  collateralVerificationRef: Bytes;
  collateralSats: bigint;
  feeReserveSats: bigint;
  aggregateCapSats: bigint;
  sequencerKey: Bytes;
  registrySequence: bigint;
  previousRegistrationHash: Bytes;
}

export function netBase(registration: { collateralSats: bigint; feeReserveSats: bigint }): bigint {
  return registration.collateralSats - registration.feeReserveSats;
}

export function decodePoolRegistration(bytes: Bytes): PoolRegistration {
  if (bytes.length !== 304 + 64) fail("a pool registration is 368 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-POOLREG/1");
  const record: PoolRegistration = {
    bytes,
    chain: r.key(),
    poolId: r.key(),
    providerKey: key(r, "the provider key"),
    collateralPolicyHash: r.key(),
    outpointSetCommitment: r.key(),
    collateralVerificationRef: r.key(),
    collateralSats: r.u64(),
    feeReserveSats: r.u64(),
    aggregateCapSats: r.u64(),
    sequencerKey: key(r, "the sequencer key"),
    registrySequence: r.u64(),
    previousRegistrationHash: r.key(),
  };
  const signature = r.take(64);
  r.end();
  if (
    isZero(record.chain) ||
    isZero(record.collateralPolicyHash) ||
    isZero(record.outpointSetCommitment) ||
    isZero(record.collateralVerificationRef) ||
    record.collateralSats === 0n ||
    record.feeReserveSats >= record.collateralSats ||
    record.aggregateCapSats > netBase(record) / 2n ||
    record.registrySequence === 0n ||
    (record.registrySequence === 1n) !== isZero(record.previousRegistrationHash) ||
    !equal(
      record.poolId,
      derivePoolId(record.chain, record.providerKey, record.collateralPolicyHash, record.outpointSetCommitment),
    )
  ) {
    fail("the pool registration breaks the format rules");
  }
  requireSignature(
    record.sequencerKey,
    sha256(domain("ABSL/POOLREG/1/sign"), bytes.slice(0, 304)),
    signature,
    "pool registration",
  );
  return record;
}

// ---- ABSL-SINTENT/1 -------------------------------------------------------

export interface OrderIntent {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  orderId: Bytes;
  satsAmount: bigint;
  refundCommitment: Bytes;
  walletNonce: Bytes;
  walletKey: Bytes;
  issuedAt: bigint;
  expiresAt: bigint;
  /** What a block entry names the order by. */
  requestCommitment: Bytes;
}

export function decodeOrderIntent(bytes: Bytes): OrderIntent {
  const intentLength = 16 + 32 * 3 + 8 + 32 * 2;
  if (bytes.length !== 16 + intentLength + 32 + 8 + 8 + 64) fail("a signed order is 336 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-SINTENT/1");
  r.expectTag("ABSL-INTENT/1");
  const chain = r.key();
  const poolId = r.key();
  const orderId = r.key();
  const satsAmount = r.u64();
  const refundCommitment = r.key();
  const walletNonce = r.key();
  const walletKey = key(r, "the wallet key");
  const issuedAt = r.u64();
  const expiresAt = r.u64();
  const unsigned = bytes.slice(0, r.offset);
  const signature = r.take(64);
  r.end();
  if (
    [chain, poolId, orderId, refundCommitment, walletNonce].some(isZero) ||
    satsAmount === 0n ||
    issuedAt === 0n ||
    expiresAt <= issuedAt ||
    expiresAt - issuedAt > 180n
  ) {
    fail("the order breaks the format rules");
  }
  requireSignature(walletKey, sha256(domain("ABSL/SIGNED-INTENT/1/sign"), unsigned), signature, "order");
  return {
    bytes,
    chain,
    poolId,
    orderId,
    satsAmount,
    refundCommitment,
    walletNonce,
    walletKey,
    issuedAt,
    expiresAt,
    requestCommitment: sha256(domain("ABSL/SIGNED-INTENT/1/commit"), unsigned),
  };
}

// ---- ABSL-POOLBLOCK/1 -----------------------------------------------------

export const BlockDecision = { Accepted: 0, RejectedCapacity: 1, RejectedPerOrderLimit: 2, RejectedInvalidRequest: 3 } as const;

export interface PoolBlockEntry {
  queueSequence: bigint;
  orderId: Bytes;
  satsAmount: bigint;
  requestCommitment: Bytes;
  decision: number;
}

export interface PoolBlock {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  sequencerKey: Bytes;
  sequence: bigint;
  previousBlockHash: Bytes;
  windowStart: bigint;
  committedAt: bigint;
  netBaseSats: bigint;
  aggregateCapSats: bigint;
  activeExposureBefore: bigint;
  activeExposureAfter: bigint;
  availableAfterSats: bigint;
  unencumberedAfterSats: bigint;
  entries: PoolBlockEntry[];
  /** SHA-256 of the block without its signature, under the block-hash domain. */
  blockHash: Bytes;
}

export function decodePoolBlock(bytes: Bytes): PoolBlock {
  const r = new Reader(bytes);
  r.expectTag("ABSL-POOLBLOCK/1");
  const head = {
    chain: r.key(),
    poolId: r.key(),
    sequencerKey: key(r, "the sequencer key"),
    sequence: r.u64(),
    previousBlockHash: r.key(),
    windowStart: r.u64(),
    committedAt: r.u64(),
    netBaseSats: r.u64(),
    aggregateCapSats: r.u64(),
    activeExposureBefore: r.u64(),
    activeExposureAfter: r.u64(),
    availableAfterSats: r.u64(),
    unencumberedAfterSats: r.u64(),
  };
  const count = r.u32();
  if (bytes.length !== 220 + count * 82 + 64) fail("the block's length does not match its entries");
  const entries: PoolBlockEntry[] = [];
  for (let i = 0; i < count; i++) {
    const entry = {
      queueSequence: r.u64(),
      orderId: r.key(),
      satsAmount: r.u64(),
      requestCommitment: r.key(),
      decision: r.byte(),
    };
    if (r.byte() !== 0 || entry.decision > 3) fail("a block entry breaks the format rules");
    entries.push(entry);
  }
  const unsigned = bytes.slice(0, r.offset);
  const signature = r.take(64);
  r.end();
  const block: PoolBlock = { bytes, ...head, entries, blockHash: sha256(domain("ABSL/POOLBLOCK/1/hash"), unsigned) };
  validatePoolBlock(block);
  requireSignature(block.sequencerKey, sha256(domain("ABSL/POOLBLOCK/1/sign"), unsigned), signature, "pool block");
  return block;
}

function validatePoolBlock(block: PoolBlock): void {
  const bad = () => fail(`block ${block.sequence} breaks the format rules`);
  if (
    isZero(block.chain) ||
    isZero(block.poolId) ||
    block.sequence === 0n ||
    (block.sequence === 1n) !== isZero(block.previousBlockHash) ||
    (block.sequence === 1n && block.activeExposureBefore !== 0n) ||
    block.aggregateCapSats > block.netBaseSats / 2n ||
    block.activeExposureBefore > block.aggregateCapSats ||
    block.activeExposureAfter > block.aggregateCapSats ||
    block.committedAt < block.windowStart
  ) {
    bad();
  }
  let lastQueue = 0n;
  let running = block.activeExposureBefore;
  const seen = new Set<string>();
  for (const entry of block.entries) {
    const id = Array.from(entry.orderId).join(",");
    if (
      entry.queueSequence <= lastQueue ||
      isZero(entry.orderId) ||
      entry.satsAmount === 0n ||
      isZero(entry.requestCommitment) ||
      seen.has(id)
    ) {
      bad();
    }
    seen.add(id);
    lastQueue = entry.queueSequence;
    if (entry.decision === BlockDecision.Accepted) {
      if (entry.satsAmount > block.netBaseSats / 4n || running + entry.satsAmount > block.aggregateCapSats) bad();
      running += entry.satsAmount;
    }
  }
  const floor = (value: bigint) => (value < 0n ? 0n : value);
  if (
    running !== block.activeExposureAfter ||
    block.availableAfterSats !== floor(block.aggregateCapSats - block.activeExposureAfter) ||
    block.unencumberedAfterSats !== floor(block.netBaseSats - block.activeExposureAfter)
  ) {
    bad();
  }
}

// ---- ABSL-OEVENT/1 --------------------------------------------------------

export const ActionKind = { FiatPaid: 1, Appeal: 2, Release: 3 } as const;

export interface OrderEvent {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  acceptedBlockSequence: bigint;
  queueSequence: bigint;
  orderId: Bytes;
  satsAmount: bigint;
  requestCommitment: Bytes;
  eventSequence: bigint;
  previousEventHash: Bytes;
  kind: number;
  actorKey: Bytes;
  appendedAt: bigint;
  eventHash: Bytes;
}

/** An order event, signed by the sequencer; a fiat report or appeal is also
 * signed by the provider or payer who acted. */
export function decodeOrderEvent(bytes: Bytes, sequencerKey: Bytes): OrderEvent {
  if (bytes.length !== 377) fail("an order event is 377 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-OEVENT/1");
  const fields = {
    chain: r.key(),
    poolId: r.key(),
    acceptedBlockSequence: r.u64(),
    queueSequence: r.u64(),
    orderId: r.key(),
    satsAmount: r.u64(),
    requestCommitment: r.key(),
    eventSequence: r.u64(),
    previousEventHash: r.key(),
    kind: r.byte(),
    actorKey: r.key(),
    appendedAt: r.u64(),
  };
  const actorSignature = r.take(64);
  const unsigned = bytes.slice(0, r.offset);
  const sequencerSignature = r.take(64);
  r.end();
  if (
    isZero(fields.chain) ||
    isZero(fields.poolId) ||
    fields.acceptedBlockSequence === 0n ||
    fields.queueSequence === 0n ||
    isZero(fields.orderId) ||
    fields.satsAmount === 0n ||
    isZero(fields.requestCommitment) ||
    fields.eventSequence === 0n ||
    fields.appendedAt === 0n ||
    (fields.eventSequence === 1n) !== isZero(fields.previousEventHash) ||
    ![1, 2, 3].includes(fields.kind)
  ) {
    fail("an order event breaks the format rules");
  }
  if (fields.kind === ActionKind.Release) {
    if (!isZero(fields.actorKey) || !isZero(actorSignature)) fail("a release carries an actor");
  } else {
    const actorDigest = sha256(
      domain("ABSL/OACTION/1/sign"),
      tag("ABSL-OACTION/1"),
      fields.chain,
      fields.poolId,
      u64(fields.acceptedBlockSequence),
      u64(fields.queueSequence),
      fields.orderId,
      u64(fields.satsAmount),
      fields.requestCommitment,
      u8(fields.kind),
      fields.actorKey,
    );
    requireSignature(fields.actorKey, actorDigest, actorSignature, "the actor of an order event");
  }
  requireSignature(sequencerKey, sha256(domain("ABSL/OEVENT/1/sign"), unsigned), sequencerSignature, "order event");
  return { bytes, ...fields, eventHash: sha256(domain("ABSL/OEVENT/1/hash"), bytes) };
}

// ---- ABSL-HEAD/1 and ABSL-FAULT/1 -----------------------------------------

export interface LedgerHead {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  sequencerKey: Bytes;
  blockSequence: bigint;
  blockHash: Bytes;
  eventCount: bigint;
  eventHash: Bytes;
  judgeListCount: bigint;
  judgeListsCommitment: Bytes;
  chainHeight: number;
  issuedAt: bigint;
  /** SHA-256 of the signed head. */
  headHash: Bytes;
}

export function decodeLedgerHead(bytes: Bytes): LedgerHead {
  if (bytes.length !== 244 + 64) fail("a signed head is 308 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-HEAD/1");
  const head = {
    chain: r.key(),
    poolId: r.key(),
    sequencerKey: key(r, "the sequencer key"),
    blockSequence: r.u64(),
    blockHash: r.key(),
    eventCount: r.u64(),
    eventHash: r.key(),
    judgeListCount: r.u64(),
    judgeListsCommitment: r.key(),
    chainHeight: r.u32(),
    issuedAt: r.u64(),
  };
  const signature = r.take(64);
  r.end();
  if (
    isZero(head.chain) ||
    isZero(head.poolId) ||
    head.issuedAt === 0n ||
    (head.eventCount === 0n) !== isZero(head.eventHash)
  ) {
    fail("the head breaks the format rules");
  }
  requireSignature(head.sequencerKey, sha256(domain("ABSL/HEAD/1/sign"), bytes.slice(0, 244)), signature, "head");
  return { bytes, ...head, headHash: sha256(bytes) };
}

/** Whether a key holder's countersignature on a head is good. */
export function verifyCountersignature(head: LedgerHead, witnessKey: Bytes, signature: Bytes): boolean {
  if (equal(witnessKey, head.sequencerKey)) return false;
  try {
    requireSignature(witnessKey, sha256(domain("ABSL/HEAD/1/countersign"), head.headHash, witnessKey), signature, "countersignature");
    return true;
  } catch {
    return false;
  }
}

export type HeadConflict = "TwoBlocksAtOneSequence" | "TwoEventsAtOnePosition" | "TwoSetsOfJudgeLists" | "CountersCrossed";

/** Why two heads of one key cannot both be true, or `null`. */
export function headsConflict(a: LedgerHead, b: LedgerHead): HeadConflict | null {
  if (!equal(a.sequencerKey, b.sequencerKey) || !equal(a.poolId, b.poolId) || !equal(a.chain, b.chain)) return null;
  if (a.blockSequence === b.blockSequence && !equal(a.blockHash, b.blockHash)) return "TwoBlocksAtOneSequence";
  if (a.eventCount === b.eventCount && !equal(a.eventHash, b.eventHash)) return "TwoEventsAtOnePosition";
  if (a.judgeListCount === b.judgeListCount && !equal(a.judgeListsCommitment, b.judgeListsCommitment)) {
    return "TwoSetsOfJudgeLists";
  }
  const counters = (head: LedgerHead) => [head.blockSequence, head.eventCount, head.judgeListCount];
  const [ca, cb] = [counters(a), counters(b)];
  const ahead = ca.some((value, i) => value > cb[i]!);
  const behind = ca.some((value, i) => value < cb[i]!);
  return ahead && behind ? "CountersCrossed" : null;
}

export interface SequencerFault {
  bytes: Bytes;
  first: LedgerHead;
  second: LedgerHead;
  conflict: HeadConflict;
  faultHash: Bytes;
}

export function decodeFault(bytes: Bytes): SequencerFault {
  if (bytes.length !== 16 + 2 * 308) fail("a fault proof is 632 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-FAULT/1");
  const first = decodeLedgerHead(r.take(308));
  const second = decodeLedgerHead(r.take(308));
  r.end();
  const conflict = headsConflict(first, second) ?? fail("the two heads prove no fault");
  return { bytes, first, second, conflict, faultHash: sha256(bytes) };
}

// ---- ABSL-HANDOVER/1 and ABSL-TAKEOVER/1 ----------------------------------

export interface Handover {
  chain: Bytes;
  poolId: Bytes;
  oldSequencerKey: Bytes;
  newSequencerKey: Bytes;
  faultHash: Bytes;
  lastHeadHash: Bytes;
  committeeKey: Bytes;
  issuedAt: bigint;
}

export function decodeHandover(bytes: Bytes): Handover {
  if (bytes.length !== 248 + 64) fail("a handover approval is 312 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-HANDOVER/1");
  const record: Handover = {
    chain: r.key(),
    poolId: r.key(),
    oldSequencerKey: key(r, "the old sequencer key"),
    newSequencerKey: key(r, "the new sequencer key"),
    faultHash: r.key(),
    lastHeadHash: r.key(),
    committeeKey: key(r, "the committee key"),
    issuedAt: r.u64(),
  };
  const signature = r.take(64);
  r.end();
  if (
    isZero(record.chain) ||
    isZero(record.poolId) ||
    isZero(record.faultHash) ||
    equal(record.oldSequencerKey, record.newSequencerKey) ||
    record.issuedAt === 0n
  ) {
    fail("the handover breaks the format rules");
  }
  requireSignature(record.committeeKey, sha256(domain("ABSL/HANDOVER/1/sign"), bytes.slice(0, 248)), signature, "handover");
  return record;
}

export interface Takeover {
  chain: Bytes;
  poolId: Bytes;
  oldSequencerKey: Bytes;
  newSequencerKey: Bytes;
  lastHeadHash: Bytes;
  committeeKey: Bytes;
  lastSeenAliveAt: bigint;
  silenceSeconds: bigint;
  issuedAt: bigint;
}

export function decodeTakeover(bytes: Bytes): Takeover {
  if (bytes.length !== 232 + 64) fail("a takeover confirmation is 296 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-TAKEOVER/1");
  const record: Takeover = {
    chain: r.key(),
    poolId: r.key(),
    oldSequencerKey: key(r, "the old sequencer key"),
    newSequencerKey: key(r, "the new sequencer key"),
    lastHeadHash: r.key(),
    committeeKey: key(r, "the committee key"),
    lastSeenAliveAt: r.u64(),
    silenceSeconds: r.u64(),
    issuedAt: r.u64(),
  };
  const signature = r.take(64);
  r.end();
  if (
    isZero(record.chain) ||
    isZero(record.poolId) ||
    equal(record.oldSequencerKey, record.newSequencerKey) ||
    record.lastSeenAliveAt === 0n ||
    record.silenceSeconds === 0n ||
    record.issuedAt < record.lastSeenAliveAt + record.silenceSeconds
  ) {
    fail("the takeover breaks the format rules");
  }
  requireSignature(record.committeeKey, sha256(domain("ABSL/TAKEOVER/1/sign"), bytes.slice(0, 232)), signature, "takeover");
  return record;
}

// ---- ABSL-EVIDENCE/1 and ABSL-STMT-DELAY1 ---------------------------------

export const Party = { Provider: 1, Payer: 2 } as const;

export interface Evidence {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  orderId: Bytes;
  round: number;
  party: number;
  partyKey: Bytes;
  statementHash: Bytes;
  bundleHash: Bytes;
  issuedAt: bigint;
}

export function decodeEvidence(bytes: Bytes): Evidence {
  if (bytes.length !== 218 + 64) fail("a statement record is 282 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-EVIDENCE/1");
  const record: Evidence = {
    bytes,
    chain: r.key(),
    poolId: r.key(),
    orderId: r.key(),
    round: r.byte(),
    party: r.byte(),
    partyKey: key(r, "the party key"),
    statementHash: r.key(),
    bundleHash: r.key(),
    issuedAt: r.u64(),
  };
  const signature = r.take(64);
  r.end();
  if (
    [record.chain, record.poolId, record.orderId, record.statementHash, record.bundleHash].some(isZero) ||
    record.round === 0 ||
    ![1, 2].includes(record.party) ||
    record.issuedAt === 0n
  ) {
    fail("the statement record breaks the format rules");
  }
  requireSignature(record.partyKey, sha256(domain("ABSL/EVIDENCE/1/sign"), bytes.slice(0, 218)), signature, "statement record");
  return record;
}

export interface StatementDelay {
  chain: Bytes;
  poolId: Bytes;
  orderId: Bytes;
  round: number;
  party: number;
  partyKey: Bytes;
  requestedAt: bigint;
  issuedAt: bigint;
}

export function decodeStatementDelay(bytes: Bytes): StatementDelay {
  if (bytes.length !== 162 + 64) fail("a late-statement note is 226 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-STMT-DELAY1");
  const record: StatementDelay = {
    chain: r.key(),
    poolId: r.key(),
    orderId: r.key(),
    round: r.byte(),
    party: r.byte(),
    partyKey: key(r, "the party key"),
    requestedAt: r.u64(),
    issuedAt: r.u64(),
  };
  const signature = r.take(64);
  r.end();
  if (
    [record.chain, record.poolId, record.orderId].some(isZero) ||
    ![1, 2].includes(record.party) ||
    record.round === 0 ||
    record.requestedAt === 0n ||
    record.issuedAt < record.requestedAt
  ) {
    fail("the late-statement note breaks the format rules");
  }
  requireSignature(record.partyKey, sha256(domain("ABSL/STMT-DELAY/1/sign"), bytes.slice(0, 162)), signature, "late-statement note");
  return record;
}

// ---- ABSL-RAILS/1 ---------------------------------------------------------

export interface ListedRail {
  name: string;
  currency: string;
  proof: number;
}

export interface ProviderRails {
  chain: Bytes;
  providerKey: Bytes;
  sequence: bigint;
  issuedAt: bigint;
  rails: ListedRail[];
}

export function decodeProviderRails(bytes: Bytes): ProviderRails {
  const r = new Reader(bytes);
  r.expectTag("ABSL-RAILS/1");
  const header = { chain: r.key(), providerKey: key(r, "the provider key"), sequence: r.u64(), issuedAt: r.u64() };
  const count = r.byte();
  const rails: ListedRail[] = [];
  for (let i = 0; i < count; i++) {
    const name = new TextDecoder().decode(r.take(r.byte()));
    const currency = new TextDecoder().decode(r.take(3));
    const proof = r.byte();
    if (!/^[a-z0-9-]{1,64}$/.test(name) || !/^[A-Z]{3}$/.test(currency)) fail("a rail breaks the format rules");
    if (rails.some((rail) => rail.name === name)) fail("a rail is listed twice");
    rails.push({ name, currency, proof });
  }
  const unsigned = bytes.slice(0, r.offset);
  const signature = r.take(64);
  r.end();
  if (isZero(header.chain) || header.sequence === 0n || header.issuedAt === 0n || count === 0) {
    fail("the rails list breaks the format rules");
  }
  requireSignature(header.providerKey, sha256(domain("ABSL/RAILS/1/sign"), unsigned), signature, "rails list");
  return { ...header, rails };
}

// ---- ABSL-SEAT/1 ----------------------------------------------------------

export interface CommitteeSeat {
  chain: Bytes;
  poolProviderKey: Bytes;
  operatorKey: Bytes;
  committeeKey: Bytes;
  /** 1 provider, 2 wallet. */
  seatClass: number;
  issuedAt: bigint;
}

export function decodeSeat(bytes: Bytes): CommitteeSeat {
  if (bytes.length !== 153 + 128) fail("a seat record is 281 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-SEAT/1");
  const seat: CommitteeSeat = {
    chain: r.key(),
    poolProviderKey: key(r, "the provider key"),
    operatorKey: key(r, "the operator key"),
    committeeKey: key(r, "the committee key"),
    seatClass: r.byte(),
    issuedAt: r.u64(),
  };
  const operatorSignature = r.take(64);
  const keySignature = r.take(64);
  r.end();
  if (![1, 2].includes(seat.seatClass)) fail("the seat breaks the format rules");
  const body = bytes.slice(0, 153);
  requireSignature(seat.operatorKey, sha256(domain("ABSL/SEAT/1/operator-sign"), body), operatorSignature, "seat (operator)");
  requireSignature(seat.committeeKey, sha256(domain("ABSL/SEAT/1/committee-key-sign"), body), keySignature, "seat (committee key)");
  return seat;
}

/** Signatures a refund and a block need for a committee of this size. */
export function threshold(keyHolders: number): number {
  const stages: Record<number, number> = { 3: 2, 5: 4, 9: 6 };
  return stages[keyHolders] ?? fail(`${keyHolders} key holders is not a committee stage`);
}

/** Judges drawn from outside per case at each committee size. */
export function outsideJudgesPerCase(keyHolders: number): number {
  const stages: Record<number, number> = { 3: 0, 5: 3, 9: 5 };
  return stages[keyHolders] ?? fail(`${keyHolders} key holders is not a committee stage`);
}

export { concat };
