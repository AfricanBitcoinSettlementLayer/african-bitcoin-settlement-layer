# ABSL implemented rules

**Updated:** 27 December 2026.
**Scope:** the rules the Rust code in this repository enforces today, written so each says who must do what, what proves it, what happens if they don't, and whether Bitcoin, the code or people enforce it.
**Status:** a prototype on Signet. Not audited, not ratified, not for real funds. [`STATUS.md`](../STATUS.md) says how far each piece has been proven.

Three words are used for who enforces a rule:

- **Bitcoin:** the collateral's script or a transaction's signatures make anything else impossible.
- **Code:** the service, a key holder's program or the record checker refuses anything else, and anyone can repeat the check.
- **People:** the rule depends on someone acting honestly or on a registrar's word.

## 1. Who takes part

| Rule | Proof | If not | Enforced by |
|---|---|---|---|
| A provider is admitted by the registrar before it can open a pool. | `ABSL-PROVIDER/1`, signed by provider and registrar | The pool is not registered. | Code; the admission itself is people |
| A payer is any business that sends sats: a wallet, an NGO, a company or another provider. There is one payer role and one order path for all. | `ABSL-PAYER/1`, signed by payer and registrar, valid at most about 90 days | Its orders are refused. | Code; who is one business is the registrar's word |
| Every key of one business carries the same identity commitment. | The registration | Limits and judge draws would count it twice. | People (the registrar) |
| A provider may block a payer from its own pools only, never from ABSL. | `ABSL-PBLOCK/1`, signed by the provider | — | Code |

## 2. Pools and collateral

| Rule | Proof | If not | Enforced by |
|---|---|---|---|
| A pool's collateral is locked to a Taproot script that needs the provider's signature and the key holders' threshold for every refund, top-up, renewal, release and move. The key holders have no path alone. | The script, rebuilt from the provider's key, its backup key and the seats' committee keys | No such spend is valid. | Bitcoin |
| After about six months (26,280 blocks) from when a note was made, the provider, or its offline backup key, can take that note alone. | The script's timelock leaf | — | Bitcoin |
| Stages: stage 1 has three key holders, two sign, and the pool is exactly 1,000,000 sats. Stage 2 has five, four sign, exactly 2,000,000 sats. Stage 3 has nine, six sign, at least 2,000,000 sats with no maximum. The network must have at least 4, 6 or 10 admitted providers. | Signed seat records, `ABSL-SEAT/1`; the collateral on both nodes | The pool is not registered. | Code |
| No operator holds two seats, the pool's provider holds none, and every committee key's holder signs its seat. | Seat records | The pool is not registered. | Code |
| A pool is held as twenty equal notes. | The funding transaction, checked on two nodes | The pool is not registered. | Code |
| The collateral is checked on two Bitcoin nodes, and checked again on a timer. A check that could not finish pauses the pool; a check that saw the collateral spent, or the wrong script or amount, halts it for good. | Both nodes' answers | New orders stop. | Code |
| After a reorg, collateral that lost confirmations only pauses the pool for an hour (`ABSL_REORG_GRACE_SECS`), and recent transactions are sent to the nodes again. Collateral spent by something else still halts the pool. | The nodes' tips, remembered for 24 blocks | — | Code |
| A fee reserve, sized at 100 sat/vB, pays refund fees. New orders are limited to what the reserve can refund at the fee rate the nodes report. | The pool's registration; the nodes' fee rates | Orders are refused. | Code |
| Anyone can check the collateral: `abslctl check-pool --node-rpc` rebuilds the script from the published keys and confirms the coins are unspent, deep enough and locked to it. | `GET /v1/pools/{pool}/collateral` and the checker's own node | The check fails. | Code |

## 3. Orders

| Rule | Proof | If not | Enforced by |
|---|---|---|---|
| A payer's signed order is queued, then accepted or refused in a one-minute block. | `ABSL-SINTENT/1`, `ABSL-POOLBLOCK/1` | — | Code |
| Every order is backed in full: its whole amount must fit the pool's unencumbered collateral. One order may use at most a quarter of the pool's net base, all open orders at most half, and one business at most a quarter. | The block's numbers, replayed by the checker | The order is refused. | Code |
| Each accepted order is given its own notes, with room for its refund fee at 100 sat/vB. An order the free notes cannot cover waits, and is refused after 90 seconds. | The block and the order's notes | — | Code |
| Before the payer sees an invoice, the provider signs the order's refund in advance at 2, 15 and 100 sat/vB, to the address the payer committed to. The key holders can only complete one of those: the exact amount, to that payer, from that order's notes. | `GET .../refund-presign`; the transactions themselves | No invoice is relayed. | Bitcoin (signatures) and code |
| A pool with key holders gets a block only when its threshold of key holders has signed it (`ABSL-BLOCKSIGN/1`). A key holder signs only a block that follows the one before and answers every order it saw waiting over two minutes. | The block signatures | The pool's blocks stop. | Code (key holders) |
| An order may only use a rail the provider listed, with the proof it will show. Rails are in two groups: mobile money (and billers), and bank. | `ABSL-RAILS/1`; the signed offer | The offer is refused. | Code |
| An invoice may stay payable up to 10 minutes, as the provider sets it in the signed Terms. A payer proves the sats were paid with the invoice's preimage. | The Terms; the preimage | The invoice is refused. | Code |

## 4. After payment

| Rule | Proof | If not | Enforced by |
|---|---|---|---|
| The provider reports the fiat paid; the payer has 30 minutes from then to appeal. | Signed `ABSL-OACTION/1` events, `ABSL-OEVENT/1` | With no appeal, the order is released after 30 minutes. | Code |
| If the provider reports nothing, the payer may appeal 55 minutes after the order was accepted (10 minutes of invoice plus the longest delivery window), and the provider can no longer report it paid. | The events | — | Code |
| An appealed order stays reserved until it is judged. | The events | — | Code |
| The key holders pin the order events in every block they sign: a key holder signs only if each event is dated within 150 seconds of when it saw it, and if no appeal it holds is missing or overridden. A payer whose appeal the service ignores sends it to a key holder. | The block signatures | The pool's blocks stop. | Code (key holders) |

## 5. Judging

| Rule | Proof | If not | Enforced by |
|---|---|---|---|
| Stage 1: the three key holders judge, two decide. Stage 2: three registered payers are drawn, two decide. Stage 3: five are drawn, three decide. | `ABSL-JVOTE/1`, `ABSL-JDECISION/1` | — | Code |
| A case ends in a full refund or no refund. There is no partial refund, and no conversion from fiat. | The decision; the refund signed in advance | — | Code and Bitcoin |
| Who can be drawn is fixed and published when the appeal is seen, before the block that gives the draw value exists. Anyone can repeat the draw. | The list; the block hash | The checker and the key holders reject the draw. | Code |
| One business, one chance: each business is listed once, under its lowest key. No key of the appealing payer's business is listed, nor of the provider, a business tied to the provider or to a key holder, nor the key holders. | The list; the registrations | — | Code; who is one business is people |
| Each side files its statement, sealed to the drawn judges, within 12 hours (mobile money) or 48 hours (bank). A side that asked for its statement and has not got it may file a signed note once for 12 hours more. A side that files nothing while the other files cannot win. Then the judges have 12 hours. | `ABSL-EVIDENCE/1`, the late-statement note | A vote for a silent side is refused. | Code |
| Outside judges who do not answer: drawn once more, then the key holders judge. A business that misses three draws cannot send orders until it serves. | The judging log | — | Code |
| Key holders cannot skip: one who does not answer has its own pools stop taking orders. If a refund has a majority but fewer supporters than the signatures it needs, they vote once more; if still so, the ruling binds them all to sign. | The judging log | — | Code |
| Every draw, deadline change, statement record, vote and decision is an entry in the pool's judging log, chained by hash, and the key holders pin it in every block they sign, also after the pool's coins have moved. | `ABSL-JLOG/1`, the block signatures | The key holders refuse the block. | Code (key holders) |
| A judge whose vote the service does not record sends it to a key holder. A payer left off a judge list sends its registration to a key holder, and the service must show why. | The key holder's checks | The key holders stop signing the pool's blocks. | Code (key holders) |

## 6. Refunds and the pool afterwards

| Rule | Proof | If not | Enforced by |
|---|---|---|---|
| A decided refund waits a 144-block round, then the cheapest refund signed in advance that covers the fee rate goes out, completed by the key holders' threshold. The order closes after six confirmations. Refunds of one pool are paid one after another. | The transaction on both nodes | — | Code and Bitcoin |
| A refund no block takes within an hour is replaced by the next level signed in advance: 2, 15, then 100 sat/vB. | Both nodes | — | Code |
| What is left after a refund is registered as the pool, and keeps taking orders with a smaller limit. Below half its stage size it takes no new orders but still pays what it owes. | The successor's registration | — | Code |
| The provider may top a pool back up, with its own coins, signed by it and the key holders. It is never forced. A refund always goes before a top-up. | The transaction | — | Code and Bitcoin |
| Notes are renewed about every four months by the provider and the key holders, so no note's six-month door opens while the pool runs. A note about five months old backs no new order. | The renewal transaction | — | Code and Bitcoin |

## 7. Leaving, moving and the service itself

| Rule | Proof | If not | Enforced by |
|---|---|---|---|
| A provider that asks to leave takes no new orders; payers have three weeks to appeal; then, with nothing open, the provider and the key holders sign all its notes back to it. | The release transaction | If the key holders refuse, the six-month door. | Code and Bitcoin |
| A pool moves to new key holders or a higher stage only by leaving: same window, nothing open, then every note goes to twenty full notes under the new script in one transaction. A pool never moves down a stage. | The move transaction; the new registration links the old | — | Code and Bitcoin |
| The service signs heads (`ABSL-HEAD/1`) and the key holders countersign them. Two heads one key signed that cannot both be true are a proof (`ABSL-FAULT/1`) that freezes that key: no new orders or pools, while refunds signed in advance, judging, renewals and exits go on. | The two heads | — | Code |
| With nothing open, the key holders' threshold approves a new sequencer key (`ABSL-HANDOVER/1`). No coin moves. | The approvals | — | Code |
| A standby copies the pool's record. After ten minutes of silence, and once the key holders' own watches confirm it (`ABSL-TAKEOVER/1`), it carries the pool on and finishes its open orders. | The confirmations | — | Code |
| Every key is kept in a file locked with a passphrase (`ABSL-KEY/1`, Argon2id and XChaCha20-Poly1305); a key in the clear is refused. The passphrase can be typed at the program's terminal, so it is in no file. | The key file | The program does not start. | Code |
| The service answers only over TLS when it listens beyond its machine; each client address has a request limit; every changing request is signed by whoever it speaks for. | The signatures | Refused. | Code |
| The operator can copy the running ledger with `abslctl backup` and put a checked copy back with `abslctl restore`; nothing is overwritten. | The copy's integrity check | — | Code |

## 8. What the code does not decide

- Whether the fiat was delivered. The judges decide on the two statements.
- Who is one business, who is a real provider, and whether a payer is suspended: the registrar's word.
- That the operators of the two nodes, or of the key holders, are really independent.
- Lightning: the run plays the provider's node; no real Lightning node is connected yet.

## Example of the capacity numbers

A stage-1 pool holds 1,000,000 sats with a fee reserve of 166,400:

```text
net base           = 1,000,000 - 166,400 = 833,600 sats
largest order      = 833,600 / 4         = 208,400 sats
all open orders    = 833,600 / 2         = 416,800 sats
one business       = 833,600 / 4         = 208,400 sats
```

An accepted 50,000-sat order uses 50,000 sats of the limit, never half of it, and holds notes for its whole amount and its refund's fee.

## Where the rules live in the code

| Rules | Code |
|---|---|
| Records and signatures | `crates/absl-protocol/src/` |
| Capacity, stages, draws, the refund amount | `crates/absl-engine/src/capacity.rs`, `committee.rs`, `ruling.rs` |
| The service: pools, blocks, events, judging, refunds, exits, moves | `crates/absl-adapters/src/sequencer.rs` and `sequencer/` |
| Collateral script and Bitcoin checks | `crates/absl-adapters/src/bitcoin_script.rs`, `bitcoin_descriptor.rs`, `bitcoin_core.rs` |
| Backups | `crates/absl-adapters/src/backup.rs` |
| The daemon and its routes | `apps/absl-sequencerd/src/` |
| Key holders, providers and the checker | `apps/abslctl/src/` |
