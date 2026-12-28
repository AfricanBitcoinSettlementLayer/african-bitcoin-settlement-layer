# Blocks 8 to 10 — Second implementation, security and operations, the pilot

## Block 8 — A second implementation and the SDK

**Status:** started. Built and tested:

- `clients/absl-verify-ts`: a record checker in TypeScript, written from the specs and sharing no code with the Rust. It reads every record, checks every signature and replays a whole pool. It agrees with the Rust checker on every test file and every saved pool record.
- `clients/absl-payer-ts`: a payer SDK in TypeScript. It signs the order, checks the provider's package, the invoice and the offer before paying, appeals, proves payment, seals statements to the judges and votes. Everything it signs is byte for byte what the Rust makes.

Built since: `abslctl` commands for every provider step in the [provider guide](../provider-first-pool.md) except moving up a stage. Not built: a provider SDK outside `abslctl`, and an implementation by someone outside the project. Both TypeScript packages are by the same project as the Rust; they are a second reading of the specs, not an outside review.

## Block 9 — Security and operations

**Status:** mostly built.

Built: TLS and request limits on the service, every changing request signed by the party it speaks for, key files locked by a passphrase that can be typed at the terminal, backups and restores of the running ledger, a watchdog, standby sequencers that take over a silent one, and proofs that freeze a sequencer caught signing two records. An [audit pack](../audit/README.md) sets out what to review and the threats.

Left: checking commands for key holders on refunds and moves; backups kept off the machine on a schedule; splitting keys into shares (optional); the outside audit itself.

## Block 10 — Testnet and pilot

**Status:** the Signet part is done; Lightning and the pilot are not.

Done: the whole lifecycle on a private Signet against two Bitcoin Core nodes, at stages 1, 2 and 3 ([run guide](../ABSL_SIGNET_LIVE_RUN.md)).

Left, in order: connecting Lightning (LNURL-pay with LUD-21 verify), testing with real payers and providers on test networks, the outside audit, then a small pilot with a low cap. No real funds before the audit and the pilot decision.
