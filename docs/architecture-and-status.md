# ABSL architecture and status

**Updated:** 27 December 2026. The whole system on one page. [`STATUS.md`](../STATUS.md) has the detail of what is proven where; [the rulebook](../spec/ABSL_IMPLEMENTED_RULEBOOK.md) has every rule.

## The parts

```text
 Payer's wallet ──order──▶ Sequencer ◀──report "paid"── Provider
   (payer SDK)              │  one-minute blocks        (abslctl provider commands)
        ▲                   │  private relay
        │ invoice, offer    │  judging log
        └───────────────────┤
                            ▼
                  Key holders (3, 5 or 9)          Two Bitcoin Core nodes
                  sign each block, pin events      watch the collateral,
                  and the judging log; judge        carry refunds and other
                  at stage 1; complete refunds      spends
                            │
                            ▼
                  Anyone: abslctl check-pool, or the TypeScript checker,
                  replays the public record with no key and no trust
```

- **The sequencer** (`absl-sequencerd`) orders orders and events for each pool into signed blocks, runs the private relay between payer and provider, keeps the judging log, and puts refunds out on Bitcoin.
- **The key holders** (`abslctl sign-blocks`, `witness-head`, `keyholder-watch`) sign each block only if it follows the last, answers every order and appeal they saw, and pins the order events and judging log as they saw them. They countersign the sequencer's heads, so two records cannot both be shown.
- **The collateral** is a Taproot output per note, twenty notes a pool, spendable only by the provider with the key holders' threshold, or by the provider alone after about six months.
- **Standbys** copy each pool's record and carry it on if the sequencer is silent for ten minutes and the key holders confirm it.
- **Checkers** replay everything: the Rust `abslctl check-pool`, which can also ask its own Bitcoin node, and the TypeScript checker written from the specs.

## An order's life

| Step | Who | Proven |
|---|---|---|
| Order accepted in a block, backed in full | Payer, sequencer, key holders | Signet |
| Refund signed in advance, before any invoice | Provider | Signet |
| Invoice read and checked, offer signed and accepted | Provider, sequencer, payer | Signet, with the run playing the Lightning node |
| "Paid" report, 30-minute appeal window | Provider, payer | Signet |
| Judging: key holders at stage 1, three or five drawn payers at stages 2 and 3; full refund or none | Judges | Signet |
| Refund on Bitcoin after a 144-block round | Key holders, sequencer | Signet |

## Status in short

- **Built and run on Signet:** blocks 1 to 7, and the Signet part of block 10.
- **Built and tested, not yet run against a service:** the payer SDK.
- **Next:** Lightning (LNURL-pay with LUD-21 verify), checking commands for key holders on refunds, releases and moves, and a guide for a provider's first pool.
- **Then:** testing with real payers and providers, an outside audit, and a small capped pilot.

## What ABSL cannot promise

A signed record shows who signed, not that they told the truth. ABSL cannot see whether local money was delivered; judges decide on the two statements. Collateral is real only as far as the Bitcoin nodes show it. One sequencer orders the record: the key holders and the checkers make cheating visible and stop the pool's blocks, but they do not replace it. Who is one business rests on the registrar, which today is the sequencer.
