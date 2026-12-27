# Block 1 — Shared records

**Status:** built and used in every Signet run. The formats are drafts: not ratified, not audited. [`STATUS.md`](../../STATUS.md) is the short answer for what is proven where.

## What it is for

A payer, a provider, key holders, judges and a checker must all read an order the same way. Every record ABSL uses has fixed bytes, a 16-byte name such as `ABSL-SINTENT/1`, and a BIP340 Schnorr signature over a hash of those bytes under its own label, so a signature for one kind of record can never be passed off as another.

## The records

| Group | Records |
|---|---|
| Taking part | Provider admission (`ABSL-PROVIDER/1`), payer registration (`ABSL-PAYER/1`), a provider's block of one payer from its pools (`ABSL-PBLOCK/1`), a provider's payout rails (`ABSL-RAILS/1`) |
| A pool | Pool registration (`ABSL-POOLREG/1`), a key holder's seat (`ABSL-SEAT/1`) |
| An order | The payer's signed order (`ABSL-SINTENT/1`), the refund address commitment, the pool block that accepts it (`ABSL-POOLBLOCK/1`), the key holders' signatures on that block (`ABSL-BLOCKSIGN/1`) |
| Paying | The private Terms (`ABSL-TERMS/2`), the provider's binding of them to the accepted order (`ABSL-INVOICE/1`), the fiat offer and the payer's acceptance (`ABSL-OFFER/1`), a short-lived pass to the private relay (`ABSL-RELAY/1`) |
| After paying | The provider's "paid" report and the payer's appeal (`ABSL-OACTION/1`), each written into the record as an event (`ABSL-OEVENT/1`) |
| Judging | Sealed statements and their public record (`ABSL-SEALED/1`, `ABSL-EVIDENCE/1`), a late-statement note (`ABSL-STMT-DELAY/1`), votes (`ABSL-JVOTE/1`), decisions (`ABSL-JDECISION/1`), the judging log (`ABSL-JLOG/1`) |
| Keeping the sequencer honest | Signed heads (`ABSL-HEAD/1`), proof of two heads that cannot both be true (`ABSL-FAULT/1`), approval of a new sequencer key (`ABSL-HANDOVER/1`), confirmation of a standby taking over (`ABSL-TAKEOVER/1`) |
| Keys | A key file locked by a passphrase (`ABSL-KEY/1`) |

The byte format of each is in [`spec/schemas/`](../../spec/schemas/README.md).

## How it is checked

- **Test files.** [`spec/vectors/`](../../spec/vectors/README.md) holds records made by the Rust code from fixed test keys, linked into a whole order and a whole case. A Rust test fails if the code and the files differ.
- **A second implementation.** A TypeScript checker and a payer SDK (`clients/`) were written from the schemas, not from the Rust. They read every record, and every record the payer SDK signs comes out byte for byte the same as the Rust's.

## What a record cannot prove

A signature shows who signed and that nothing changed. It does not show that collateral exists, that a Lightning payment settled, that local money was delivered, or that the signer told the truth. The other blocks supply those checks, as far as they can.
