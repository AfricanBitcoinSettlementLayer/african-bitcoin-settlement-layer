# absl-verify (TypeScript)

A second, separate implementation of the ABSL checker. It is written from the
record specs in `spec/schemas/`, not translated from the Rust code, and it
shares no code with it. Its only libraries are `@noble/curves` (BIP340
signatures) and `@noble/hashes` (SHA-256).

It is a second implementation by the same project, not an outside audit. Its
value is that two separate readings of the specs must agree byte for byte:
where they don't, either a spec is unclear or one of them is wrong.

## What it checks

- **Every signed record**: pool registration, order intent, pool block, order
  event, ledger head, fault, handover, takeover, evidence, statement delay,
  provider rails, committee seat, judge vote, judge decision, key holder block
  signature, and judging log entries. Each is decoded at its exact length,
  held to its format rules and its signature verified.
- **A whole pool**, read from the service and trusting only the sequencer's
  public key, like `abslctl check-pool`: the registration, the seats, the
  takeover confirmations, the block chain and its key holder signatures, the
  order event chain and what the key holders pinned of it, the judging log
  and what they pinned of it, every decision against its votes, every outside
  judge draw repeated from the published list, full refunds only, and the
  signed head.

It does not check anything on Bitcoin. For the collateral and refund
transactions, use `abslctl check-pool --node-rpc`.

## Use

Node 22.6 or later.

```sh
npm install
npm test
npm run check-pool -- http://127.0.0.1:8080 <pool-id> <sequencer-key>
npm run record -- <hex of any signed record>
```

As a library:

```ts
import { checkPool, httpSource, decodeLedgerHead } from "absl-verify";
const report = await checkPool(httpSource("https://service.example"), poolId, sequencerKey);
```

## Tests

- `spec/vectors/core-records-v1` and `spec/vectors/judging-log-v1`: every
  record decodes, verifies and links as the Rust tests say; a changed byte is
  refused; a judging log with an entry taken out no longer chains.
- `spec/vectors/judge-vote-v1`: the decision commits to its votes.
- The Rust checker's recorded service answers
  (`apps/abslctl/tests/fixtures/`): the honest record passes; a different
  sequencer key, a dropped event and a changed block byte are refused.

Those recordings were made before the judging log existed, so the judging log
replay is covered by the vector tests, not yet by a recorded pool.
