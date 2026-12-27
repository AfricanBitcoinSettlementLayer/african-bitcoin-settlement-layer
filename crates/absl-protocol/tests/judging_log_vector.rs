//! The checked-in judging log vector is what the code makes, and every entry
//! in it decodes, re-encodes to the same bytes and chains to the pinned hash.

use absl_protocol::{
    block_signature::SignedBlockSignatureV1,
    judging_log::{JudgingEntryV1, next_log_hash},
};

mod support {
    pub mod judging_log_vector;
}

const VECTOR: &str = include_str!("../../../spec/vectors/judging-log-v1/three-judges.json");

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

#[test]
fn the_checked_in_vector_is_what_the_code_makes() {
    let stored: serde_json::Value = serde_json::from_str(VECTOR).unwrap();
    assert_eq!(stored, support::judging_log_vector::test_vector());
}

#[test]
fn every_entry_decodes_and_the_block_signature_pins_the_log() {
    let stored: serde_json::Value = serde_json::from_str(VECTOR).unwrap();
    let mut hash = [0; 32];
    let entries = stored["entries"].as_array().unwrap();
    for item in entries {
        let bytes = unhex(item["entry_hex"].as_str().unwrap());
        let entry = JudgingEntryV1::decode(&bytes).unwrap();
        assert_eq!(entry.encode().unwrap(), bytes);
        hash = next_log_hash(&hash, &bytes);
        assert_eq!(unhex(item["log_hash"].as_str().unwrap()), hash);
    }
    let signature =
        SignedBlockSignatureV1::decode(&unhex(stored["block_signature_hex"].as_str().unwrap()))
            .unwrap();
    signature.verify().unwrap();
    assert_eq!(signature.record.judging_count, entries.len() as u64);
    assert_eq!(signature.record.judging_hash, hash);
}
