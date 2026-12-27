// Everything a payer's wallet signs for an order, and the provider's records
// it reads before it pays. Layouts are those of spec/schemas.

import {
  type Bytes,
  Reader,
  ascii,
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
} from "absl-verify/src/bytes.ts";
import { type OrderIntent, decodeOrderIntent } from "absl-verify/src/records.ts";

import { type SecretKey, publicKey, signDigest } from "./sign.ts";

// ---- Refund commitment ------------------------------------------------------

function compactSize(length: number): Bytes {
  if (length < 253) return u8(length);
  if (length <= 0xffff) return new Uint8Array([0xfd, length & 0xff, length >> 8]);
  const out = new Uint8Array(5);
  out[0] = 0xfe;
  new DataView(out.buffer).setUint32(1, length, true);
  return out;
}

/** Commit to the on-chain script a refund pays, without showing it. Keep
 * `salt` and the script: the refund needs them. */
export function refundCommitment(chain: Bytes, salt: Bytes, scriptPubkey: Bytes): Bytes {
  if (scriptPubkey.length === 0 || scriptPubkey.length > 10_000) fail("a refund script is 1 to 10,000 bytes");
  if (salt.length !== 32 || isZero(salt)) fail("the refund salt is 32 random bytes");
  return sha256(ascii("ABSL/refund/v2"), chain, salt, compactSize(scriptPubkey.length), scriptPubkey);
}

// ---- ABSL-SINTENT/1 -----------------------------------------------------------

export const INTENT_MAX_LIFETIME_SECONDS = 180n;

export interface OrderRequest {
  chain: Bytes;
  poolId: Bytes;
  orderId: Bytes;
  satsAmount: bigint;
  refundCommitment: Bytes;
  walletNonce: Bytes;
  issuedAt: bigint;
  expiresAt: bigint;
}

/** Sign an order request. The result is what the service queues, with the
 * commitment the pool block will name the order by. */
export function signOrderIntent(request: OrderRequest, payer: SecretKey): OrderIntent {
  const { chain, poolId, orderId, satsAmount, refundCommitment, walletNonce, issuedAt, expiresAt } = request;
  if ([chain, poolId, orderId, refundCommitment, walletNonce].some(isZero) || satsAmount <= 0n) fail("an order request has an empty field");
  if (issuedAt <= 0n || expiresAt <= issuedAt || expiresAt - issuedAt > INTENT_MAX_LIFETIME_SECONDS) fail("an order request lives at most 180 seconds");
  const intent = concat(tag("ABSL-INTENT/1"), chain, poolId, orderId, u64(satsAmount), refundCommitment, walletNonce);
  const unsigned = concat(tag("ABSL-SINTENT/1"), intent, publicKey(payer), u64(issuedAt), u64(expiresAt));
  const signature = signDigest(payer, sha256(domain("ABSL/SIGNED-INTENT/1/sign"), unsigned));
  return decodeOrderIntent(concat(unsigned, signature));
}

// ---- ABSL-RELAY/1 ---------------------------------------------------------------

export const RELAY_ACCESS_HEADER = "x-absl-relay-access";

/** The header that opens the order's private relay to the payer. The
 * service accepts it for 60 seconds either side of `issuedAt`. */
export function signRelayAccess(poolId: Bytes, orderId: Bytes, issuedAt: bigint, payer: SecretKey): Bytes {
  const record = concat(tag("ABSL-RELAY/1"), poolId, orderId, publicKey(payer), u64(issuedAt));
  return concat(record, signDigest(payer, sha256(domain("ABSL/RELAY/1/sign"), record)));
}

// ---- ABSL-TERMS/2 ---------------------------------------------------------------

export interface Terms {
  bytes: Bytes;
  chain: Bytes;
  orderId: Bytes;
  invoicePaymentHash: Bytes;
  satsAmount: bigint;
  invoiceCreatedAt: bigint;
  invoiceExpiry: bigint;
  windowSeconds: number;
  refundCommitment: Bytes;
  collateralSetHash: Bytes;
  collateralPolicyHash: Bytes;
  providerKeyEpoch: bigint;
  logKeyRef: Bytes;
  lnPayeeNodeId: Bytes;
  parameterSetHash: Bytes;
  digest: Bytes;
}

export function decodeTerms(bytes: Bytes): Terms {
  if (bytes.length !== 337) fail("Terms are 337 bytes");
  if (!equal(bytes.slice(0, 12), ascii("ABSL-TERMS/2"))) fail("not ABSL-TERMS/2");
  const r = new Reader(bytes.slice(12));
  const terms: Terms = {
    bytes,
    chain: r.key(),
    orderId: r.key(),
    invoicePaymentHash: r.key(),
    satsAmount: r.u64(),
    invoiceCreatedAt: r.u64(),
    invoiceExpiry: r.u64(),
    windowSeconds: r.u32(),
    refundCommitment: r.key(),
    collateralSetHash: r.key(),
    collateralPolicyHash: r.key(),
    providerKeyEpoch: r.u64(),
    logKeyRef: r.key(),
    lnPayeeNodeId: r.take(33),
    parameterSetHash: r.key(),
    digest: sha256(domain("ABSL/TERMS/2/digest"), bytes),
  };
  r.end();
  if (
    terms.satsAmount === 0n ||
    terms.providerKeyEpoch === 0n ||
    [terms.chain, terms.orderId, terms.invoicePaymentHash, terms.refundCommitment, terms.collateralSetHash, terms.collateralPolicyHash, terms.parameterSetHash].some(isZero) ||
    terms.windowSeconds === 0 ||
    terms.invoiceExpiry <= terms.invoiceCreatedAt ||
    terms.invoiceExpiry - terms.invoiceCreatedAt > 600n ||
    !isXOnlyKey(terms.logKeyRef) ||
    ![2, 3].includes(terms.lnPayeeNodeId[0]!)
  ) {
    fail("Terms break the format rules");
  }
  return terms;
}

// ---- ABSL-INVOICE/1 -------------------------------------------------------------

export interface InvoiceBinding {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  acceptedBlockHash: Bytes;
  blockSequence: bigint;
  queueSequence: bigint;
  orderId: Bytes;
  satsAmount: bigint;
  requestCommitment: Bytes;
  termsDigest: Bytes;
  providerKey: Bytes;
}

export function decodeInvoiceBinding(bytes: Bytes): InvoiceBinding {
  if (bytes.length !== 264 + 64) fail("a signed invoice binding is 328 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-INVOICE/1");
  const binding: InvoiceBinding = {
    bytes,
    chain: r.key(),
    poolId: r.key(),
    acceptedBlockHash: r.key(),
    blockSequence: r.u64(),
    queueSequence: r.u64(),
    orderId: r.key(),
    satsAmount: r.u64(),
    requestCommitment: r.key(),
    termsDigest: r.key(),
    providerKey: r.key(),
  };
  const signature = r.take(64);
  r.end();
  if (
    [binding.chain, binding.poolId, binding.acceptedBlockHash, binding.orderId, binding.requestCommitment, binding.termsDigest].some(isZero) ||
    binding.blockSequence === 0n ||
    binding.queueSequence === 0n ||
    binding.satsAmount === 0n
  ) {
    fail("an invoice binding breaks the format rules");
  }
  requireSignature(binding.providerKey, sha256(domain("ABSL/INVOICE/1/sign"), bytes.slice(0, 264)), signature, "invoice binding");
  return binding;
}

// ---- ABSL-OFFER/1 ---------------------------------------------------------------

export const DeliveryKind = { Money: 1, Service: 2 } as const;
export const DeliveryClass = { Fast: 1, Standard: 2 } as const;
const OFFER_LENGTH = 16 + 32 * 9 + 8 + 3 + 8 + 1 + 1 + 4 + 8 + 8;

export interface FiatOffer {
  bytes: Bytes;
  chain: Bytes;
  poolId: Bytes;
  orderId: Bytes;
  satsAmount: bigint;
  requestCommitment: Bytes;
  termsDigest: Bytes;
  providerKey: Bytes;
  payerKey: Bytes;
  currency: string;
  localAmountMinor: bigint;
  railId: Bytes;
  deliveryKind: number;
  deliveryClass: number;
  deliveryWindowSeconds: number;
  recipientCommitment: Bytes;
  issuedAt: bigint;
  expiresAt: bigint;
}

/** The id of a payout rail by its name, such as "mobile-money". */
export function railId(name: string): Bytes {
  if (!/^[a-z0-9-]{1,64}$/.test(name)) fail("a rail name is 1 to 64 of a-z, 0-9 and '-'");
  return sha256(domain("ABSL/RAIL/1"), ascii(name));
}

/** Commit to the person the fiat goes to, on a rail. The wallet keeps the
 * salt; the provider is told the identifier privately. */
export function recipientCommitment(rail: Bytes, salt: Bytes, identifier: Bytes): Bytes {
  if (isZero(rail) || salt.length !== 32 || isZero(salt) || identifier.length === 0 || identifier.length > 128) {
    fail("a recipient needs a rail, a 32-byte salt and an identifier of 1 to 128 bytes");
  }
  const length = new Uint8Array([identifier.length >> 8, identifier.length & 0xff]);
  return sha256(domain("ABSL/RECIPIENT/1"), rail, salt, length, identifier);
}

export function decodeFiatOffer(bytes: Bytes): FiatOffer {
  if (bytes.length !== OFFER_LENGTH + 64) fail("a signed fiat offer is 409 bytes");
  const r = new Reader(bytes);
  r.expectTag("ABSL-OFFER/1");
  const offer: FiatOffer = {
    bytes,
    chain: r.key(),
    poolId: r.key(),
    orderId: r.key(),
    satsAmount: r.u64(),
    requestCommitment: r.key(),
    termsDigest: r.key(),
    providerKey: r.key(),
    payerKey: r.key(),
    currency: new TextDecoder().decode(r.take(3)),
    localAmountMinor: r.u64(),
    railId: r.key(),
    deliveryKind: r.byte(),
    deliveryClass: r.byte(),
    deliveryWindowSeconds: r.u32(),
    recipientCommitment: r.key(),
    issuedAt: r.u64(),
    expiresAt: r.u64(),
  };
  const signature = r.take(64);
  r.end();
  const maxWindow = offer.deliveryClass === DeliveryClass.Fast ? 900 : 2700;
  if (
    [offer.chain, offer.poolId, offer.orderId, offer.requestCommitment, offer.termsDigest, offer.railId, offer.recipientCommitment].some(isZero) ||
    offer.satsAmount === 0n ||
    offer.localAmountMinor === 0n ||
    !isXOnlyKey(offer.providerKey) ||
    !isXOnlyKey(offer.payerKey) ||
    equal(offer.providerKey, offer.payerKey) ||
    !/^[A-Z]{3}$/.test(offer.currency) ||
    ![1, 2].includes(offer.deliveryKind) ||
    ![1, 2].includes(offer.deliveryClass) ||
    offer.deliveryWindowSeconds === 0 ||
    offer.deliveryWindowSeconds > maxWindow ||
    offer.issuedAt === 0n ||
    offer.expiresAt <= offer.issuedAt ||
    offer.expiresAt - offer.issuedAt > 180n
  ) {
    fail("a fiat offer breaks the format rules");
  }
  requireSignature(offer.providerKey, sha256(domain("ABSL/OFFER/1/sign"), bytes.slice(0, OFFER_LENGTH)), signature, "fiat offer");
  return offer;
}

/** Countersign the provider's offer. Only after the checks in checks.ts,
 * and after the person paying has seen the amount, currency, rail and
 * recipient. */
export function acceptOffer(offer: FiatOffer, payer: SecretKey, now: bigint): Bytes {
  if (now < offer.issuedAt || now > offer.expiresAt) fail("the offer is not open at this time");
  if (!equal(publicKey(payer), offer.payerKey)) fail("the offer is for another payer key");
  const digest = sha256(domain("ABSL/OFFER/1/accept"), offer.bytes);
  return concat(offer.bytes, signDigest(payer, digest));
}

// ---- ABSL-OACTION/1: the payer's appeal -----------------------------------------

/** The payer's appeal: the fiat did not arrive, or the provider went silent.
 * The order is named as its accepted block entry names it. */
export function signAppeal(
  order: { chain: Bytes; poolId: Bytes; blockSequence: bigint; queueSequence: bigint; orderId: Bytes; satsAmount: bigint; requestCommitment: Bytes },
  payer: SecretKey,
): Bytes {
  const fields = concat(
    tag("ABSL-OACTION/1"),
    order.chain,
    order.poolId,
    u64(order.blockSequence),
    u64(order.queueSequence),
    order.orderId,
    u64(order.satsAmount),
    order.requestCommitment,
    u8(2),
    publicKey(payer),
  );
  if ([order.chain, order.poolId, order.orderId, order.requestCommitment].some(isZero) || order.blockSequence === 0n || order.queueSequence === 0n || order.satsAmount === 0n) {
    fail("an appeal names an order with an empty field");
  }
  return concat(fields, signDigest(payer, sha256(domain("ABSL/OACTION/1/sign"), fields)));
}

// ---- ABSL-EVIDENCE/1 --------------------------------------------------------------

/** The public record of a sealed statement: what was sealed, to whom, when. */
export function signEvidence(
  record: { chain: Bytes; poolId: Bytes; orderId: Bytes; round: number; statement: Bytes; sealed: Bytes; issuedAt: bigint },
  payer: SecretKey,
): Bytes {
  if (record.round < 1 || record.round > 4 || record.issuedAt === 0n) fail("evidence needs a round of 1 to 4 and a time");
  const unsigned = concat(
    tag("ABSL-EVIDENCE/1"),
    record.chain,
    record.poolId,
    record.orderId,
    u8(record.round),
    u8(2),
    publicKey(payer),
    sha256(record.statement),
    sha256(record.sealed),
    u64(record.issuedAt),
  );
  return concat(unsigned, signDigest(payer, sha256(domain("ABSL/EVIDENCE/1/sign"), unsigned)));
}

// ---- ABSL-JVOTE/1: a payer drawn as an outside judge ----------------------------------

export const Vote = { Refund: 1, NoRefund: 2 } as const;

export function signVote(
  vote: { chain: Bytes; poolId: Bytes; orderId: Bytes; round: number; outcome: number; reasonsCommitment: Bytes; issuedAt: bigint },
  judge: SecretKey,
): Bytes {
  if (![1, 2].includes(vote.outcome) || vote.round < 1 || vote.round > 4 || isZero(vote.reasonsCommitment) || vote.issuedAt === 0n) {
    fail("a vote is refund or no refund, in round 1 to 4, with its reasons committed");
  }
  const unsigned = concat(
    tag("ABSL-JVOTE/1"),
    vote.chain,
    vote.poolId,
    vote.orderId,
    u8(vote.round),
    publicKey(judge),
    u8(vote.outcome),
    vote.reasonsCommitment,
    u64(vote.issuedAt),
  );
  return concat(unsigned, signDigest(judge, sha256(domain("ABSL/JVOTE/1/sign"), unsigned)));
}

// ---- ABSL-PAYER/1 -------------------------------------------------------------------

export const PAYER_REGISTRATION_MAX_SECONDS = 90n * 24n * 60n * 60n;

export interface PayerRegistrationRequest {
  chain: Bytes;
  registrarKey: Bytes;
  identityCommitment: Bytes;
  /** All zero when the payer is not tied to a provider. */
  affiliatedProviderKey: Bytes;
  registeredAt: bigint;
  validUntil: bigint;
}

function payerRecord(request: PayerRegistrationRequest, payerKey: Bytes): Bytes {
  const { chain, registrarKey, identityCommitment, affiliatedProviderKey, registeredAt, validUntil } = request;
  if (
    isZero(chain) ||
    isZero(identityCommitment) ||
    !isXOnlyKey(registrarKey) ||
    equal(payerKey, registrarKey) ||
    equal(payerKey, affiliatedProviderKey) ||
    (!isZero(affiliatedProviderKey) && !isXOnlyKey(affiliatedProviderKey)) ||
    registeredAt === 0n ||
    validUntil <= registeredAt ||
    validUntil - registeredAt > PAYER_REGISTRATION_MAX_SECONDS
  ) {
    fail("a payer registration breaks the format rules");
  }
  return concat(tag("ABSL-PAYER/1"), chain, payerKey, registrarKey, identityCommitment, affiliatedProviderKey, u64(registeredAt), u64(validUntil));
}

/** The payer's half of its registration: the record and the payer's
 * signature. The registrar checks who the payer is and adds its own. */
export function signPayerRegistration(request: PayerRegistrationRequest, payer: SecretKey): Bytes {
  const record = payerRecord(request, publicKey(payer));
  return concat(record, signDigest(payer, sha256(domain("ABSL/PAYER/1/payer-sign"), record)));
}

/** The registrar's signature over the payer's half, giving the full record
 * the service takes at POST /v1/payers. */
export function countersignPayerRegistration(payerHalf: Bytes, registrar: SecretKey): Bytes {
  if (payerHalf.length !== 192 + 64) fail("the payer's half is 256 bytes");
  const record = payerHalf.slice(0, 192);
  requireSignature(record.slice(48, 80), sha256(domain("ABSL/PAYER/1/payer-sign"), record), payerHalf.slice(192), "payer registration");
  if (!equal(record.slice(80, 112), publicKey(registrar))) fail("this registration names another registrar");
  return concat(payerHalf, signDigest(registrar, sha256(domain("ABSL/PAYER/1/registrar-sign"), record, payerHalf.slice(192))));
}

export { u32 };
