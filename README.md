# African Bitcoin Settlement Layer (ABSL)

ABSL is an open protocol, with a prototype in Rust, for settling Bitcoin-to-local-money trades between businesses. A payer sends sats over Lightning; a provider pays local money out on a rail such as mobile money or a bank. The provider has locked Bitcoin collateral first. If the money does not arrive, the payer appeals, judges decide, and a refund in full is paid from the collateral on Bitcoin.

**Last updated:** 27 December 2026.

**Status:** a prototype on a private Signet, Bitcoin's test network. The whole lifecycle, from a pool's funding through an order, an appeal, judging, a refund on Bitcoin, a sequencer fault, a handover and a takeover, runs end to end against two Bitcoin Core nodes with the real services, at stages 1 and 3. With `ABSL_LIVE_LND=1` the runs use two real LND nodes: the order's invoice comes from the provider's LNURL-pay link, the payer's node pays it over a channel, and anyone can confirm the payment at its LUD-21 verify URL. ABSL has not been audited and must not hold real funds.

**What is done and what is left:** [STATUS.md](STATUS.md). It is the newest page; if any other page says something different, STATUS.md is right.

## Who takes part

- A **provider** holds Bitcoin collateral and pays out local money or a service.
- A **payer** is any business that sends sats to a provider: a wallet, an NGO, a remittance or payroll platform, or another provider. There is one payer role and one order path for all of them. People reach ABSL through these businesses.
- **Key holders** (3, 5 or 9 other providers) hold the collateral together with the provider, sign the record block by block, and judge at the first stage.
- A **sequencer** puts everything in order in a signed public record that anyone can check.

## How an order works

1. The payer signs an order for an exact number of sats. The sequencer accepts it in a one-minute block only if the pool's collateral covers the whole amount.
2. Before the payer sees an invoice, the provider signs the order's refund in advance, to an address the payer committed to.
3. The provider signs what it will deliver (amount, currency, rail, recipient), and the payer accepts it and pays the invoice.
4. The provider reports the money paid. The payer has 30 minutes to appeal.
5. On an appeal, judges read both sides' sealed statements and decide: **a full refund or no refund**. A refund is paid from the collateral on Bitcoin.

## Read in order

1. [What ABSL is](docs/01-what-is-absl.md)
2. [The building blocks](docs/blocks/README.md), one page each
3. [Architecture and status](docs/architecture-and-status.md)
4. [Every rule the code enforces](spec/ABSL_IMPLEMENTED_RULEBOOK.md)
5. [The audit pack](docs/audit/README.md), for a security reviewer
6. [A provider's first pool](docs/provider-first-pool.md), for a provider joining

## What is in this repository

| Where | What |
|---|---|
| `crates/`, `apps/` | The Rust prototype: records, capacity and judging rules, the sequencer service, and the `abslctl` commands for operators, providers, key holders and checkers. [CODEBASE.md](CODEBASE.md) |
| `clients/absl-verify-ts/` | A second record checker in TypeScript, written from the specs |
| `clients/absl-payer-ts/` | A payer SDK in TypeScript |
| `spec/` | The byte formats of every record, and test files a second implementation must reproduce |
| `docs/` | Reader pages, the Signet run guide, design notes and the audit pack |

[STRUCTURE.md](STRUCTURE.md) lists every directory.

## Build and test

Rust 1.85 or newer, and Node 22.6 or newer for the TypeScript packages.

```bash
cargo test --workspace
cd clients/absl-verify-ts && npm install && npm test
cd ../absl-payer-ts && npm install && npm test
```

The tests use fixed test keys and stand-in nodes; nothing touches a real network. The run against real Bitcoin Core nodes on Signet is described in [`docs/ABSL_SIGNET_LIVE_RUN.md`](docs/ABSL_SIGNET_LIVE_RUN.md).

## Try it on your machine

With Bitcoin Core 31.0 or newer installed, one command sets up a whole test network on your machine: a fresh private Signet with two nodes, a sequencer, a funded pool with three key holders signing its blocks, and an open order. It then waits, so you can try the commands it prints against it; Enter stops it.

```bash
cargo build -p absl-sequencerd -p abslctl
cargo run -p absl-sequencerd --example signet_daemon_run -- --sandbox
```

See [the sandbox](docs/ABSL_SIGNET_LIVE_RUN.md#the-sandbox), and [Troubleshooting](docs/troubleshooting.md) if a run fails.

## What ABSL cannot prove

ABSL cannot see whether local money was delivered; judges decide on the two sides' statements. A signature shows who signed, not that they told the truth. Collateral is real only as far as the Bitcoin nodes show it. Who is one business, and who is a real provider, rests on the registrar's word.

## Taking part

[CONTRIBUTING.md](CONTRIBUTING.md) says how to give feedback or propose a change; [SECURITY.md](SECURITY.md) says how to report a flaw privately. Licensed under [Apache-2.0](LICENSE).
