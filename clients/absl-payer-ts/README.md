# absl-payer (TypeScript)

A payer SDK for ABSL: what a wallet needs to place an order with a pool,
check everything before it pays, and act if the fiat does not arrive.

It signs, checks and seals. It does not keep keys, pay Lightning invoices
or pick a provider; the wallet does those.

## What it does

| Step | Function |
| --- | --- |
| Register (the registrar countersigns) | `signPayerRegistration`, `countersignPayerRegistration`, `client.register` |
| Commit to the refund address | `refundCommitment` |
| Sign and send the order | `signOrderIntent`, `client.submit`, `client.waitForBlock` |
| Read the provider's package and check it all | `client.checkPackage`: `verifyOrderPackage`, `verifyInvoice`, `verifyOfferBeforeAccepting` |
| Accept the fiat offer, then pay | `client.acceptOffer` |
| Appeal, to the service or to a key holder | `signAppeal`, `client.appeal` |
| Prove the invoice was paid | `client.provePayment` (the preimage) |
| File a statement sealed to the judges | `sealStatement`, `signEvidence`, `client.fileStatement` |
| Name the refund address | `client.refundTo` |
| Vote, when drawn as an outside judge | `signVote`, `openStatement`, `client.vote` |

`checkPackage` refuses, and nothing is signed, when the pool is not the one
the trusted sequencer registered, the block did not accept this order, the
provider's binding does not tie the Terms to it, the invoice is not the one
the Terms name, or the offer pays someone other than the recipient asked for.

Before `acceptOffer`, the wallet must show the person paying the amount,
currency, rail and recipient.

## Use

Node 22.6 or later. It uses the record code of `../absl-verify-ts`, so
install both:

```sh
cd ../absl-verify-ts && npm install
cd ../absl-payer-ts && npm install
npm test
```

```ts
import { Endpoint, PayerClient, signOrderIntent, refundCommitment } from "absl-payer";

const client = new PayerClient("https://service.example", payerSecret, {
  sequencerKey, providerKey, network: "signet",
});
await client.submit(intent);
await client.waitForBlock(intent);
const order = await client.checkPackage(intent, recipientCommitment);
await client.acceptOffer(order);
// pay order.invoiceText with the wallet's Lightning node, keep the preimage
```

## Tests

- `spec/vectors/payer-v1/one-order.json`, made by the Rust code from fixed
  test keys: every record this SDK signs or seals comes out byte for byte
  the same (order request, relay header, payer registration, offer
  acceptance, appeal, vote, sealed statement and its evidence record), and
  each judge opens the seal. The Rust test checks the file is current.
- Changed invoices, other providers, sequencers, recipients and networks,
  and expired offers are refused.
- The client against a stand-in service: the right calls in order, and
  nothing posted when a check fails.

Not tested yet: the client against a running service. That comes with the
Lightning work, when a real wallet pays a real invoice.
