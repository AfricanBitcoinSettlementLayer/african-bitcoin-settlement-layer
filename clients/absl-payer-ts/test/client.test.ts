// The client's calls, against a stand-in service that answers from the
// payer vector: the right paths, bodies and headers, and the checks run.

import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { ascii, hex, unhex } from "absl-verify/src/bytes.ts";
import { decodeOrderIntent, decodePoolRegistration } from "absl-verify/src/records.ts";

import { Endpoint, type Fetch, PayerClient, railId, recipientCommitment } from "../src/index.ts";

const v = JSON.parse(readFileSync(new URL("../../../spec/vectors/payer-v1/one-order.json", import.meta.url), "utf8"));
const registration = decodePoolRegistration(unhex(v.pool_registration_hex));
const intent = decodeOrderIntent(unhex(v.order_intent.signed_hex));
const orderPath = `/v1/pools/${hex(intent.poolId)}/orders/${hex(intent.orderId)}`;
const recipient = recipientCommitment(railId(v.offer.rail), unhex(v.offer.recipient_salt), ascii(v.offer.recipient));

function standIn() {
  const calls: { method: string; path: string; body: any; headers: Record<string, string> }[] = [];
  const fetcher: Fetch = async (url, init) => {
    const path = url.replace("http://service", "");
    const body = init.body ? JSON.parse(init.body) : undefined;
    calls.push({ method: init.method, path, body, headers: init.headers });
    const answer = (status: number, value: unknown) => ({ status, text: async () => JSON.stringify(value) });
    if (path === `${orderPath}/block`) return answer(200, { status: "accepted", block_hex: v.pool_block_hex });
    if (path === `${orderPath}/relay`) {
      return answer(200, {
        intent_hex: v.order_intent.signed_hex,
        signed_pool_registration_hex: v.pool_registration_hex,
        signed_pool_block_hex: v.pool_block_hex,
        package: v.package,
      });
    }
    if (init.method === "POST") return answer(path === "/v1/intents" ? 202 : 201, { ok: true });
    return answer(404, null);
  };
  return { calls, endpoint: new Endpoint("http://service", fetcher) };
}

test("a payer's order from request to appeal, against a stand-in service", async () => {
  const { calls, endpoint } = standIn();
  let now = BigInt(v.offer.accepted_at);
  const client = new PayerClient(endpoint, unhex(v.secrets.payer), { sequencerKey: registration.sequencerKey, providerKey: registration.providerKey, network: "signet" }, () => now);
  await client.submit(intent);
  const placed = await client.waitForBlock(intent, 5, 0);
  assert.equal(placed?.queueSequence, 1n);
  const order = await client.checkPackage(intent, recipient);
  assert.ok(calls.some((call) => call.path.endsWith("/relay") && call.headers["x-absl-relay-access"]?.length === 368));
  const accepted = await client.acceptOffer(order);
  assert.equal(hex(accepted), v.offer.accepted_hex);
  const appeal = await client.appeal(order);
  assert.equal(hex(appeal), v.appeal_hex);
  await client.provePayment(order, unhex(v.package.payment_preimage));
  await assert.rejects(client.provePayment(order, new Uint8Array(32).fill(1)));
  await client.refundTo(intent, unhex(v.refund.salt), unhex(v.refund.script_pubkey));
  assert.deepEqual(
    calls.filter((call) => call.method === "POST").map((call) => call.path.replace(orderPath, "{order}")),
    ["/v1/intents", "{order}/offer-acceptance", "{order}/actions", "{order}/payment-proof", "{order}/refund-destination"],
  );
  // An offer whose time has passed is not accepted.
  now = order.offer.expiresAt + 1n;
  await assert.rejects(client.checkPackage(intent, recipient));
});

test("a package for another provider is refused before anything is signed", async () => {
  const { calls, endpoint } = standIn();
  const client = new PayerClient(endpoint, unhex(v.secrets.payer), { sequencerKey: registration.sequencerKey, providerKey: registration.sequencerKey, network: "signet" }, () => BigInt(v.offer.accepted_at));
  await assert.rejects(client.checkPackage(intent, recipient));
  assert.equal(calls.filter((call) => call.method === "POST").length, 0);
});
