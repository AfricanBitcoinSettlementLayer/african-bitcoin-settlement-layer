//! Emit a deterministic test-only vector of the core signed records: pool
//! registration, order intent, pool block, two order events, a ledger head,
//! a fault proof, a handover approval, a takeover confirmation, a late
//! statement note and a provider's rails list.
//!
//! Usage: `cargo run -p absl-protocol --example generate_core_records_vector`.
//! The private keys are public test data.

#[path = "../tests/support/core_records_vector.rs"]
mod vector;

fn main() {
    println!(
        "{}",
        serde_json::to_string_pretty(&vector::test_vector()).expect("the vector is plain JSON")
    );
}
