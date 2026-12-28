# ABSL codebase

**Updated:** 27 December 2026. What each part of the code does today. How far each piece is proven is in [STATUS.md](STATUS.md); every rule the code enforces is in [spec/ABSL_IMPLEMENTED_RULEBOOK.md](spec/ABSL_IMPLEMENTED_RULEBOOK.md).

## The parts in use

| Part | What it does |
|---|---|
| `crates/absl-protocol` | Every signed record: its bytes, its signature and its checks. Order requests, pool registrations and blocks, key holders' seats and block signatures, order events, Terms, invoice bindings, fiat offers, payer registrations and blocks, provider rails, sealed evidence, votes and decisions, the judging log, signed heads, faults, handovers, takeovers, and locked key files. |
| `crates/absl-engine` | Rules with no network or database: capacity, stages and judge draws, and the refund amount (always the whole order). |
| `crates/absl-adapters` | The sequencer's SQLite ledger and everything it does over time (`sequencer.rs`, `sequencer/`): blocks, events, notes, refunds signed in advance, judging, refunds, top-ups, renewals, exits, moves, heads, faults, takeovers. Also the collateral script and descriptor, the two-node Bitcoin Core client and monitor, the BOLT11 invoice reader, backups, and the HTTP and TLS client. |
| `apps/absl-sequencerd` | The sequencer service: its HTTP routes, one-minute block timer, Bitcoin timer, TLS and request limits, and the standby that can carry a pool on. |
| `apps/abslctl` | Commands: open a pool, check a pool's record (`check-pool`), back up and restore, key holders' block signing, seats, head witnessing and watches, fault proofs, handovers, and key files; for providers, admission, rails, pool entries, refunds signed in advance, packages, "paid" reports, statements, renewals, top-ups, leaving and releases ([provider guide](docs/provider-first-pool.md)). |
| `clients/absl-verify-ts` | A second record checker in TypeScript, written from the specs and sharing no code with the Rust. |
| `clients/absl-payer-ts` | A payer SDK in TypeScript: sign, check and seal everything a payer's wallet does for an order. |
| `clients/absl-wallet-sdk` | Rust checks a wallet runs on an order package and a fiat offer before paying. |

## Older parts, not in the order path

- `apps/absl-providerd` and `crates/absl-api`: an earlier provider service and its request models. Its own order route (`POST /v1/orders`) is off unless an operator turns it on; orders go through the sequencer.
- `crates/absl-boards`, `apps/absl-boardd`: early scaffolding for a board of validators, replaced by the single sequencer and its key holders.
- The provider-local ledger (`crates/absl-adapters/src/storage.rs`) and its records (`exposure`, `reservation_record`, `receipts`), from before the shared sequencer.

They are kept so their tests still run; nothing new is built on them.

## Not built yet

- **Lightning.** Invoices are read and checked, and a payment is proven by its preimage, but no Lightning node is connected. Planned: each provider gives an LNURL-pay link with LUD-21 verify.
- **A command for moving up a stage**, and **checking commands for key holders on refunds and moves** ([provider guide](docs/provider-first-pool.md)).

## Tests

```bash
cargo test --workspace                       # Rust, with stand-in Bitcoin nodes
cd clients/absl-verify-ts && npm test        # the second checker
cd clients/absl-payer-ts && npm test         # the payer SDK
```

Test files every implementation must reproduce are in [`spec/vectors/`](spec/vectors/README.md). The end-to-end run against real Bitcoin Core nodes is [`docs/ABSL_SIGNET_LIVE_RUN.md`](docs/ABSL_SIGNET_LIVE_RUN.md).
