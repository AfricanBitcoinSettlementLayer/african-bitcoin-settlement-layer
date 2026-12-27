# Developer scripts

Empty for now. The test files in `spec/vectors/` are made by Rust examples: `crates/absl-protocol/examples/generate_*.rs` (for example `cargo run -p absl-protocol --example generate_core_records_vector`) and `cargo run -p absl-adapters --example generate_payer_vector`. For the newest files a test fails if a checked-in file and its generator differ.
