# Block 4 — Paid orders and the appeal window

**Status:** built and run on Signet, stages 1, 2 and 3. A prototype: not audited, not for real funds.

## The clock

1. The provider signs a "paid" report for the order. The sequencer writes it into the record as an event, at the time it saw it.
2. The payer has **30 minutes** from then to appeal.
3. With no appeal, the order is released after 30 minutes, and its notes back new orders again.
4. With an appeal, the order stays fully reserved until it is judged (Blocks 5 and 6).
5. If the provider reports nothing, the payer may appeal **55 minutes** after the order was accepted (10 minutes of invoice plus the longest delivery window), and the provider can no longer report it paid.

## Example

A 50,000-sat order is accepted at 10:00. The provider reports it paid at 10:12. The payer can appeal until 10:42. If it appeals at 10:30, the 50,000 sats stay reserved and the case goes to the judges. If it does not, the order is released at 10:42.

## Keeping the times honest

The pool's key holders pin the order events in every block they sign, and sign only if each new event is dated within 150 seconds of when they saw it, and no appeal they hold is missing or overridden. A payer whose appeal the service does not record sends it to a key holder, who hands it on.

## Limits

A "paid" report is the provider's word, not proof. The appeal is the payer's way to dispute it, and the judges decide.
