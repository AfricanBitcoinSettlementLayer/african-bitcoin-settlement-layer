// The wallet's checks before it pays. Each throws with the reason when a
// check fails; a wallet that wants ABSL protection pays nothing then.

import { type Bytes, equal, fail } from "absl-verify/src/bytes.ts";
import {
  BlockDecision,
  type OrderIntent,
  type PoolBlock,
  type PoolRegistration,
  netBase,
} from "absl-verify/src/records.ts";

import { type Invoice, decodeInvoice } from "./bolt11.ts";
import type { FiatOffer, InvoiceBinding, Terms } from "./wallet.ts";

/** The accepted-order package: the pool is the one registered by the
 * sequencer the wallet trusts, its block accepted this order, and the
 * provider bound the invoice's Terms to that entry. */
export function verifyOrderPackage(
  registration: PoolRegistration,
  block: PoolBlock,
  intent: OrderIntent,
  terms: Terms,
  binding: InvoiceBinding,
  expectedSequencerKey: Bytes,
  expectedProviderKey: Bytes,
): void {
  if (
    !equal(registration.sequencerKey, expectedSequencerKey) ||
    !equal(block.sequencerKey, expectedSequencerKey) ||
    !equal(registration.providerKey, expectedProviderKey) ||
    !equal(binding.providerKey, expectedProviderKey) ||
    !equal(registration.chain, intent.chain) ||
    !equal(registration.chain, block.chain) ||
    !equal(registration.poolId, intent.poolId) ||
    !equal(registration.poolId, block.poolId) ||
    !equal(registration.poolId, terms.collateralSetHash) ||
    !equal(registration.collateralPolicyHash, terms.collateralPolicyHash) ||
    netBase(registration) !== block.netBaseSats ||
    registration.aggregateCapSats !== block.aggregateCapSats
  ) {
    fail("the package is not for this pool, sequencer or provider");
  }
  const entry = block.entries.find(
    (item) =>
      item.queueSequence === binding.queueSequence &&
      equal(item.orderId, binding.orderId) &&
      item.satsAmount === binding.satsAmount &&
      equal(item.requestCommitment, binding.requestCommitment) &&
      item.decision === BlockDecision.Accepted,
  );
  if (
    !entry ||
    !equal(binding.chain, block.chain) ||
    !equal(binding.poolId, block.poolId) ||
    !equal(binding.acceptedBlockHash, block.blockHash) ||
    binding.blockSequence !== block.sequence ||
    !equal(binding.orderId, intent.orderId) ||
    binding.satsAmount !== intent.satsAmount ||
    !equal(binding.requestCommitment, intent.requestCommitment) ||
    !equal(binding.termsDigest, terms.digest) ||
    block.committedAt < intent.issuedAt ||
    block.committedAt > intent.expiresAt ||
    !equal(terms.chain, intent.chain) ||
    !equal(terms.orderId, intent.orderId) ||
    terms.satsAmount !== intent.satsAmount ||
    !equal(terms.refundCommitment, intent.refundCommitment) ||
    !equal(binding.poolId, intent.poolId) ||
    !equal(terms.collateralSetHash, intent.poolId)
  ) {
    fail("the provider's binding does not tie the Terms to this accepted order");
  }
}

/** The invoice is the one the Terms name: same payment hash, amount, node
 * and times, on the network the wallet expects. */
export function verifyInvoice(text: string, terms: Terms, network: string, now: bigint): Invoice {
  const invoice = decodeInvoice(text);
  if (
    invoice.network !== network ||
    !equal(invoice.paymentHash, terms.invoicePaymentHash) ||
    invoice.amountSats !== terms.satsAmount ||
    !equal(invoice.payeeNodeId, terms.lnPayeeNodeId) ||
    invoice.createdAt !== terms.invoiceCreatedAt ||
    invoice.expiresAt !== terms.invoiceExpiry
  ) {
    fail("the invoice is not the one the Terms name");
  }
  if (now >= invoice.expiresAt) fail("the invoice has expired");
  return invoice;
}

/** Before countersigning the provider's offer: it is signed by the
 * provider, for exactly this order and invoice, to the recipient the
 * wallet asked for, and still open. */
export function verifyOfferBeforeAccepting(
  offer: FiatOffer,
  intent: OrderIntent,
  terms: Terms,
  binding: InvoiceBinding,
  expectedProviderKey: Bytes,
  expectedRecipientCommitment: Bytes,
  now: bigint,
): void {
  if (!equal(offer.providerKey, expectedProviderKey)) fail("the offer is from another provider");
  if (!equal(offer.recipientCommitment, expectedRecipientCommitment)) fail("the offer pays someone other than the recipient asked for");
  if (now < offer.issuedAt || now > offer.expiresAt) fail("the offer is not open at this time");
  if (
    !equal(offer.chain, intent.chain) ||
    !equal(offer.poolId, intent.poolId) ||
    !equal(offer.orderId, intent.orderId) ||
    offer.satsAmount !== intent.satsAmount ||
    !equal(offer.requestCommitment, intent.requestCommitment) ||
    !equal(offer.payerKey, intent.walletKey) ||
    !equal(offer.termsDigest, terms.digest) ||
    offer.deliveryWindowSeconds !== terms.windowSeconds ||
    !equal(offer.chain, binding.chain) ||
    !equal(offer.poolId, binding.poolId) ||
    !equal(offer.orderId, binding.orderId) ||
    offer.satsAmount !== binding.satsAmount ||
    !equal(offer.requestCommitment, binding.requestCommitment) ||
    !equal(offer.termsDigest, binding.termsDigest) ||
    !equal(offer.providerKey, binding.providerKey)
  ) {
    fail("the offer is not for this order and invoice");
  }
}
