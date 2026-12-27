# Block 2 — Order, invoice and payment

**Status:** built and run on Signet, stages 1, 2 and 3, with the run playing the provider's Lightning node. No real Lightning node is connected yet. A prototype: not audited, not for real funds.

## The order, step by step

1. **The payer signs an order** for an exact number of sats, valid for at most three minutes, committing to a refund address it does not show (`ABSL-SINTENT/1`). Only a registered payer can order.
2. **A block accepts or refuses it,** within about a minute (Block 3). An order waiting for collateral is refused after 90 seconds.
3. **The provider signs the refund in advance,** at 2, 15 and 100 sat/vB, to the payer's committed address, before any invoice is shown.
4. **The provider makes an invoice** payable for at most 10 minutes, and the private Terms that bind it to the accepted order, and signs a fiat offer: the local amount, currency, rail, delivery window and a hidden reference to the person who gets the money. It can only use a rail it has published.
5. **The service reads the invoice itself** and refuses one that does not match the Terms. It passes the package to the payer through a private relay that only the two parties can read.
6. **The payer's wallet checks everything** (the payer SDK does this): the pool is the one the trusted sequencer registered, the block accepted this order, the binding ties the Terms to it, the invoice is the one the Terms name, and the offer pays the person it asked for. Then it accepts the offer and pays.
7. **The provider pays out** and reports it (Block 4). The service refuses the report if the payer never accepted the offer.

## Proof of payment

The payer proves the invoice was paid by showing its preimage: only the provider's node knew it, and the payer's wallet got it by paying. A wrong preimage is refused.

## What is planned for Lightning

Each provider gives an LNURL-pay link with LUD-21 verify, so a payer's wallet can ask the provider's own server whether an invoice settled. The preimage stays the proof in a dispute. This is the next piece of work.

## Limits

- The service sees the relay: the invoice, the Terms and the offer. It cannot read sealed statements.
- Rails are named by the provider; there is no shared registry of rail names yet.
- A payer's appeal is the only check that local money arrived. ABSL cannot see it.
