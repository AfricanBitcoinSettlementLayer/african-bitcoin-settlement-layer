# ABSL building blocks

The build has ten blocks. Each page says what the block is for, how it works today, how far it is proven, and what it cannot do. [`STATUS.md`](../../STATUS.md) is the newest page; if a block page says something different, STATUS.md is right.

1. [Shared records](01-shared-records.md): every signed record and how it is checked.
2. [Order, invoice and payment](02-order-invoice-payment.md): from the payer's order to a paid invoice.
3. [Collateral capacity and the open ledger](03-collateral-ledger.md): every order backed in full, and blocks the key holders sign.
4. [Paid orders and the appeal window](04-paid-order-lifecycle.md): the 30-minute window and a silent provider.
5. [Judging](05-dispute-rules.md): who judges at each stage, the draw, the clocks; a full refund or none.
6. [An honest case record](06-case-service.md): the judging log the key holders pin.
7. [Bitcoin collateral](07-bitcoin-collateral.md): the lock, the stages, and every way the coins can move.
8. [Blocks 8 to 10](08-10-remaining-blocks.md): the second implementation and SDK, security and operations, and the pilot.

Start with [What is ABSL?](../01-what-is-absl.md) for the plain-language version, or [Architecture and status](../architecture-and-status.md) for the whole system on one page.
