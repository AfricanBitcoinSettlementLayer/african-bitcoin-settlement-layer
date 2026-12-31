# What is ABSL?

ABSL means **African Bitcoin Settlement Layer**. It is an open protocol for one kind of trade: a business pays in Bitcoin, and a local provider pays out local money or a service. ABSL makes the provider answer for that payout with Bitcoin collateral.

## Who takes part

- A **provider** is a local business that pays out local money, for example to a mobile money number or a bank account. Before it can take orders it locks Bitcoin as collateral in a pool.
- A **payer** is any business that sends sats to a provider and names who should get the money: a wallet, an NGO, a remittance or payroll platform, or another provider that wants to pay out in a country it does not serve. There is one payer role for all of them. A payer must be registered before it can order.
- **Key holders** are other providers who hold each pool's collateral together with its provider: 3, 5 or 9 of them as the network grows. Every spend of the collateral needs both the provider and enough key holders.
- A **sequencer** puts every order and event in order, in a signed public record anyone can check.

People reach ABSL through these businesses, not directly. If a provider fails to deliver, the payer is refunded in sats; the payer stays responsible to its own users.

## The idea in everyday terms

A wallet wants to send 50,000 sats so that someone in Tanzania gets local money on their phone.

1. The wallet picks a provider and signs an order for 50,000 sats. The sequencer accepts it only if the provider's pool can cover all 50,000 sats; an order is never half covered.
2. Before the wallet sees an invoice, the provider signs a refund of those 50,000 sats in advance, to an address the wallet chose.
3. The provider signs exactly what it will pay out: the amount, the currency, the rail and a hidden reference to the person. The wallet checks it, accepts it and pays the Lightning invoice.
4. The provider pays the person and reports it. The wallet has 30 minutes to say the money never came.
5. If it appeals, judges read both sides' statements, which only they can open, and decide: **a full refund, or no refund**. A refund is paid from the collateral on Bitcoin, using the refund the provider already signed.

## What ABSL adds to finding a provider

A directory or discovery service helps people find a provider. ABSL starts where that ends: a signed order, a check that the collateral covers it, a promise the provider signed, a record of what happened, and a refund paid on Bitcoin when judges rule for it. Finding a provider does not do any of that.

ABSL counts in sats. A refund is the order's sats, not a fiat amount turned back into sats.

## What ABSL is not

ABSL is not a marketplace, a wallet, a bank or the Lightning Network. It cannot see whether local money was delivered: judges decide that from the two sides' statements. A provider's report that it paid is the provider's word. Bitcoin enforces only what the collateral's script says, and that script says every spend needs the provider and enough key holders.

## Where it stands

ABSL runs end to end on a private Signet, Bitcoin's test network, against two real Bitcoin Core nodes: funding a pool, orders, appeals, judging, refunds paid on Bitcoin, top-ups, renewals, a provider leaving, a sequencer caught cheating, and a standby taking over. Lightning runs through two real LND nodes. ABSL has not been audited and must not hold real funds. [STATUS.md](../STATUS.md) has the details; the [block pages](blocks/README.md) explain each part.
