// A payer's wallet talking to an ABSL service and, when the service does
// not record something, to the pool's key holders.

import { type Bytes, equal, fail, hex, unhex } from "absl-verify/src/bytes.ts";
import {
  type OrderIntent,
  type PoolBlock,
  type PoolRegistration,
  decodeOrderIntent,
  decodePoolBlock,
  decodePoolRegistration,
} from "absl-verify/src/records.ts";

import { type Invoice, preimageMatches } from "./bolt11.ts";
import { verifyInvoice, verifyOfferBeforeAccepting, verifyOrderPackage } from "./checks.ts";
import { sealContext, sealStatement } from "./seal.ts";
import { type SecretKey, publicKey } from "./sign.ts";
import {
  RELAY_ACCESS_HEADER,
  type FiatOffer,
  type InvoiceBinding,
  type Terms,
  acceptOffer,
  decodeFiatOffer,
  decodeInvoiceBinding,
  decodeTerms,
  signAppeal,
  signEvidence,
  signRelayAccess,
  signVote,
} from "./wallet.ts";

export interface Answer {
  status: number;
  body: any;
}

export type Fetch = (url: string, init: { method: string; headers: Record<string, string>; body?: string }) => Promise<{ status: number; text(): Promise<string> }>;

/** One HTTP endpoint: the service or a key holder. */
export class Endpoint {
  readonly base: string;
  private readonly fetcher: Fetch;
  constructor(base: string, fetcher: Fetch = fetch as unknown as Fetch) {
    this.base = base.startsWith("http") ? base.replace(/\/$/, "") : `http://${base}`;
    this.fetcher = fetcher;
  }

  async call(method: string, path: string, body?: unknown, headers: Record<string, string> = {}): Promise<Answer> {
    const answer = await this.fetcher(this.base + path, {
      method,
      headers: body === undefined ? headers : { "content-type": "application/json", ...headers },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await answer.text();
    return { status: answer.status, body: text ? JSON.parse(text) : null };
  }

  async expect(method: string, path: string, wanted: number[], body?: unknown, headers?: Record<string, string>): Promise<any> {
    const answer = await this.call(method, path, body, headers);
    if (!wanted.includes(answer.status)) fail(`${method} ${path} answered ${answer.status}: ${JSON.stringify(answer.body)}`);
    return answer.body;
  }
}

/** What the wallet knows before it asks for anything: whom it trusts. */
export interface Trust {
  /** The sequencer's key, from somewhere other than the service. */
  sequencerKey: Bytes;
  /** The provider the payer chose. */
  providerKey: Bytes;
  /** "signet", "mainnet", ... */
  network: string;
}

/** Everything the wallet has checked about an accepted order before paying. */
export interface CheckedOrder {
  intent: OrderIntent;
  registration: PoolRegistration;
  block: PoolBlock;
  queueSequence: bigint;
  terms: Terms;
  binding: InvoiceBinding;
  offer: FiatOffer;
  invoice: Invoice;
  invoiceText: string;
}

export class PayerClient {
  readonly service: Endpoint;
  readonly payer: SecretKey;
  readonly trust: Trust;
  private readonly now: () => bigint;

  constructor(service: Endpoint | string, payer: SecretKey, trust: Trust, now: () => bigint = () => BigInt(Math.floor(Date.now() / 1000))) {
    this.service = typeof service === "string" ? new Endpoint(service) : service;
    this.payer = payer;
    this.trust = trust;
    this.now = now;
  }

  get payerKey(): Bytes {
    return publicKey(this.payer);
  }

  private orderPath(intent: OrderIntent): string {
    return `/v1/pools/${hex(intent.poolId)}/orders/${hex(intent.orderId)}`;
  }

  // ---- Registration ----------------------------------------------------------

  /** Hand in a registration the registrar has countersigned. */
  async register(signedRegistration: Bytes): Promise<void> {
    await this.service.expect("POST", "/v1/payers", [201, 200], { record_hex: hex(signedRegistration) });
  }

  async standing(): Promise<string> {
    const body = await this.service.expect("GET", `/v1/payers/${hex(this.payerKey)}`, [200]);
    return body.standing;
  }

  // ---- The order -----------------------------------------------------------------

  /** Queue a signed order request. */
  async submit(intent: OrderIntent): Promise<void> {
    if (!equal(intent.walletKey, this.payerKey)) fail("the order is signed by another key");
    await this.service.expect("POST", "/v1/intents", [202], { record_hex: hex(intent.bytes) });
  }

  /** Wait until the order is in a block, and read the block. `null` when
   * the block rejected it. */
  async waitForBlock(intent: OrderIntent, seconds = 120, poll = 3): Promise<{ block: PoolBlock; queueSequence: bigint } | null> {
    const until = Date.now() + seconds * 1000;
    while (Date.now() < until) {
      const answer = await this.service.call("GET", `${this.orderPath(intent)}/block`);
      if (answer.status === 200 && answer.body.status !== "queued" && answer.body.status !== "unknown") {
        if (answer.body.status !== "accepted") return null;
        const block = decodePoolBlock(unhex(answer.body.block_hex));
        if (!equal(block.sequencerKey, this.trust.sequencerKey)) fail("the block is signed by another sequencer key");
        const entry = block.entries.find((item) => equal(item.requestCommitment, intent.requestCommitment)) ?? fail("the block does not name this order");
        return { block, queueSequence: entry.queueSequence };
      }
      await new Promise((done) => setTimeout(done, poll * 1000));
    }
    fail("the order was not put in a block in time");
  }

  /** Read the order's private relay. */
  async relay(intent: OrderIntent): Promise<any> {
    const access = signRelayAccess(intent.poolId, intent.orderId, this.now(), this.payer);
    return this.service.expect("GET", `${this.orderPath(intent)}/relay`, [200], undefined, { [RELAY_ACCESS_HEADER]: hex(access) });
  }

  /** Read the provider's package from the relay and run every check before
   * paying. `recipientCommitment` is the commitment to the person the payer
   * asked the fiat to go to. Throws with the reason when anything is wrong. */
  async checkPackage(intent: OrderIntent, recipientCommitment: Bytes): Promise<CheckedOrder> {
    const relayed = await this.relay(intent);
    if (!relayed.package) fail("the provider has not sent its package yet");
    const registration = decodePoolRegistration(unhex(relayed.signed_pool_registration_hex));
    const block = decodePoolBlock(unhex(relayed.signed_pool_block_hex));
    const relayedIntent = decodeOrderIntent(unhex(relayed.intent_hex));
    if (!equal(relayedIntent.bytes, intent.bytes)) fail("the relay holds another order request than the one signed");
    const terms = decodeTerms(unhex(relayed.package.terms_hex));
    const binding = decodeInvoiceBinding(unhex(relayed.package.signed_invoice_binding_hex));
    const offer = decodeFiatOffer(unhex(relayed.package.signed_fiat_offer_hex));
    const now = this.now();
    verifyOrderPackage(registration, block, intent, terms, binding, this.trust.sequencerKey, this.trust.providerKey);
    const invoice = verifyInvoice(relayed.package.invoice_bolt11, terms, this.trust.network, now);
    verifyOfferBeforeAccepting(offer, intent, terms, binding, this.trust.providerKey, recipientCommitment, now);
    return { intent, registration, block, queueSequence: binding.queueSequence, terms, binding, offer, invoice, invoiceText: relayed.package.invoice_bolt11 };
  }

  /** Countersign the offer. After this the provider has a signed promise to
   * deliver, and the wallet may pay the invoice. */
  async acceptOffer(order: CheckedOrder): Promise<Bytes> {
    const accepted = acceptOffer(order.offer, this.payer, this.now());
    await this.service.expect("POST", `${this.orderPath(order.intent)}/offer-acceptance`, [201, 200], { record_hex: hex(accepted) });
    return accepted;
  }

  // ---- When the fiat does not arrive ---------------------------------------------

  /** Appeal. With `keyHolder`, the appeal also goes to a key holder, which
   * hands it on and signs no block that leaves it out. */
  async appeal(order: CheckedOrder, keyHolder?: Endpoint): Promise<Bytes> {
    const appeal = signAppeal(
      {
        chain: order.intent.chain,
        poolId: order.intent.poolId,
        blockSequence: order.block.sequence,
        queueSequence: order.queueSequence,
        orderId: order.intent.orderId,
        satsAmount: order.intent.satsAmount,
        requestCommitment: order.intent.requestCommitment,
      },
      this.payer,
    );
    const body = { record_hex: hex(appeal) };
    if (keyHolder) await keyHolder.expect("POST", "/v1/appeals", [202, 200], body);
    else await this.service.expect("POST", `${this.orderPath(order.intent)}/actions`, [201, 200], body);
    return appeal;
  }

  /** Show that the invoice was paid: its preimage, which only the payee's
   * node knew and the payer's wallet got when it paid. */
  async provePayment(order: CheckedOrder, preimage: Bytes): Promise<void> {
    if (!preimageMatches(preimage, order.invoice.paymentHash)) fail("this preimage is not the invoice's");
    await this.service.expect("POST", `${this.orderPath(order.intent)}/payment-proof`, [201, 200], { preimage_hex: hex(preimage) });
  }

  /** The judges of a round and the rest of the case, as the service shows it. */
  async judging(intent: OrderIntent): Promise<any> {
    return this.service.expect("GET", `${this.orderPath(intent)}/judging`, [200]);
  }

  /** Seal a statement to the round's judges and file it. */
  async fileStatement(order: CheckedOrder, round: number, statement: Bytes): Promise<void> {
    const judging = await this.judging(order.intent);
    const judges: Bytes[] = (judging.judges ?? []).map((judge: any) => unhex(judge.judge_key));
    if (judges.length === 0) fail("no judges are drawn for this round yet");
    const sealed = sealStatement(statement, judges, sealContext(order.intent.poolId, order.intent.orderId, round, 2));
    const record = signEvidence(
      { chain: order.intent.chain, poolId: order.intent.poolId, orderId: order.intent.orderId, round, statement, sealed, issuedAt: this.now() },
      this.payer,
    );
    await this.service.expect("POST", `${this.orderPath(order.intent)}/evidence`, [201], { record_hex: hex(record), bundle_hex: hex(sealed) });
  }

  /** Name the refund address: the salt and script the order request
   * committed to. */
  async refundTo(intent: OrderIntent, salt: Bytes, scriptPubkey: Bytes): Promise<void> {
    await this.service.expect("POST", `${this.orderPath(intent)}/refund-destination`, [201, 200], {
      intent_hex: hex(intent.bytes),
      salt_hex: hex(salt),
      script_pubkey_hex: hex(scriptPubkey),
    });
  }

  /** The refund, once judged and put out. `null` until then. */
  async refund(intent: OrderIntent): Promise<any | null> {
    const answer = await this.service.call("GET", `${this.orderPath(intent)}/refund`);
    return answer.status === 200 ? answer.body : null;
  }

  // ---- When the payer is drawn as an outside judge --------------------------------

  async vote(
    order: { chain: Bytes; poolId: Bytes; orderId: Bytes },
    round: number,
    outcome: number,
    reasonsCommitment: Bytes,
    keyHolder?: Endpoint,
  ): Promise<Bytes> {
    const vote = signVote({ ...order, round, outcome, reasonsCommitment, issuedAt: this.now() }, this.payer);
    const body = { record_hex: hex(vote) };
    if (keyHolder) await keyHolder.expect("POST", "/v1/votes", [202, 200], body);
    else await this.service.expect("POST", `/v1/pools/${hex(order.poolId)}/orders/${hex(order.orderId)}/judging/votes`, [202], body);
    return vote;
  }
}
