# Acting on a decision: closing the order and paying the refund (working draft)

**Status:** built and run on a private Signet (updated 27 December 2026). Not ratified, not audited, not for real funds.

**Why it exists.** `judge-vote-v1.md` ends with a signed decision. This document says what the sequencer does with it. There are two outcomes and nothing in between: no refund, or a refund of the order's full sats principal.

## 1. No refund

The sequencer appends a signed release event for the order to the pool's ledger. The order is closed and its capacity is free for new orders. It still counts as an appeal in the provider's public record.

A release of an appealed order is accepted only when a signed no-refund decision for that order exists. Replaying the ledger applies the same rule.

## 2. When key holders rule on a refund

A refund has to be signed by the pool's key holders: 2 of 3, 4 of 5 or 6 of 9. A ruling of no refund needs nothing signed, so a majority is enough. For a refund the rule is:

1. If at least as many key holders vote for the refund as must sign it, the refund is decided. Those who voted for it can sign it themselves.
2. If a refund has a majority but can no longer reach that number in the round, the first vote is closed and opened to view, and every key holder votes a second time with a fresh 12 hours.
3. If the second vote again gives a refund a majority but too few supporters, the ruling stands and **binds every key holder to sign**, whichever way it voted.

At stage 1 the majority and the signing number are both two, so there is never a second vote. Outside judges hold no keys; their majority decides, and the key holders are bound to carry it out.

## 3. The refund destination

When the payer placed the order, its signed intent carried a commitment to a refund script. To be refunded the payer reveals the script and its salt with that signed intent (`POST /v1/pools/{pool_id}/orders/{order_id}/refund-destination`). The sequencer accepts it only if the three open the commitment of the accepted order. The destination therefore cannot be changed after the dispute, by anyone.

## 4. The refund transaction

The refund is the one the provider signed in advance, before any invoice was shown, at 2, 15 and 100 sat/vB, from the order's own notes to the payer's committed script, for the order's full principal. Its exact shape is in [`note-refunds-v1.md`](note-refunds-v1.md).

When a refund is decided and its destination revealed, a round of **144 blocks** begins. When it ends, the service puts out the cheapest level whose rate is at least the fee rate both nodes report. Refunds of one pool are paid one after another. A refund no block takes within an hour is replaced by the next level.

The transaction, its inputs' previous outputs and the messages to sign are public at `GET /v1/pools/{pool_id}/orders/{order_id}/refund`.

## 5. Signing

The provider's signatures are already on every input. A key holder signs each input with its committee key and posts them (`POST .../refund/signatures`). The service accepts a signature only if it is a valid BIP340 signature, by a committee key seated on the pool, over that input. With the threshold held, it attaches the witnesses and publishes the finished transaction.

A key holder that does not sign within 12 hours is held: its own pools refuse new orders until it signs or the refund is fully signed. Open orders are never touched.

Key holders today sign the messages the service shows; a command that rebuilds the refund from the public record before signing is not built yet ([audit pack](../../docs/audit/README.md), section 8).

## 6. Broadcast and confirmation

The service sends the finished refund to both nodes once. When both show it **six blocks deep**, it appends a signed release for the order, which is closed as refunded, and the leftover notes are registered as the successor pool ([`pool-succession-v1.md`](pool-succession-v1.md)). If the nodes show the notes spent by something else, nothing is sent, the pool is halted, and a person must act. After a reorg the refund is sent again.

## What is proven

The Signet run pays a refund on Bitcoin at stages 1 and 3, both nodes checking every script and signature. Tests check that a refund is invalid with one signature fewer, and that the signatures stop being valid if the payer is paid one sat less or the coins sent elsewhere.

Not built: a checking command for key holders; a refund above 100 sat/vB.
