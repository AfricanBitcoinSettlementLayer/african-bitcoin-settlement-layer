# Fee gauge v1 (working draft)

**Status:** working-draft rule, built and run on a private Signet (updated 28 December 2026). Not ratified, not for real funds.

**Why it exists.** A refund is a Bitcoin transaction with a miner fee. The payer's refund is never reduced by fees. Refunds are paid one per order, from the order's own notes, and the provider signs each order's refund in advance at three fee levels: 2, 15 and 100 sat/vB. Those signatures cannot be redone at a higher level later. So what can go wrong is the ceiling: if fees climb above the highest level, a refund may sit in no block. The gauge watches the fee level and stops a pool taking new orders while fees are too high for the refunds signed in advance.

## 1. Where the fee comes from

When an order is accepted, the service gives it notes of its own: enough to pay the payer the full amount and the refund's fee at every level up to 100 sat/vB, with the rest going back to the pool. The provider signs those refunds before the order goes ahead (`abslctl presign-refund`). So the fee of every refund is already paid for by the order's own notes; it is not taken from a shared reserve.

The registered fee reserve `F_res` still reduces the pool's net base (`NetBase = C - F_res`), and so its order limits. It is a buffer the provider keeps for its own spends, such as renewals, releases and moves. It is not drawn on for refunds.

## 2. Size model

One order's refund spends its notes through the provider-and-key-holders leaf, pays the payer and returns the rest to the pool.

```text
per-order refund  = 640 vbytes   # upper bound: two notes, nine key holders, six signing,
                                 # the longest payer script (34 bytes), one change output
```

A test builds the size of every real refund (stages one to three, one or two notes, the longest payer script) and fails if one is larger. The largest is 634 vbytes.

## 3. Requirement

```text
holds     = 2 * observed_feerate <= 100
reported  = open_orders * 640 * 100      # what the open orders' refunds could cost at the ceiling
```

New orders are admitted only while `holds` is true: twice the last reading, which leaves room for one bump, must not pass the highest level the refunds were signed at. `reported` is shown on the pool's status as `required_reserve_sats`; it is what the open orders' own notes carry, not a sum the reserve must hold. `open_orders` counts every order in the pool that is queued, accepted and open, reported paid, or under appeal.

| Last reading | Gauge |
|---|---|
| 1 to 50 sat/vB | `sufficient`: new orders admitted |
| above 50 sat/vB | `short`: new orders wait |

## 4. Reading

The collateral monitor reads the median feerate of each of the last 6 blocks from both of its Bitcoin Core nodes (`getblockstats`, 50th percentile). The reading is the highest of those medians across both nodes, and never below 1 sat/vB. If either node fails to answer, no reading is stored. The reading is stored per chain with the time it was taken.

## 5. Gauge states

| State | Meaning | New orders |
|---|---|---|
| `not_observed` | no reading has ever been stored for this chain | admitted; fees are not being checked |
| `sufficient` | the last reading is fresh and at most 50 sat/vB | admitted |
| `short` | the last reading is above 50 sat/vB | refused |
| `stale` | the last reading is more than 3,600 seconds old | refused |

Orders already queued or open are never affected by the gauge: their refunds are signed. `GET /v1/pools/{pool_id}/status` reports the state, the feerate, when it was read, and `required_reserve_sats`; a pool whose gauge is `short` or `stale` is not reported as covered.

## What it proves and what it does not

It shows that, by this sequencer's nodes' last reading, fees are low enough that every refund signed in advance can still confirm, with room for one bump. It cannot predict a fee spike between the reading and a later refund. A refund already out at 100 sat/vB cannot go higher; if fees stay above that, it waits in the mempool until they fall.

## Open items

- **`not_observed` admits orders.** A sequencer whose monitor has no configured pools never stores a reading, so the gauge never starts. A production profile should refuse instead.
- The reading is not signed and is taken by the sequencer's own nodes.
- **The levels are fixed.** 2, 15 and 100 sat/vB are the protocol's levels; a fee market that stays above 50 sat/vB for long stops new orders for that long.
- **History.** Until 28 December 2026 the gauge sized `F_res` for combined payouts of up to 500 refunds a transaction (`required_fee_reserve_sats` in `absl-engine`, still used by the runs to pick a reserve). That model predates per-order refunds.
