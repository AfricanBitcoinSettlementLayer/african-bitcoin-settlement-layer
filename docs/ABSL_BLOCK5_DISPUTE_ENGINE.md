# ABSL Block 5: judging

**Status:** built and run on Signet, stages 1, 2 and 3. A prototype: not audited, not for real funds. [`STATUS.md`](../STATUS.md) is the short answer for what is proven where.

Block 5 is how an appealed order is decided. Block 6 ([`ABSL_BLOCK6_CASE_SERVICE.md`](ABSL_BLOCK6_CASE_SERVICE.md)) is how the record of it is kept honest. A decision is not a Bitcoin spend: a refund is still the one the provider signed in advance, completed by the key holders.

## Who judges

| Stage | Judges | Decides |
|---|---|---|
| 1 | the pool's three key holders | two of three |
| 2 | three registered payers drawn by lot | two of three |
| 3 | five registered payers drawn by lot | three of five |

A case ends in a full refund or no refund. There is no partial refund.

## The draw

- When the service first sees an appeal, it fixes and publishes the list of who could be drawn, before the Bitcoin block that gives the draw value exists. The draw uses the hash of a block mined after that. Anyone can repeat it from the list and the block hash.
- **One business, one chance.** The list counts businesses, not keys: every key of one business carries the same identity commitment, and each business is listed once, under its lowest active key. So two judges of one case never come from the same business, and a business with many keys has no better chance than one with one key.
- Never on the list: any key of the appealing payer's business, the provider, a business with any key tied to the provider or to a key holder of the pool, and the pool's key holders.

## Time

- Evidence first: each side files its statement, sealed to the drawn judges, within 12 hours for mobile money or 48 hours for a bank. A side that asked its operator or bank and has not got the statement may file a signed note once, for 12 hours more. A side that files nothing while the other files cannot win.
- Then the judges have 12 hours to vote.
- Outside judges who do not answer: the case is drawn again once, from the first list less everyone already asked, then it goes to the key holders. A payer that misses three draws cannot send new orders until it serves on a case. The count is per business.
- Key holders cannot skip. One who does not answer has its own pool stopped from taking new orders until it does.
- If a refund has a majority of the key holders but fewer than the signatures a refund needs, the first vote is opened and they vote once more. If it is still the same, the ruling binds and the key holders sign the refund.

## Records

- `ABSL-JVOTE/1`: a judge's signed vote ([`judge-vote-v1.md`](../spec/schemas/judge-vote-v1.md)).
- `ABSL-JDECISION/1`: the service's signed decision, committing to every vote of the deciding round, so anyone holding the votes can recount them.
- `ABSL-EVIDENCE/1` and `ABSL-STMT-DELAY/1`: a side's statement record and its late-statement note ([`evidence-v1.md`](../spec/schemas/evidence-v1.md)).

## Code

- `crates/absl-engine/src/committee.rs`: stages, how many judges, the draw, the key-holder rule.
- `crates/absl-engine/src/ruling.rs`: a refund is the whole principal, less a refund already confirmed for the same order.
- `crates/absl-adapters/src/sequencer.rs` and `sequencer/evidence.rs`: the judge list, draws, votes, decisions, holds and the two clocks.

## What judging cannot prove

ABSL cannot see whether the fiat was delivered. The judges decide on the two sides' statements. The registrar decides who is one business; the draw is only as fair as those registrations.
