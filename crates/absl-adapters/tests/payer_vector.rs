//! The payer vector checked in is the one this code makes.

#[path = "support/payer_vector.rs"]
mod payer_vector;

#[test]
fn the_payer_vector_is_current() {
    let checked_in: serde_json::Value = serde_json::from_str(include_str!(
        "../../../spec/vectors/payer-v1/one-order.json"
    ))
    .expect("vector json");
    assert_eq!(
        checked_in,
        payer_vector::test_vector(),
        "run: cargo run -p absl-adapters --example generate_payer_vector"
    );
}
