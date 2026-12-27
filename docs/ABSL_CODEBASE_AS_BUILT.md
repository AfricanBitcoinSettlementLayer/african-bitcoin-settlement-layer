# ABSL as built: what tests cover what

**Updated:** 27 December 2026. For what each part of the code does, see [`CODEBASE.md`](../CODEBASE.md); for how far each piece is proven, [`STATUS.md`](../STATUS.md). This page maps the tests, so a reviewer can find where a rule is exercised.

## Rust

| Area | Tests |
|---|---|
| Every record's bytes, signature and tampering | `crates/absl-protocol/tests/*_v1.rs`, `terms_v2.rs`, `block1_conformance.rs`, `keyfile_v1.rs` |
| Test files kept current | `crates/absl-protocol/tests/core_records_vector.rs`, `judging_log_vector.rs`; `crates/absl-adapters/tests/payer_vector.rs` |
| Capacity, stages, draws | `crates/absl-engine/tests/capacity_and_reservations.rs`, `pool_batches.rs`, `committee_stages.rs`, `lifecycle.rs` |
| Script, transactions, notes, two-node checks | `crates/absl-adapters/tests/block7_*.rs`, `note_refund.rs`, `committee_pool_opening.rs` |
| Invoices | `crates/absl-adapters/tests/bolt11.rs`, against invoices from the BOLT11 specification |
| Orders, blocks, events, judging, refunds, top-ups, renewals, exits, moves, heads, faults, takeovers, backups | The unit tests in `crates/absl-adapters/src/sequencer.rs`, `sequencer/*.rs` and `backup.rs`, and `tests/sequencer_signed_intents.rs` |
| Routes over HTTP | `apps/absl-sequencerd/tests/relay_http.rs` and the unit tests in `apps/absl-sequencerd/src/` |
| Key holders' checks | Unit tests in `apps/abslctl/src/blockvotes.rs`, `judgelist.rs`, `blocksign.rs` |
| The record checker | `apps/abslctl/tests/check_pool.rs` (recorded pools at stages 1 and 2, and tampered copies), `check_recorded_judging.rs` (a stage-3 pool with its judging log) |
| Wallet checks before paying | `clients/absl-wallet-sdk/tests/` |
| Older parts | `crates/absl-adapters/tests/sqlite_reservations.rs`, `apps/absl-providerd/tests/open_ledger_flow.rs` |

Run them all with `cargo test --workspace`. They use fixed test keys and stand-in Bitcoin nodes.

## TypeScript

| Package | Tests |
|---|---|
| `clients/absl-verify-ts` | Reads the Rust test files and recorded pools, and refuses tampered ones |
| `clients/absl-payer-ts` | Reproduces `spec/vectors/payer-v1` byte for byte; checks against a stand-in service |

## End to end

The Signet run, [`ABSL_SIGNET_LIVE_RUN.md`](ABSL_SIGNET_LIVE_RUN.md), against two real Bitcoin Core nodes, at stages 1 and 3. Each run saves its pool record, which can become a test file.

## Not covered by any test

Lightning against a real node; nodes, key holders or judges run by different people; the payer SDK against a running service.
