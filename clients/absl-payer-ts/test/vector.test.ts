// The payer vector made by the Rust code: everything this SDK signs must
// come out byte for byte the same, and everything it checks must pass.

import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { ascii, equal, hex, unhex } from "absl-verify/src/bytes.ts";
import { decodeOrderIntent, decodePoolBlock, decodePoolRegistration } from "absl-verify/src/records.ts";
import { decodeEvidence } from "absl-verify/src/records.ts";
import { decodeVote } from "absl-verify/src/judging.ts";

import {
  Vote,
  acceptOffer,
  countersignPayerRegistration,
  decodeFiatOffer,
  decodeInvoice,
  decodeInvoiceBinding,
  decodeTerms,
  openStatement,
  preimageMatches,
  publicKey,
  railId,
  recipientCommitment,
  refundCommitment,
  sealContext,
  sealRecipients,
  sealStatement,
  signAppeal,
  signEvidence,
  signOrderIntent,
  signPayerRegistration,
  signRelayAccess,
  signVote,
  verifyInvoice,
  verifyOfferBeforeAccepting,
  verifyOrderPackage,
} from "../src/index.ts";

const v = JSON.parse(readFileSync(new URL("../../../spec/vectors/payer-v1/one-order.json", import.meta.url), "utf8"));
const secret = (name: string) => unhex(v.secrets[name]);
const payer = secret("payer");
const chain = unhex(v.chain_genesis_hash);
const registration = decodePoolRegistration(unhex(v.pool_registration_hex));
const block = decodePoolBlock(unhex(v.pool_block_hex));
const intent = decodeOrderIntent(unhex(v.order_intent.signed_hex));
const terms = decodeTerms(unhex(v.package.terms_hex));
const binding = decodeInvoiceBinding(unhex(v.package.signed_invoice_binding_hex));
const offer = decodeFiatOffer(unhex(v.package.signed_fiat_offer_hex));
const recipient = recipientCommitment(railId(v.offer.rail), unhex(v.offer.recipient_salt), ascii(v.offer.recipient));
const sameHex = (made: Uint8Array, expected: string) => assert.equal(hex(made), expected);

test("the refund commitment and the order request come out the same", () => {
  sameHex(refundCommitment(chain, unhex(v.refund.salt), unhex(v.refund.script_pubkey)), v.refund.commitment);
  const signed = signOrderIntent(
    {
      chain,
      poolId: registration.poolId,
      orderId: unhex(v.order_intent.order_id),
      satsAmount: BigInt(v.order_intent.sats_amount),
      refundCommitment: unhex(v.refund.commitment),
      walletNonce: unhex(v.order_intent.wallet_nonce),
      issuedAt: BigInt(v.order_intent.issued_at),
      expiresAt: BigInt(v.order_intent.expires_at),
    },
    payer,
  );
  sameHex(signed.bytes, v.order_intent.signed_hex);
  sameHex(signed.requestCommitment, v.order_intent.request_commitment);
});

test("the relay header comes out the same", () => {
  sameHex(signRelayAccess(registration.poolId, intent.orderId, BigInt(v.relay_access.issued_at), payer), v.relay_access.signed_hex);
});

test("the payer's registration: its half and the registrar's signature come out the same", () => {
  const half = signPayerRegistration(
    {
      chain,
      registrarKey: registration.sequencerKey,
      identityCommitment: unhex(v.payer_registration.identity_commitment),
      affiliatedProviderKey: new Uint8Array(32),
      registeredAt: BigInt(v.payer_registration.registered_at),
      validUntil: BigInt(v.payer_registration.valid_until),
    },
    payer,
  );
  sameHex(countersignPayerRegistration(half, secret("sequencer")), v.payer_registration.signed_hex);
  assert.throws(() => countersignPayerRegistration(half, secret("provider")));
});

test("the package passes every check before paying", () => {
  verifyOrderPackage(registration, block, intent, terms, binding, registration.sequencerKey, registration.providerKey);
  const invoice = verifyInvoice(v.package.invoice_bolt11, terms, "signet", terms.invoiceCreatedAt + 10n);
  assert.equal(invoice.amountSats, intent.satsAmount);
  assert.ok(preimageMatches(unhex(v.package.payment_preimage), invoice.paymentHash));
  verifyOfferBeforeAccepting(offer, intent, terms, binding, registration.providerKey, recipient, BigInt(v.offer.accepted_at));
});

test("a package for another sequencer, provider, recipient or network is refused", () => {
  const other = publicKey(secret("lightning_node"));
  assert.throws(() => verifyOrderPackage(registration, block, intent, terms, binding, other, registration.providerKey));
  assert.throws(() => verifyOrderPackage(registration, block, intent, terms, binding, registration.sequencerKey, other));
  assert.throws(() => verifyOfferBeforeAccepting(offer, intent, terms, binding, registration.providerKey, other, BigInt(v.offer.accepted_at)));
  assert.throws(() => verifyInvoice(v.package.invoice_bolt11, terms, "mainnet", terms.invoiceCreatedAt + 10n));
  assert.throws(() => verifyInvoice(v.package.invoice_bolt11, terms, "signet", terms.invoiceExpiry));
});

test("a changed invoice is refused", () => {
  const text: string = v.package.invoice_bolt11;
  const at = text.length - 20;
  const changed = text.slice(0, at) + (text[at] === "q" ? "p" : "q") + text.slice(at + 1);
  assert.throws(() => decodeInvoice(changed));
});

test("the offer acceptance, the appeal and the vote come out the same", () => {
  sameHex(acceptOffer(offer, payer, BigInt(v.offer.accepted_at)), v.offer.accepted_hex);
  assert.throws(() => acceptOffer(offer, payer, offer.expiresAt + 1n));
  sameHex(
    signAppeal(
      {
        chain,
        poolId: registration.poolId,
        blockSequence: block.sequence,
        queueSequence: binding.queueSequence,
        orderId: intent.orderId,
        satsAmount: intent.satsAmount,
        requestCommitment: intent.requestCommitment,
      },
      payer,
    ),
    v.appeal_hex,
  );
  const judge = unhex(v.secrets.judges[0]);
  const vote = signVote(
    { chain, poolId: registration.poolId, orderId: intent.orderId, round: 1, outcome: Vote.Refund, reasonsCommitment: unhex(v.vote.reasons_commitment), issuedAt: BigInt(v.vote.issued_at) },
    judge,
  );
  sameHex(vote, v.vote.signed_hex);
  decodeVote(vote);
});

test("the sealed statement and its evidence record come out the same, and each judge can open it", () => {
  const statement = ascii(v.evidence.statement);
  const judges = v.evidence.judges.map(unhex);
  const context = sealContext(registration.poolId, intent.orderId, 1, 2);
  const sealed = sealStatement(statement, judges, context, {
    oneTimeKey: secret("seal_one_time_key"),
    contentKey: unhex(v.evidence.content_key),
    nonce: unhex(v.evidence.nonce),
  });
  sameHex(sealed, v.evidence.sealed_hex);
  const record = signEvidence(
    { chain, poolId: registration.poolId, orderId: intent.orderId, round: 1, statement, sealed, issuedAt: BigInt(v.evidence.issued_at) },
    payer,
  );
  sameHex(record, v.evidence.signed_hex);
  decodeEvidence(record);
  assert.equal(sealRecipients(sealed).length, 3);
  for (const judge of v.secrets.judges) assert.ok(equal(openStatement(sealed, context, unhex(judge)), statement));
  // Not for anyone else, not under another context, not with a byte changed.
  assert.throws(() => openStatement(sealed, context, payer));
  assert.throws(() => openStatement(sealed, sealContext(registration.poolId, intent.orderId, 2, 2), unhex(v.secrets.judges[0])));
  const changed = sealed.slice();
  changed[changed.length - 3]! ^= 1;
  assert.throws(() => openStatement(changed, context, unhex(v.secrets.judges[0])));
});

test("a fresh seal with random keys opens too", () => {
  const judges = v.evidence.judges.map(unhex);
  const context = sealContext(registration.poolId, intent.orderId, 1, 2);
  const sealed = sealStatement(ascii("hello judges"), judges, context);
  assert.equal(new TextDecoder().decode(openStatement(sealed, context, unhex(v.secrets.judges[2]))), "hello judges");
});
