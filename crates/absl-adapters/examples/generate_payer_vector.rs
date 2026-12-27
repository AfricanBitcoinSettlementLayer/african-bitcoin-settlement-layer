//! Writes spec/vectors/payer-v1/one-order.json.

#[path = "../tests/support/payer_vector.rs"]
mod payer_vector;

fn main() {
    let text = serde_json::to_string_pretty(&payer_vector::test_vector()).expect("json") + "\n";
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../spec/vectors/payer-v1/one-order.json"
    );
    std::fs::write(path, text).expect("write the vector");
    println!("wrote {path}");
}
