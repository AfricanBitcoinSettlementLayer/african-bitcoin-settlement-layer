# Block 7 — Bitcoin collateral: engineering notes

**Updated:** 27 December 2026. **Status:** built and run on a private Signet against two Bitcoin Core nodes, stages 1, 2 and 3. Not audited, not for real funds. The reader version is [`blocks/07-bitcoin-collateral.md`](blocks/07-bitcoin-collateral.md).

## The script

`crates/absl-adapters/src/bitcoin_script.rs` and `bitcoin_descriptor.rs` (`build_block7_state_descriptors_v1`).

- **Key profile** (`Block7KeyProfileV1`): the provider's key, its backup key, and the seats' committee keys in seat order. The threshold comes from `committee_threshold`: 2 of 3, 4 of 5, 6 of 9.
- **Internal key:** a NUMS point tweaked by a public random value (`nums_tweak`), so there is no key path.
- **Leaf 1:** the provider's key, or its backup key, and the committee threshold.
- **Leaf 2:** the provider's key, or its backup key, alone after `C_PROVIDER_RECOVERY_CSV_DELAY_BLOCKS` = 26,280 blocks.
- No leaf lets the committee spend alone. The earlier exit states E and F, which had one, were removed on 20 December 2026.

Every signer (provider commands, key holders' renewal and top-up commands, the checker) rebuilds the descriptor from the public keys and compares the script, so none trusts a script the service hands over.

## Notes and transactions

- A pool is twenty equal notes (`NOTES_PER_POOL`), one Taproot output each, all in one funding transaction.
- `note_refund.rs`: each accepted order is given notes covering its amount and its refund's fee at 100 sat/vB. Before any invoice, the provider signs the order's refund at 2, 15 and 100 sat/vB to the payer's committed script.
- `bitcoin_tx.rs`: fixed-shape transactions and their checks (amounts, outputs, fee taken from the right place).
- `sequencer.rs` and `sequencer/`: the refund round (`REFUND_ROUND_BLOCKS` = 144), fee bumps (`fee_bump.rs`, after `ABSL_FEE_BUMP_AFTER_SECS`, one hour), top-ups (`top_up.rs`), renewals (`renewal.rs`, due at 17,520 blocks, no new orders at 21,900), exits (`exit.rs`, three-week window), moves (`pool_move.rs`), and successor pools after each.
- Only `SIGHASH_DEFAULT` or `SIGHASH_ALL` is accepted (`validate_fixed_template_sighash`).

## Watching Bitcoin

`crates/absl-adapters/src/bitcoin_core.rs`:

- Two Bitcoin Core nodes on loopback, read with cookie auth. Both must agree on the chain (Signet genesis), the tip, and every output: script, value, unspent and at least six confirmations.
- Spends are found with `gettxspendingprevout` (`txospenderindex`). A check that could not finish pauses a pool; a finding (spent, wrong script or amount) halts it.
- The service remembers its last 24 blocks. When one leaves the chain, for `ABSL_REORG_GRACE_SECS` (one hour) lost confirmations only pause the pool, and collateral transactions of the last two days are sent again.
- `read_call` exposes only `getblockheader`, `getrawtransaction`, `getblockchaininfo` and `gettxout` to the checker.

`GET /v1/pools/{pool}/collateral` publishes the key profile, `nums_tweak`, outpoints and minimum confirmations, or the successor pool once the coins have moved. `abslctl check-pool --node-rpc` rebuilds the script from it and checks each coin on the checker's own node.

## Tests

`crates/absl-adapters/tests/block7_script.rs`, `block7_tx.rs`, `block7_bitcoin_core.rs`, `block7_collateral_registry.rs`, `note_refund.rs`, `committee_pool_opening.rs`, and the sequencer's own tests. The Signet run ([`ABSL_SIGNET_LIVE_RUN.md`](ABSL_SIGNET_LIVE_RUN.md)) has both nodes check every script and signature for real.

## Open

- Key holders have no checking command for refunds and moves ([audit pack](audit/README.md), section 8); releases have `sign-release`.
- A refund already at 100 sat/vB cannot go higher; a stuck top-up or move is sped up only by the provider spending its change.
- Reorgs deeper than 24 blocks are not seen as reorgs.
- Both nodes have only been run by one person.
