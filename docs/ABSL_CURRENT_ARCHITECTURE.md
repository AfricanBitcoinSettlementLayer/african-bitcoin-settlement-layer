# ABSL architecture: engineering view

**Updated:** 27 December 2026. The reader version is [`architecture-and-status.md`](architecture-and-status.md). What is proven where is in [`STATUS.md`](../STATUS.md).

## Programs

| Program | Runs | Holds |
|---|---|---|
| `absl-sequencerd` | One per active sequencer, and one per standby | Its sequencer key file; the SQLite ledger; cookies for two Bitcoin Core nodes |
| `abslctl sign-blocks` | One per key holder per pool, with `--listen` for orders, appeals, votes and payers sent to it | The key holder's committee key file; its own state of what it pinned |
| `abslctl witness-head`, `keyholder-watch` | Per key holder, on a timer | Its operator key; the last head it countersigned |
| `abslctl` provider commands | When the provider acts: admission, rails, `pool-entry`, `presign-refund`, `send-package`, `report-paid`, `file-statement`, `renew`, `top-up`, `leave`, `release`, `move-up`, `move-finish`; for key holders `sign-refund`, `sign-release`, `sign-move` | The provider's key file and the pool's entry file |
| `abslctl check-pool` | Anyone, any time | Nothing secret; optionally a Bitcoin node of its own |
| Payer software | The payer's wallet, for example on the payer SDK | The payer's key |

Every changing request to the service is a record signed by the party it speaks for. Private reads (the relay, a standby's copy) need the reader's signature. The service answers only over TLS when it listens beyond its machine, with a request limit per client address.

## Timers in the service

- **Every minute:** for each pool, a block proposal from the queue. For a pool with key holders, it counts once enough of them have signed it. Releases of unappealed orders, judging deadlines, redraws.
- **Every Bitcoin check:** both nodes read; collateral, refunds and other transactions in flight checked; reorgs noticed; stuck transactions replaced after an hour.
- **Daily:** a renewal reminder for each pool that is due.

`GET /v1/sequencer` shows both timers, so `abslctl watch` can raise an alarm when one stops.

## Data

The ledger is one SQLite database. Each change is one `BEGIN IMMEDIATE` transaction. Per pool it holds: the registration and its successors, the queue, signed blocks and their key holder signatures, the order events chain, notes and which order holds each, refunds signed in advance, judging (lists, draws, statements, votes, decisions) and the judging log, refunds and other transactions with their state on Bitcoin, signed heads and countersignatures, and faults. `abslctl backup` copies it at one moment and checks the copy.

The public record is what `GET /v1/pools/{pool}/…` shows: registration, committee, collateral, blocks and their signatures, events, the judging log, each appealed order's judging and refund, and the signed head. Everything a checker needs is there; nothing private is.

Private to the parties: the invoice, the Terms, the offer, the payer's identity, the refund address until it is used, and sealed statements (which only the drawn judges can open).

## Trust boundaries

| Boundary | What crosses it | What checks it |
|---|---|---|
| Payer ⇄ service | Orders, offer acceptances, appeals, statements, payment proofs | The payer SDK checks the package, the invoice and the offer before paying |
| Provider ⇄ service | Refunds signed in advance, packages, "paid" reports, statements, spends | Provider commands rebuild every transaction before signing |
| Key holders ⇄ service | Block proposals, heads, votes, spends | `sign-blocks` checks blocks, events, the judging log and draws; renewal, top-up, refund, release and move commands check each transaction before signing |
| Service ⇄ Bitcoin | Reads and broadcasts | Two nodes must agree |
| Anyone ⇄ public record | Everything published | `abslctl check-pool` and the TypeScript checker |

## Code map

See [`CODEBASE.md`](../CODEBASE.md) for what each crate and app does, and [`STRUCTURE.md`](../STRUCTURE.md) for where each file is.
