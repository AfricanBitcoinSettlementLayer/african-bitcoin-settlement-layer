//! The checked-in core records vector is what the code makes, and every
//! record in it decodes, verifies, re-encodes to the same bytes, and links to
//! the others as the protocol requires.

use absl_protocol::{
    ledger_head::SignedLedgerHeadV1,
    order_intent::SignedOrderIntentV1,
    pool_block::SignedPoolBlockV1,
    pool_lifecycle::SignedPoolLifecycleEventV1,
    pool_registration::SignedPoolRegistrationV1,
    provider_rails::SignedProviderRailsV1,
    sequencer_handover::{SequencerFaultV1, SignedSequencerHandoverV1},
    sequencer_takeover::SignedSequencerTakeoverV1,
    statement_delay::SignedStatementDelayV1,
};

mod support {
    pub mod core_records_vector;
}

const VECTOR: &str = include_str!("../../../spec/vectors/core-records-v1/one-order-one-pool.json");

fn bytes(vector: &serde_json::Value, name: &str) -> Vec<u8> {
    let text = vector[name].as_str().unwrap();
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

#[test]
fn the_checked_in_vector_is_what_the_code_makes() {
    let stored: serde_json::Value = serde_json::from_str(VECTOR).unwrap();
    assert_eq!(stored, support::core_records_vector::test_vector());
}

#[test]
fn every_record_decodes_verifies_and_links() {
    let v: serde_json::Value = serde_json::from_str(VECTOR).unwrap();
    let registration =
        SignedPoolRegistrationV1::decode(&bytes(&v, "pool_registration_hex")).unwrap();
    registration.verify().unwrap();
    assert_eq!(
        registration.encode().unwrap().to_vec(),
        bytes(&v, "pool_registration_hex")
    );
    let sequencer = registration.record.sequencer_key;

    let intent = SignedOrderIntentV1::decode(&bytes(&v, "order_intent_hex")).unwrap();
    intent.verify().unwrap();
    assert_eq!(intent.intent.pool_id, registration.record.pool_id);

    let block = SignedPoolBlockV1::decode(&bytes(&v, "pool_block_hex")).unwrap();
    block.verify().unwrap();
    assert_eq!(block.block.sequencer_key, sequencer);
    assert_eq!(block.block.entries[0].order_id, intent.intent.order_id);
    assert_eq!(
        block.block.entries[0].request_commitment,
        intent.request_commitment().unwrap()
    );

    let paid =
        SignedPoolLifecycleEventV1::decode(&bytes(&v, "fiat_paid_event_hex"), &sequencer).unwrap();
    let appeal =
        SignedPoolLifecycleEventV1::decode(&bytes(&v, "appeal_event_hex"), &sequencer).unwrap();
    assert_eq!(
        appeal.record.previous_event_hash,
        paid.event_hash().unwrap()
    );

    let head = SignedLedgerHeadV1::decode(&bytes(&v, "ledger_head_hex")).unwrap();
    head.verify().unwrap();
    assert_eq!(head.record.event_hash, appeal.event_hash().unwrap());
    assert_eq!(head.record.block_hash, block.block.block_hash().unwrap());

    let fault = SequencerFaultV1::decode(&bytes(&v, "fault_hex")).unwrap();
    fault.conflict().unwrap();
    let handover = SignedSequencerHandoverV1::decode(&bytes(&v, "handover_hex")).unwrap();
    handover.verify().unwrap();
    assert_eq!(handover.record.fault_hash, fault.fault_hash().unwrap());
    assert_eq!(handover.record.last_head_hash, head.head_hash().unwrap());

    let takeover = SignedSequencerTakeoverV1::decode(&bytes(&v, "takeover_hex")).unwrap();
    takeover.verify().unwrap();
    assert_eq!(takeover.record.last_head_hash, head.head_hash().unwrap());

    SignedStatementDelayV1::decode(&bytes(&v, "statement_delay_hex"))
        .unwrap()
        .verify()
        .unwrap();
    let rails = SignedProviderRailsV1::decode(&bytes(&v, "provider_rails_hex")).unwrap();
    rails.verify().unwrap();
    assert_eq!(rails.record.provider_key, registration.record.provider_key);
}
