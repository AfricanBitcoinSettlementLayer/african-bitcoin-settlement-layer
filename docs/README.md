# ABSL documentation

**Updated:** 27 December 2026. [`STATUS.md`](../STATUS.md) is the newest page; if any page here says something different, STATUS.md is right.

## For readers

- [What is ABSL?](01-what-is-absl.md)
- [The building blocks](blocks/README.md), one page each
- [Architecture and status](architecture-and-status.md)

## For reviewers

- [The audit pack](audit/README.md): what to review, every way a sat can leave the collateral, the threats and what ABSL does not protect
- [Every rule the code enforces](../spec/ABSL_IMPLEMENTED_RULEBOOK.md)
- [Record formats](../spec/schemas/README.md) and [test files](../spec/vectors/README.md)

## For providers

- [A provider's first pool](provider-first-pool.md): keys, collateral, key holders, opening the pool, and what to do while it runs

## For engineers and operators

- [Architecture: engineering view](ABSL_CURRENT_ARCHITECTURE.md): programs, timers, data and trust boundaries
- [What tests cover what](ABSL_CODEBASE_AS_BUILT.md)
- [The sequencer service](ABSL_SEQUENCER_REFERENCE.md): settings and every route
- [Running ABSL on a private Signet](ABSL_SIGNET_LIVE_RUN.md) and [the Bitcoin Core nodes](ABSL_LOCAL_BITCOIN_CORE.md), with [troubleshooting](troubleshooting.md)
- Engineering notes per block: [judging](ABSL_BLOCK5_DISPUTE_ENGINE.md), [the case record](ABSL_BLOCK6_CASE_SERVICE.md), [Bitcoin collateral](ABSL_BLOCK7_BITCOIN.md)
- [The build plan](ABSL_OPEN_LEDGER_BLOCK_PLAN.md)

## History

Kept as the record of how decisions were made; each says at its top what has changed since.

- [Design notes, 16 December 2026](ABSL_DESIGN_NOTES_2026-12-16.md)
- [Security work order, gaps G1 to G8](ABSL_RUST_NODE_SECURITY_DECISIONS.md)
- [Implementation baseline v0.1](../spec/IMPLEMENTATION_BASELINE_v0.1.md)
- [Project overview draft](../ABSL_PROJECT_OVERVIEW_DRAFT.md)
