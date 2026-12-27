//! Builds the core records vector; shared by its generator and its test.

#[must_use]
pub fn test_vector() -> serde_json::Value {
    use absl_protocol::{
        evidence::EvidenceParty,
        ledger_head::{LedgerHeadV1, SignedLedgerHeadV1},
        order_intent::{OrderIntentV1, SignedOrderIntentV1},
        pool_block::{PoolBlockDecision, PoolBlockEntryV1, PoolBlockV1, SignedPoolBlockV1},
        pool_lifecycle::{PoolOrderActionKind, PoolOrderActionV1, SignedPoolLifecycleEventV1},
        pool_registration::{PoolOutPointV1, PoolRegistrationV1, SignedPoolRegistrationV1},
        provider_rails::{ListedRail, ProviderRailsV1, RailProof, SignedProviderRailsV1},
        sequencer_handover::{SequencerFaultV1, SequencerHandoverV1, SignedSequencerHandoverV1},
        sequencer_takeover::{SequencerTakeoverV1, SignedSequencerTakeoverV1},
        statement_delay::{SignedStatementDelayV1, StatementDelayV1},
    };
    use secp256k1::{Keypair, Secp256k1, SecretKey, XOnlyPublicKey};
    let secret = |byte: u8| SecretKey::from_slice(&[byte; 32]).expect("fixed test key");
    let key = |byte: u8| {
        XOnlyPublicKey::from_keypair(&Keypair::from_secret_key(&Secp256k1::new(), &secret(byte)))
            .0
            .serialize()
    };
    let hex = |bytes: &[u8]| {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let (sequencer, provider, payer, committee, standby) = (3_u8, 4_u8, 5_u8, 6_u8, 10_u8);
    let chain = [1; 32];
    let at = 1_800_000_000_u64;

    // A pool of twenty notes from one funding transaction.
    let outpoints: Vec<PoolOutPointV1> = (0..20)
        .map(|vout| PoolOutPointV1 {
            txid: [0x5a; 32],
            vout,
        })
        .collect();
    let outpoint_set_commitment =
        PoolRegistrationV1::outpoint_set_commitment(&outpoints).expect("outpoints");
    let policy = [0x6b; 32];
    let pool_id = PoolRegistrationV1::derive_pool_id(
        &chain,
        &key(provider),
        &policy,
        &outpoint_set_commitment,
    );
    let registration = SignedPoolRegistrationV1::sign(
        PoolRegistrationV1 {
            chain_genesis_hash: chain,
            pool_id,
            provider_key: key(provider),
            collateral_policy_hash: policy,
            outpoint_set_commitment,
            collateral_verification_ref: [0x7c; 32],
            collateral_sats: 1_000_000,
            fee_reserve_sats: 166_400,
            aggregate_cap_sats: 416_800,
            sequencer_key: key(sequencer),
            registry_sequence: 1,
            previous_registration_hash: [0; 32],
        },
        &secret(sequencer),
    )
    .expect("registration");

    let order_id = [0x22; 32];
    let intent = SignedOrderIntentV1::sign(
        OrderIntentV1 {
            chain_genesis_hash: chain,
            pool_id,
            order_id,
            sats_amount: 50_000,
            refund_commitment: [0x8d; 32],
            wallet_nonce: [0x9e; 32],
        },
        at,
        at + 180,
        &secret(payer),
    )
    .expect("intent");
    let request_commitment = intent.request_commitment().expect("request commitment");

    let block = SignedPoolBlockV1::sign(
        PoolBlockV1 {
            chain_genesis_hash: chain,
            pool_id,
            sequencer_key: key(sequencer),
            sequence: 1,
            previous_block_hash: [0; 32],
            window_start: at + 60,
            committed_at: at + 60,
            net_base_sats: 833_600,
            aggregate_cap_sats: 416_800,
            active_exposure_before: 0,
            active_exposure_after: 50_000,
            available_after_sats: 366_800,
            unencumbered_after_sats: 783_600,
            entries: vec![PoolBlockEntryV1 {
                queue_sequence: 1,
                order_id,
                sats_amount: 50_000,
                request_commitment,
                decision: PoolBlockDecision::Accepted,
            }],
        },
        &secret(sequencer),
    )
    .expect("block");
    let block_hash = block.block.block_hash().expect("block hash");

    let fiat_paid = PoolOrderActionV1::sign(
        chain,
        pool_id,
        1,
        1,
        order_id,
        50_000,
        request_commitment,
        PoolOrderActionKind::FiatPaid,
        &secret(provider),
    )
    .expect("fiat paid");
    let event =
        SignedPoolLifecycleEventV1::sign(fiat_paid, 1, [0; 32], at + 900, &secret(sequencer))
            .expect("event");
    let appeal = PoolOrderActionV1::sign(
        chain,
        pool_id,
        1,
        1,
        order_id,
        50_000,
        request_commitment,
        PoolOrderActionKind::Appeal,
        &secret(payer),
    )
    .expect("appeal");
    let appeal_event = SignedPoolLifecycleEventV1::sign(
        appeal,
        2,
        event.event_hash().expect("event hash"),
        at + 1_200,
        &secret(sequencer),
    )
    .expect("appeal event");

    let head = |event_count: u64, event_hash: [u8; 32], issued_at: u64| {
        SignedLedgerHeadV1::sign(
            LedgerHeadV1 {
                chain_genesis_hash: chain,
                pool_id,
                sequencer_key: key(sequencer),
                block_sequence: 1,
                block_hash,
                event_count,
                event_hash,
                judge_list_count: 0,
                judge_lists_commitment: [0; 32],
                chain_height: 500,
                issued_at,
            },
            &secret(sequencer),
        )
        .expect("head")
    };
    let first_head = head(
        2,
        appeal_event.event_hash().expect("event hash"),
        at + 1_300,
    );
    // A second head at the same point of the record that names another event:
    // both cannot be true.
    let second_head = head(2, [0xee; 32], at + 1_310);
    let fault = SequencerFaultV1::new(first_head.clone(), second_head).expect("fault");
    let handover = SignedSequencerHandoverV1::sign(
        SequencerHandoverV1 {
            chain_genesis_hash: chain,
            pool_id,
            old_sequencer_key: key(sequencer),
            new_sequencer_key: key(standby),
            fault_hash: fault.fault_hash().expect("fault hash"),
            last_head_hash: first_head.head_hash().expect("head hash"),
            committee_key: key(committee),
            issued_at: at + 2_000,
        },
        &secret(committee),
    )
    .expect("handover");
    let takeover = SignedSequencerTakeoverV1::sign(
        SequencerTakeoverV1 {
            chain_genesis_hash: chain,
            pool_id,
            old_sequencer_key: key(sequencer),
            new_sequencer_key: key(standby),
            last_head_hash: first_head.head_hash().expect("head hash"),
            committee_key: key(committee),
            last_seen_alive_at: at + 1_400,
            silence_seconds: 600,
            issued_at: at + 2_100,
        },
        &secret(committee),
    )
    .expect("takeover");
    let delay = SignedStatementDelayV1::sign(
        StatementDelayV1 {
            chain_genesis_hash: chain,
            pool_id,
            order_id,
            round: 1,
            party: EvidenceParty::Payer,
            party_key: key(payer),
            requested_at: at + 1_500,
            issued_at: at + 1_600,
        },
        &secret(payer),
    )
    .expect("statement delay");
    let rails = SignedProviderRailsV1::sign(
        ProviderRailsV1 {
            chain_genesis_hash: chain,
            provider_key: key(provider),
            sequence: 1,
            issued_at: at - 3_600,
            rails: vec![
                ListedRail {
                    name: "mobile-money".to_owned(),
                    currency: *b"TZS",
                    proof: RailProof::OperatorStatement,
                },
                ListedRail {
                    name: "bank-transfer".to_owned(),
                    currency: *b"KES",
                    proof: RailProof::BankStatement,
                },
            ],
        },
        &secret(provider),
    )
    .expect("rails");

    serde_json::json!({
        "status": "self-generated-draft",
        "test_only_secret_bytes": {
            "sequencer": sequencer, "provider": provider, "payer": payer,
            "committee": committee, "standby": standby
        },
        "pool_registration_hex": hex(&registration.encode().expect("registration")),
        "order_intent_hex": hex(&intent.encode().expect("intent")),
        "pool_block_hex": hex(&block.encode().expect("block")),
        "fiat_paid_event_hex": hex(&event.encode().expect("event")),
        "appeal_event_hex": hex(&appeal_event.encode().expect("appeal event")),
        "ledger_head_hex": hex(&first_head.encode().expect("head")),
        "fault_hex": hex(&fault.encode().expect("fault")),
        "handover_hex": hex(&handover.encode().expect("handover")),
        "takeover_hex": hex(&takeover.encode().expect("takeover")),
        "statement_delay_hex": hex(&delay.encode().expect("statement delay")),
        "provider_rails_hex": hex(&rails.encode().expect("rails")),
    })
}
