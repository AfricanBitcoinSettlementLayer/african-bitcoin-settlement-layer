# Committee stages v1 (working draft)

**Status:** working-draft rules agreed on 2026-12-15, built and run on a private Signet (updated 27 December 2026). Not ratified, not independently reviewed, not for real funds.

**Why it exists.** A full committee is nine outside key holders, which needs ten providers. ABSL will start with far fewer. Instead of waiting, a pool's committee grows in three fixed stages, and a smaller committee is paid for with a smaller pool. The ladder is fixed in the rules: nobody raises a limit by hand, and a pool climbs only when its collateral moves to an output with the larger key set.

## 1. The ladder

| | Stage 1 | Stage 2 | Stage 3 |
|---|---|---|---|
| Providers in the network | at least 4 | at least 6 | at least 10 |
| Key holders per pool | 3 | 5 | 9 |
| Signatures needed | 2 of 3 | 4 of 5 | 6 of 9 |
| Collateral per pool, fee reserve included | exactly 1,000,000 sats | exactly 2,000,000 sats | at least 2,000,000 sats, no maximum |
| Wallet seats allowed | up to 1 | up to 1 | up to 2 |
| Who judges a dispute | the pool's key holders | outside judges first, key holders as fallback | outside judges first, key holders as fallback |
| Outside judges per case | none | 3 (2 decide) | 5 (3 decide) |

Three, five and nine are the only valid committee sizes. Each provider has its own pool; one provider's collateral never covers another's orders. The existing capacity rules apply unchanged inside each pool: all open orders at most 50% of `NetBase`, one order at most 25%, one payer at most 25%.

## 2. Who may hold a key

- Exactly the stage's number of seats.
- One seat per operator. An operator cannot take a second seat by also registering as a wallet.
- The pool's own provider holds no seat.
- Wallets and companies take seats when they are available, up to the stage's limit. The limit is set so that wallet seats can neither sign alone nor block alone. A committee of providers only is valid.
- Nobody is paid for holding a key.

## 3. Collateral script

The collateral output keeps the same leaves at every stage (the earlier exit states E and F were removed on 20 December 2026). Only the committee part changes: `multi_a(2, 3 keys)`, `multi_a(4, 5 keys)` or `multi_a(6, 9 keys)`. Different stages therefore have different addresses, and collateral at one stage's address cannot be presented as another stage's pool.

## 4. Moving up a stage

A pool moves up a stage, or to new key holders, only by leaving: the provider asks to leave, payers have the same three-week window, and nothing may be open. Then every note moves, with coins of the provider's own, to twenty full notes under the new key holders' script in one transaction, signed by the provider and the old key holders. Six blocks deep, the old pool is closed and the new notes are registered as a new pool with the new seats, linked to the old one (`moved_from_pool_id`, `moved_to_pool_id`). A pool never moves down a stage.

## 5. Judging

At stage 1 the three key holders also judge, because with four providers nobody else exists. Every decision is published with its evidence.

From stage 2, judges are drawn from registered payers who hold no key to the pool and are not a party to the dispute. Judging is an unpaid duty that comes with registering. A case never waits on absent judges:

1. Outside judges are drawn and given a time limit. If too few are eligible, the case goes straight to step 3.
2. If none answer, a second group is drawn, once.
3. If none answer again, the pool's key holders judge the case.

Each missed draw is counted against the payer that skipped it. After 3 misses since it last served (working number), that payer's new orders are held until it serves on a case. Orders it already has open are never affected.

Agreed on 2026-12-15: three outside judges at stage 2 and five at stage 3, with a majority deciding; 12 hours for every round, because judges sit in different time zones; three missed draws hold a payer's new orders and voting once clears the count. Nobody is asked twice for the same case, and a payer affiliated with the pool's provider is never drawn. If fewer payers are eligible than the stage needs, the key holders judge.

A round moves on when its 12 hours pass without a majority, not only when nobody answers. Votes and the signed decision are specified in `judge-vote-v1.md`.

**How the draw is made.** When the sequencer first sees an appealed order it only notes the chain height. Once both of its Bitcoin nodes agree on a higher tip, that block's hash orders the eligible payers (`SHA256("ABSL/JUDGE-DRAW/1\0" || block_hash || pool_id || order_id || round || payer_key)`) and the first three or five are drawn. The block did not exist when the payer appealed, so neither party could pick the judges by timing the appeal.

**The draw is public and repeatable.** When the sequencer first sees the appeal it also fixes the list of who can be drawn and publishes it at `GET /v1/pools/{pool_id}/orders/{order_id}/judging/candidates`, with the height at which it saw the appeal. That is before the block that gives the draw value exists, so the list cannot be chosen to suit the block. A payer registered afterwards is not added. The judges are the first three (or five) candidates when the list is ordered by `SHA256("ABSL/JUDGE-DRAW/1\0" ‖ draw value ‖ pool id ‖ order id ‖ round ‖ candidate key)`. A second round uses the same draw value and the first list less everyone already asked. Anyone holding the list and the block hash gets the same judges, and `abslctl check-pool` repeats the draw. Two things the list alone does not prove: that every payer who should be on it is (a payer can look for its own key), and when it was published (only someone who read it before the draw block can vouch for that, until heads are countersigned).

If the key holders themselves do not answer, there is nobody further to ask, and a default ruling would be paper: the refund needs those same key holders to sign. So the rule acts on them instead. A key holder that has not voted when the 12 hours pass has its own pool closed to new orders until it votes or the case is decided. Its round stays open for late votes, and the sequencer reports the case as stalled on every tick.

## 6. What is implemented

Everything in this document is built and has run on a private Signet, at stages 1, 2 and 3 (updated 27 December 2026): the ladder and its limits, provider admission and network size, seats checked before a pool opens, the scripts for 3, 5 and 9 key holders, outside-judge draws with one chance per business, redraws and the key-holder fallback, holds on payers and key holders that skip, decisions, refunds paid on Bitcoin, successor pools, top-ups, and moves to new key holders. Not ratified, not audited, not for real funds. [`STATUS.md`](../../STATUS.md) says what is proven where.

## What it proves and what it does not

The verifier check shows that an active pool's collateral sits at the address for its claimed committee size and is within that stage's limits, by two nodes' agreement. The seat check shows that each committee key and a distinct admitted or registered operator key signed for each seat. It does not show that those operators are different people or independent of the provider; that rests on the registrar, which in the prototype is the sequencer key.

The draw shows who was asked and by when, and the decision shows which outcome a majority of them signed for. A no-refund decision closes the order. A refund decision produces a signed Bitcoin transaction that tests show is a valid spend; the daemon broadcasts it and closes the order after six confirmations, tested against node doubles only. It uses the first block after the appeal was seen, with one confirmation. A miner, or a reorganisation, could influence that hash; the older dispute engine waits six confirmations and this draw does not yet.

A stage-1 committee is weaker than a full one: two colluding key holders plus the provider can move the collateral. The 1,000,000-sat pool size is the bound on that loss, and it is the reason the stage exists.

## Open items

- Wallet seats at stages 1 and 2 (1 is a working number; stage 3 is the agreed 2).
- How committee members are chosen from the eligible operators.
- The open items of `judge-vote-v1.md`: the hold on wallet key holders, the gap between a judging majority and the signing threshold, and a tied committee.
- Confirmations required of the block used for the draw.
- A stage-up changes the collateral outpoint, so the pool ID changes. Refunds and top-ups now handle that with a successor pool (`pool-succession-v1.md`); a stage-up is not yet registered that way.
- The fee-gauge size model assumes a nine-key witness. It is an upper bound for the smaller stages, not a measurement.
