# ABSL audit pack

**Updated:** 27 December 2026.
**For:** an outside security reviewer. It says what ABSL is meant to guarantee, where each guarantee is enforced, what to try to break first, and what ABSL knowingly does not protect.
**Status:** an unaudited prototype on a private Signet. No real funds. [`STATUS.md`](../../STATUS.md) says how far each piece has been proven; [`spec/ABSL_IMPLEMENTED_RULEBOOK.md`](../../spec/ABSL_IMPLEMENTED_RULEBOOK.md) lists every rule the code enforces.

## 1. What ABSL is, in one paragraph

A payer (a wallet, a business, another provider) sends sats over Lightning to a provider, who pays fiat out on a local rail such as mobile money or a bank. The provider has locked Bitcoin collateral in a Taproot script before taking the order. If the fiat does not arrive, the payer appeals; judges read both sides' sealed statements and decide **a full refund or no refund**. A refund is paid from the collateral by a transaction the provider signed in advance, completed by a threshold of key holders. A sequencer orders everything into a signed public record that anyone can check, and the key holders co-sign that record block by block.

## 2. Build, test, run

```sh
cargo test --workspace                     # Rust: unit, record and checker tests (mock nodes)
cd clients/absl-verify-ts && npm install && npm test   # second implementation of the checker
cd clients/absl-payer-ts  && npm install && npm test   # payer SDK, against the Rust vectors
```

The full end-to-end run against two Bitcoin Core nodes on a private Signet: [`docs/ABSL_SIGNET_LIVE_RUN.md`](../ABSL_SIGNET_LIVE_RUN.md) (`ABSL_LIVE_STAGE=1` or `3`). It runs the real daemon, key holders, judges, refunds, a sequencer fault, a handover and a takeover, and ends with the record checker.

## 3. Who takes part, and what each could do if dishonest

| Party | Holds | If dishonest, it could try to | What stops it |
|---|---|---|---|
| Provider | Its key and backup key; half of every collateral spend | Take the payer's sats and not pay fiat | Collateral; appeal; judges; refund signed in advance before the invoice is shown |
| Payer | Its key | Claim fiat never arrived when it did | Judges read the provider's operator or bank statement; one chance per business in draws; registration and limits per business |
| Key holders (3, 5 or 9) | Committee keys; threshold of every collateral spend | Refuse to sign a refund; sign a release instead | Script needs the provider too; the provider signed only refunds to the payer's committed address; a judging ruling binds them; a key holder who skips has its own pools stop |
| Sequencer | Its signing key; the ledger database | Censor orders or appeals, rewrite history, show two records, pick judges | Key holders sign each block and pin events and the judging log; heads are countersigned and two conflicting heads freeze the key; the draw list is fixed before the draw block; anyone can replay with `abslctl check-pool` |
| Registrar (today the sequencer) | Admission of providers and payers | Admit fake businesses, split one business into many | Not stopped by code: the registrar's word. See section 7 |
| Outside judges (stage 2 and 3) | Their payer keys | Vote dishonestly | Majority; drawn by lot from a block mined after the appeal; one business, one chance; no business tied to either side |
| Bitcoin node operators | Two nodes the service reads | Lie about the collateral | Two nodes must agree; the checker asks its own node |

## 4. Every way a sat can leave the collateral

The script is in [`crates/absl-adapters/src/bitcoin_script.rs`](../../crates/absl-adapters/src/bitcoin_script.rs) and [`bitcoin_descriptor.rs`](../../crates/absl-adapters/src/bitcoin_descriptor.rs). The internal key is a NUMS point, so there is no key path. There are two leaves:

1. **Provider (or its backup key) and the key holders' threshold.** Every refund, top-up, renewal, release and move uses this leaf.
2. **Provider (or backup key) alone after 26,280 blocks (about six months)** from when the note was made. Notes are renewed about every four months so this leaf does not open while a pool runs.

There is **no** leaf for the key holders alone.

| Spend | Who signs | Where the code builds or checks it | What must be true |
|---|---|---|---|
| Refund | Provider in advance (2, 15, 100 sat/vB), key holders complete one | `sequencer.rs` (refund round), `sequencer/notes.rs`, `sequencer/fee_bump.rs`, `apps/abslctl/src/keyholder.rs` | Exact order amount, to the address the payer committed to, from that order's notes; only after a decision for refund and a 144-block round |
| Top-up | Provider's own coins, provider and key holders | `sequencer/top_up.rs`, `apps/abslctl/src/provider.rs` | Never while a decided refund waits |
| Renewal | Provider and key holders | `sequencer/renewal.rs` | Every free note made again at the same script; fee from one note |
| Release (provider leaves) | Provider and key holders | `sequencer/exit.rs` | Three-week appeal window passed; nothing open |
| Move (new key holders or higher stage) | Provider, old key holders; provider's coins for the fee | `sequencer/pool_move.rs` | Same window; nothing open; twenty full notes under the new script in one transaction |
| Six-month door | Provider or backup key alone | The timelock leaf | Only if the key holders refused a release; renewals keep it shut while the pool runs |

Every provider command rebuilds the script from the entry file and recomputes what it signs, so it never signs bytes the service hands it (`apps/abslctl/src/provider.rs`).

## 5. What to try to break first

In order of what it would cost if it failed.

1. **Collateral leaves without the provider's signature,** or to an address the payer did not commit to. Read the leaves, the advance-signed refunds (`refund-presign`) and every place a key holder signs (`keyholder.rs`, `blocksign.rs`).
2. **A refund for less than the full order amount**, or a refund paid twice. `crates/absl-engine/src/ruling.rs` (`refund_award_sats`), the refund round in `sequencer.rs`.
3. **An order accepted that the collateral does not cover.** `crates/absl-engine/src/capacity.rs`; the block numbers are replayed by both checkers.
4. **A record the checker accepts that the sequencer could not honestly have produced:** a hidden event, a rewritten judging log, a draw from a list made after the draw block, a vote by an undrawn judge. `apps/abslctl/src/check.rs`, `blockvotes.rs`, `judgelist.rs`; the second implementation in `clients/absl-verify-ts`.
5. **Record parsing:** any signed record that decodes to two meanings, a signature over fewer bytes than the record, a domain shared by two record types. `crates/absl-protocol/src/`; schemas in `spec/schemas/`.
6. **Sealed statements** readable by anyone but the drawn judges, or moved to another order, round or side. `crates/absl-protocol/src/evidence.rs`.
7. **Key files:** a key used in the clear, a passphrase leaked into a file or log. `crates/absl-protocol/src/keyfile.rs`.
8. **The service's HTTP edge:** a changing request accepted without the signature of the party it speaks for; the private relay read without the reader's signature. `apps/absl-sequencerd/src/lib.rs`.

## 6. Threats and their defences

| Attack | Defence | What is left |
|---|---|---|
| Provider takes sats, pays no fiat | Appeal within 30 minutes of "paid", or 55 minutes after acceptance if silent; full refund from collateral | Judges must read the statements correctly |
| Provider says the fiat was paid; payer lies | The provider's operator or bank statement, sealed to the judges | A forged statement; judges have no access to the operator |
| Sequencer drops an appeal | Payer sends it to a key holder; key holders sign no block that leaves it out | Payer must know to do it |
| Sequencer back-dates an event | Key holders sign only events dated within 150 seconds of when they saw them | Clock skew within that window |
| Sequencer picks friendly judges | The list is published before the draw block exists; anyone repeats the draw; key holders check it | A payer left off a list must notice and tell a key holder before the draw |
| Sequencer shows different records to different people | Countersigned heads; two conflicting heads freeze the key | The judging log is pinned in key holders' block signatures, not in the head |
| Sequencer disappears | Standbys copy the record; after ten minutes' silence the key holders confirm a takeover | Needs a standby named in the pool's entry |
| Key holders refuse a refund | Refund signed in advance by the provider; ruling binds them; a key holder that skips has its own pools stop | They can still collectively stall; the provider's six-month door does not pay the payer |
| Key holders collude with the provider | Both are needed for every spend; the provider signed only refunds to the payer | Provider plus threshold could sign anything the script allows: this is the trust placed in the threshold |
| One business floods judge draws | One business, one chance; per-business limits | Depends on the registrar telling businesses apart |
| Fee spike leaves a refund stuck | Three levels signed in advance; replaced after an hour | Above 100 sat/vB the refund waits |
| Reorg removes collateral confirmations | One-hour grace, transactions resent | Reorgs deeper than 24 blocks are not seen as reorgs |
| Collateral spent elsewhere | Two-node monitor halts the pool | Orders already accepted depend on the notes still held |

## 7. What ABSL knowingly does not protect

- **Whether fiat was delivered.** ABSL cannot see it. Judges decide on the two statements.
- **Who is one business, and who is a real provider.** The registrar's word, and today the registrar is the sequencer.
- **That operators are independent.** Two nodes, nine key holders or five judges run by one party give none of the protection their number suggests.
- **Lightning.** No real Lightning node is connected. The runs play the provider's node; the invoice is read and the preimage checked. LNURL-pay with LUD-21 verify is planned and not built.
- **Privacy from the service.** The service sees the relay: the invoice, the Terms and the offer. It cannot read sealed statements.
- **Availability.** A sequencer, a threshold of key holders or both nodes going down stops new orders. Refunds already signed in advance still need the key holders' threshold.
- **Backups off the machine.** Backups are by command; nothing schedules them or sends them elsewhere.
- **Key splitting.** Each key is one file locked by a passphrase; shares held by different people are an option for later.
- **Mainnet.** Nothing has run there, and no part is meant to yet.

## 8. Open findings from the project's own review

Found while writing this pack, and not fixed yet:

1. **Key holders sign refunds and moves without a checking command.** For renewals, top-ups and releases, `abslctl sign-renewal`, `sign-top-up` and `sign-release` check the transaction and recompute what they sign; the provider's `presign-refund` checks each refund before signing it. For a key holder's signature on a refund (`POST .../refund/signatures`) and on a move, there is no such command yet: in the Signet run the key holders sign the sighashes the service shows. The script still needs the provider's signature on every spend, and the provider signed only refunds to the payer's committed address in advance, so a lying service cannot use these signatures alone. But a key holder should not sign bytes it has not rebuilt. Planned: `abslctl sign-refund` and `sign-move`, each checking the transaction against the public record and refusing anything that is not the full amount to the committed address, or the agreed move.
2. **The registrar is the sequencer.** One party admits payers and providers and also orders the record. Splitting the registrar from the sequencer is not built.

## 9. Test assets a reviewer can use

| Asset | What it is |
|---|---|
| `spec/vectors/core-records-v1/` | Every core signed record from fixed keys, linked into one order and one pool |
| `spec/vectors/judging-log-v1/` | A whole case's judging log, and the key holder signature that pins it |
| `spec/vectors/payer-v1/` | Everything a payer signs, checks or seals for one order, including a real BOLT11 invoice and a sealed statement |
| `spec/vectors/judge-vote-v1/` | Votes and the decision that commits to them |
| `apps/abslctl/tests/fixtures/` | Pool records saved from daemon runs, replayed with no service: stage one, stage two, and stage three with its full judging log |
| `clients/absl-verify-ts/` | A second checker written from the specs, sharing no code with the Rust. It must agree with the Rust checker on every fixture and vector |
| `clients/absl-payer-ts/` | A payer SDK that must produce the payer vector byte for byte |
| `abslctl check-pool --record <file>` | Saves every answer a passed check read, so any pool can become a replayable fixture |
| The Signet run | The whole lifecycle against real Bitcoin Core nodes; [`docs/ABSL_SIGNET_LIVE_RUN.md`](../ABSL_SIGNET_LIVE_RUN.md) |

Both TypeScript packages are written by the same project as the Rust code. They are a second reading of the specs, not an outside review.

## 10. Reporting

Report flaws privately, as [`SECURITY.md`](../../SECURITY.md) says: the repository's **Security** tab, **Report a vulnerability**. Please do not open a public issue for a flaw that would let someone take collateral, forge a record, bypass a capacity check or expose private order data.
