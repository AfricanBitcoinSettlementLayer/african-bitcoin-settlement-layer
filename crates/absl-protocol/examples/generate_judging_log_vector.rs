//! Emit a deterministic test-only ABSL-JLOG/1 judging log and the
//! ABSL-BLOCKSIGN/1 key-holder signature that pins it: a draw of three
//! judges, both sides' statement records, the deadline that moved, three
//! votes and the decision.
//!
//! Usage: `cargo run -p absl-protocol --example generate_judging_log_vector`.
//! The private keys are public test data.

#[path = "../tests/support/judging_log_vector.rs"]
mod vector;

fn main() {
    println!(
        "{}",
        serde_json::to_string_pretty(&vector::test_vector()).expect("the vector is plain JSON")
    );
}
