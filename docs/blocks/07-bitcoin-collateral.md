# Block 7 — Bitcoin collateral

**Status:** built and run on Signet against two Bitcoin Core nodes, stages 1, 2 and 3: funding, refunds, top-ups, renewals, a provider leaving, a move to new key holders, stuck transactions and reorgs. A prototype: not audited, not for real funds.

## The lock

A pool's collateral sits in a Taproot output with no key path (its internal key is a provably unspendable point) and two script paths:

1. **The provider, or its offline backup key, together with the key holders' threshold**: two of three, four of five or six of nine. Every refund, top-up, renewal, release and move uses this path.
2. **The provider, or its backup key, alone, after 26,280 blocks** (about six months) from when the note was made.

There is no path for the key holders alone. The key holders cannot take the coins; the provider cannot take them early.

## Stages

| Stage | Providers in the network | Key holders | Must sign | Pool size |
|---|---|---|---|---|
| 1 | at least 4 | 3 | 2 | exactly 1,000,000 sats |
| 2 | at least 6 | 5 | 4 | exactly 2,000,000 sats |
| 3 | at least 10 | 9 | 6 | at least 2,000,000 sats |

No operator holds two seats, and the pool's provider holds none.

## What can happen to the coins

| Spend | When |
|---|---|
| **Refund** | After a decision for refund and a 144-block round. The provider signed it in advance at 2, 15 and 100 sat/vB, to the payer's committed address, for the whole order; the key holders complete the cheapest that covers the fee rate. A refund no block takes within an hour is replaced by the next level. |
| **Top-up** | The provider's choice, with its own coins, never while a refund waits. |
| **Renewal** | About every four months, so no note's six-month path opens while the pool runs. |
| **Release** | The provider leaves: no new orders, three weeks for appeals, then with nothing open its notes go back to it. |
| **Move** | To new key holders or a higher stage, by leaving the same way, into twenty full notes under the new script in one transaction. Never down a stage. |
| **Six-month path** | Only if the key holders refuse a release. |

What is left after a refund is registered again as the pool, with a smaller limit; below half its stage size it takes no new orders but still pays what it owes.

## Watching Bitcoin

The service checks every pool on two Bitcoin Core nodes, which must agree, and checks again on a timer. A check that could not finish pauses the pool; collateral spent, or the wrong script or amount, halts it. After a reorg, collateral that lost confirmations only pauses the pool for an hour and recent transactions are sent again. Anyone can confirm the collateral on a node of their own with `abslctl check-pool --node-rpc`.

## Limits

- The key holders' threshold together with the provider can sign anything the script allows. That is the trust placed in them.
- Key holders have checking commands for renewals and top-ups, but not yet for refunds, releases and moves ([audit pack](../audit/README.md), section 8).
- A refund already at 100 sat/vB cannot go higher; a reorg deeper than 24 blocks is not seen as one.
- Bitcoin cannot see whether local money was delivered. It enforces only the script.
