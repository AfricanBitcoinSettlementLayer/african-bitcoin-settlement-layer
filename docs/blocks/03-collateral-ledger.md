# Block 3 — Collateral capacity and the open ledger

**Status:** built and run on Signet, stages 1, 2 and 3. A prototype: not audited, not for real funds.

## Every order is backed in full

A pool's collateral, less a fee reserve the provider keeps back, is its **net base**. An order may use at most a quarter of it, all open orders at most half, and one business at most a quarter. An order that does not fit in full is refused; it is never half covered.

```text
collateral          1,000,000 sats   (a stage-1 pool)
fee reserve           166,400 sats   (the provider's buffer)
net base              833,600 sats
largest order         208,400 sats   (a quarter)
all open orders       416,800 sats   (a half)
```

The pool is held as **twenty equal notes**. Each accepted order is given its own notes, with room for its refund's fee, so a refund never competes with another order for the same coins. The refunds are signed in advance at up to 100 sat/vB, so while the Bitcoin nodes report fees above 50 sat/vB, which leaves no room for a bump, the pool takes no new orders.

## The open ledger

Orders wait in a queue per pool. Once a minute the sequencer makes a block that accepts or refuses each one, and signs it. For a pool with key holders, the block counts only when enough of them have signed it too (two of three, four of five, six of nine). A key holder signs only a block that follows the one before and answers every order it saw waiting for more than two minutes; a payer whose order the service ignores can send it to a key holder.

The same block signatures pin the order events and the judging log, so the record the key holders signed cannot be changed afterwards.

## Checking it

`abslctl check-pool`, or the TypeScript checker, replays a pool's whole public record with no key and no trust in the service: every block, every number in it, every key holder signature and every event. With a Bitcoin node of its own, the Rust checker also confirms the collateral is unspent and locked to the right script.

## Limits

- One sequencer orders everything. The key holders and the checkers make cheating visible and stop the pool's blocks; they do not replace the sequencer.
- A payer registration is the registrar's word on who is one business. Limits per business are only as good as that.
