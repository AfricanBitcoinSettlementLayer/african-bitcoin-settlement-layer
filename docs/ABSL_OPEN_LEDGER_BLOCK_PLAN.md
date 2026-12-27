# ABSL build plan: blocks 1 to 10

**Updated:** 27 December 2026. The order of the work and where each block stands. [`STATUS.md`](../STATUS.md) has the detail of what is proven where, and [the rulebook](../spec/ABSL_IMPLEMENTED_RULEBOOK.md) every rule. Earlier versions of this plan, and the decisions that led here, are in the repository's history and in the dated design notes.

## The direction

- **Businesses, not people.** The provider is the hub. Payers are businesses (wallets, NGOs, platforms, other providers); people reach ABSL through them. One payer role and one order path for all.
- **Every order backed in full** by collateral the provider locked first, held as twenty notes, each order with its own.
- **A full refund or no refund.** No partial refunds, no conversion from fiat.
- **The provider must sign every spend,** together with a threshold of key holders: two of three, four of five, six of nine as the network grows. Key holders can never spend alone.
- **One sequencer, kept honest.** The key holders sign every block and pin events and the judging log; heads are countersigned; standbys carry a silent sequencer's pools on; anyone can replay the record.
- **Seats are a duty, not paid.** No deposits or bonds for payers.
- **An open protocol.** Any provider joins on the same terms; no provider is named or favoured in the protocol, its documents or its examples.

## The blocks

| # | Block | Where it stands |
|---|---|---|
| 1 | Shared records | Built; test files in `spec/vectors/`; reproduced by a second implementation |
| 2 | Order, invoice and payment | Built and run on Signet, with the run playing the Lightning node |
| 3 | Collateral capacity and the open ledger | Built and run on Signet; key holders sign every block |
| 4 | Paid orders and the appeal window | Built and run on Signet |
| 5 | Judging | Built and run on Signet, stages 1, 2 and 3 |
| 6 | An honest case record | Built and run on Signet, stages 1 and 3 |
| 7 | Bitcoin collateral | Built and run on Signet: refunds, top-ups, renewals, releases, moves, fee bumps, reorgs |
| 8 | Second implementation and SDK | TypeScript checker and payer SDK built and tested; provider SDK and an outside implementation not started |
| 9 | Security and operations | TLS, request limits, signed requests, locked keys, backups, watchdog, standbys and faults built; audit pack written; checking commands for key holders on refunds, releases and moves, and backups kept off the machine, still to do |
| 10 | Testnet and pilot | Signet done; Lightning, testing with real payers and providers, the outside audit and a capped pilot to come |

## Next, in order

1. **A guide for a provider's first pool**: keys, collateral, the service, key holders, backups and what to watch.
2. **Lightning.** Each provider gives an LNURL-pay link with LUD-21 verify; the preimage stays the proof in a dispute. A real Lightning node (LND) in the Signet run.
3. **Checking commands for key holders** on refunds, releases and moves: rebuild each transaction from the public record before signing.
4. **Testing with real payers and providers** on test networks.
5. **An outside audit**, starting from the [audit pack](audit/README.md).
6. **A small pilot with a low cap.** No real funds before the audit and the pilot decision.

## Decided and left for later

- Splitting keys into shares held by different people: an option, not required.
- A registrar separate from the sequencer.
- Trade in the reverse direction (local money to sats).
