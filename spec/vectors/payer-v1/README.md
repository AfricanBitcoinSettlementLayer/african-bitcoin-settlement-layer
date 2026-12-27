# payer-v1

`one-order.json`: everything a payer's wallet signs, checks or seals for one
order, from fixed test keys (each secret is 32 copies of one byte). Signing
is deterministic (BIP340, zero auxiliary randomness), so another
implementation must produce exactly these bytes.

Made by `cargo run -p absl-adapters --example generate_payer_vector`;
`crates/absl-adapters/tests/payer_vector.rs` checks it is current, and
`clients/absl-payer-ts` reproduces it.
