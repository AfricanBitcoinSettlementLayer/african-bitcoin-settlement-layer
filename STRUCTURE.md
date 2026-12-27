# ABSL repository structure

**Updated:** 27 December 2026.

## Design choices

- **One source of protocol truth in Rust:** `crates/absl-protocol` owns every record's bytes, signatures and checks. Services do not re-encode records.
- **Rules apart from the outside world:** `crates/absl-engine` has capacity, stages, draws and the refund amount, with no network or database code.
- **The service at the edges:** SQLite, Bitcoin Core, TLS and HTTP live in `crates/absl-adapters` and `apps/`.
- **One sequencer, checked by others:** a single sequencer orders the record; the pool's key holders sign each block, and anyone can replay it with `abslctl check-pool` or the TypeScript checker.
- **A second reading of the specs:** the TypeScript packages in `clients/` are written from `spec/`, not from the Rust, and must reproduce `spec/vectors/` byte for byte.

## Directory tree

```text
.
├── README.md, STATUS.md, CODEBASE.md, STRUCTURE.md   Start here; STATUS.md is the newest
├── SECURITY.md, CONTRIBUTING.md, LICENSE
├── ABSL_PROJECT_OVERVIEW_DRAFT.md                   Earlier overview, kept for history
├── crates/
│   ├── absl-protocol/src/     Every signed record (one file per record) and key files
│   ├── absl-engine/src/       capacity.rs, committee.rs (stages, draws), ruling.rs, lifecycle.rs
│   ├── absl-adapters/src/
│   │   ├── sequencer.rs       The sequencer's ledger: pools, queue, blocks, events, judging, refunds
│   │   ├── sequencer/         Carry, cosign, evidence, exit, faults, fee bumps, heads, judging log,
│   │   │                      notes, payment proof, pool moves, rails, renewal, takeover, top-up
│   │   ├── bitcoin_script.rs, bitcoin_descriptor.rs   The collateral's Taproot script
│   │   ├── bitcoin_core.rs    Two Bitcoin Core nodes: checks, monitor, broadcast
│   │   ├── bitcoin_tx.rs, note_refund.rs              Transactions over the pool's notes
│   │   ├── bolt11.rs          Reads and checks Lightning invoices
│   │   ├── backup.rs          Backup and restore of the running ledger
│   │   └── transport.rs       One HTTP exchange, in the clear or over TLS
│   ├── absl-api/, absl-boards/                       Older, not in the order path
├── apps/
│   ├── absl-sequencerd/       The sequencer service, its routes, TLS and the standby
│   ├── abslctl/               Operator, provider, key holder and checker commands
│   ├── absl-providerd/, absl-boardd/                 Older, not in the order path
├── clients/
│   ├── absl-verify-ts/        Second record checker (TypeScript)
│   ├── absl-payer-ts/         Payer SDK (TypeScript)
│   └── absl-wallet-sdk/       Rust checks a wallet runs before paying
├── spec/
│   ├── ABSL_IMPLEMENTED_RULEBOOK.md                 Every rule the code enforces
│   ├── schemas/               The byte format of each record
│   └── vectors/               Test files every implementation must reproduce
├── docs/
│   ├── 01-what-is-absl.md, architecture-and-status.md, blocks/   Reader pages
│   ├── audit/                 The audit pack
│   ├── ABSL_SIGNET_LIVE_RUN.md, ABSL_LOCAL_BITCOIN_CORE.md        Running it on Signet
│   ├── ABSL_SEQUENCER_REFERENCE.md                  The service's settings and routes
│   └── ABSL_*.md              Engineering pages per block, and dated design notes
├── tests/, deploy/, scripts/  Placeholders
```

## What belongs where

| Change | Put it in |
|---|---|
| A record's bytes or checks | `absl-protocol`, its schema in `spec/schemas/`, its test file in `spec/vectors/`, and both TypeScript packages |
| Capacity, stages, draws or the refund amount | `absl-engine` |
| What the sequencer does over time | `absl-adapters/src/sequencer*` |
| A route | `apps/absl-sequencerd/src/lib.rs` |
| What a key holder, provider or checker checks or signs | `apps/abslctl/src/` |
| A rule | The code, then `spec/ABSL_IMPLEMENTED_RULEBOOK.md`, then `STATUS.md` |

## Rules for the repository

- No real keys, passphrases or databases in source control. Test keys are fixed and public by design.
- Every finished piece updates `STATUS.md` the same day.
- A passing test or Signet run is not an audit and does not allow real funds.
