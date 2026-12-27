//! Builds the payer vector: every record a payer's wallet signs, checks or
//! seals for one order, from fixed test keys. Shared by its generator and its
//! test, so the file checked in is what this code makes.

#[must_use]
#[allow(clippy::too_many_lines, clippy::format_collect)]
pub fn test_vector() -> serde_json::Value {
    use absl_adapters::bolt11::{InvoiceNetwork, sign_invoice};
    use absl_protocol::{
        evidence::{EvidenceParty, EvidenceV1, SignedEvidenceV1, seal_context, seal_statement},
        fiat_offer::{
            DeliveryClass, DeliveryKind, FiatOfferV1, SignedFiatOfferV1, rail_id,
            recipient_commitment,
        },
        invoice_binding::{InvoiceBindingV1, SignedInvoiceBindingV1},
        judge_vote::{JudgeOutcome, JudgeVoteV1, SignedJudgeVoteV1},
        order_intent::{OrderIntentV1, SignedOrderIntentV1},
        payer_registration::{PayerRegistrationV1, SignedPayerRegistrationV1},
        pool_block::{PoolBlockDecision, PoolBlockEntryV1, PoolBlockV1, SignedPoolBlockV1},
        pool_lifecycle::{PoolOrderActionKind, PoolOrderActionV1},
        pool_registration::{PoolOutPointV1, PoolRegistrationV1, SignedPoolRegistrationV1},
        refund::refund_commitment,
        relay_access::{RelayAccessV1, SignedRelayAccessV1},
        terms::TermsV2,
    };
    use secp256k1::{Keypair, PublicKey, Secp256k1, SecretKey, XOnlyPublicKey};
    use serde_json::json;
    use sha2::{Digest, Sha256};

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
    let (sequencer, provider, payer, node, judge_a, judge_b, judge_c, seal_key) =
        (3_u8, 4_u8, 5_u8, 7_u8, 11_u8, 12_u8, 13_u8, 14_u8);
    let chain = [1; 32];
    let at = 1_800_000_000_u64;
    let sats = 50_000_u64;

    // The pool.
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

    // The payer's registration: the payer signs, then the registrar.
    let payer_registration = SignedPayerRegistrationV1::sign(
        PayerRegistrationV1 {
            chain_genesis_hash: chain,
            payer_key: key(payer),
            registrar_key: key(sequencer),
            identity_commitment: [0x1d; 32],
            affiliated_provider_key: [0; 32],
            registered_at: at - 3_600,
            valid_until: at + 30 * 86_400,
        },
        &secret(payer),
        &secret(sequencer),
    )
    .expect("payer registration");

    // The order: the refund script is committed, not shown.
    let refund_salt = [0x2e; 32];
    let refund_script: Vec<u8> = [&[0x00_u8, 0x14][..], &[0x3f; 20][..]].concat();
    let refund = refund_commitment(&chain, &refund_salt, &refund_script).expect("refund");
    let order_id = [0x22; 32];
    let intent = SignedOrderIntentV1::sign(
        OrderIntentV1 {
            chain_genesis_hash: chain,
            pool_id,
            order_id,
            sats_amount: sats,
            refund_commitment: refund,
            wallet_nonce: [0x9e; 32],
        },
        at,
        at + 150,
        &secret(payer),
    )
    .expect("intent");
    let request_commitment = intent.request_commitment().expect("request commitment");
    let relay_access = SignedRelayAccessV1::sign(
        RelayAccessV1 {
            pool_id,
            order_id,
            party_key: key(payer),
            issued_at: at + 61,
        },
        &secret(payer),
    )
    .expect("relay access");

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
            active_exposure_after: sats,
            available_after_sats: 366_800,
            unencumbered_after_sats: 783_600,
            entries: vec![PoolBlockEntryV1 {
                queue_sequence: 1,
                order_id,
                sats_amount: sats,
                request_commitment,
                decision: PoolBlockDecision::Accepted,
            }],
        },
        &secret(sequencer),
    )
    .expect("block");

    // The provider's invoice and the private Terms that bind it to the order.
    let preimage = [0x44; 32];
    let payment_hash: [u8; 32] = Sha256::digest(preimage).into();
    let invoice_created = at + 70;
    let invoice = sign_invoice(
        InvoiceNetwork::Signet,
        sats,
        invoice_created,
        600,
        payment_hash,
        [0x55; 32],
        "ABSL order",
        &secret(node),
    )
    .expect("invoice");
    let node_id = PublicKey::from_secret_key(&Secp256k1::new(), &secret(node)).serialize();
    let terms = TermsV2 {
        chain_genesis_hash: chain,
        order_id,
        invoice_payment_hash: payment_hash,
        sats_amount: sats,
        invoice_created_at: invoice_created,
        invoice_expiry: invoice_created + 600,
        window_seconds: 900,
        refund_onchain_commit: refund,
        collateral_set_hash: pool_id,
        collateral_policy_hash: policy,
        provider_key_epoch: 1,
        log_key_ref: key(sequencer),
        ln_payee_node_id: node_id,
        parameter_set_hash: [0x6e; 32],
    };
    let binding = SignedInvoiceBindingV1::sign(
        InvoiceBindingV1 {
            chain_genesis_hash: chain,
            pool_id,
            accepted_block_hash: block.block.block_hash().expect("block hash"),
            block_sequence: 1,
            queue_sequence: 1,
            order_id,
            sats_amount: sats,
            request_commitment,
            terms_digest: terms.digest().expect("terms digest"),
            provider_key: key(provider),
        },
        &secret(provider),
    )
    .expect("binding");

    // The provider's fiat offer, and the payer's acceptance of it.
    let rail = rail_id("mobile-money").expect("rail");
    let recipient_salt = [0x66; 32];
    let recipient = b"+255700000001";
    let offer = SignedFiatOfferV1::sign(
        FiatOfferV1 {
            chain_genesis_hash: chain,
            pool_id,
            order_id,
            sats_amount: sats,
            request_commitment,
            terms_digest: terms.digest().expect("terms digest"),
            provider_key: key(provider),
            payer_key: key(payer),
            currency: *b"TZS",
            local_amount_minor: 7_500_000,
            rail_id: rail,
            delivery_kind: DeliveryKind::Money,
            delivery_class: DeliveryClass::Fast,
            delivery_window_seconds: 900,
            recipient_commitment: recipient_commitment(&rail, &recipient_salt, recipient)
                .expect("recipient"),
            issued_at: at + 75,
            expires_at: at + 240,
        },
        &secret(provider),
    )
    .expect("offer");
    let accepted = offer
        .clone()
        .accept(&secret(payer), at + 80)
        .expect("accept");

    // The payer appeals.
    let appeal = PoolOrderActionV1::sign(
        chain,
        pool_id,
        1,
        1,
        order_id,
        sats,
        request_commitment,
        PoolOrderActionKind::Appeal,
        &secret(payer),
    )
    .expect("appeal");

    // The payer's statement, sealed to the three judges of round one.
    let judges = [key(judge_a), key(judge_b), key(judge_c)];
    let statement = b"My mobile money statement shows no deposit for this order".to_vec();
    let context = seal_context(&pool_id, &order_id, 1, EvidenceParty::Payer);
    let sealed = seal_statement(
        &statement,
        &judges,
        &context,
        &secret(seal_key),
        [0x77; 32],
        [0x88; 12],
    )
    .expect("seal");
    let evidence = SignedEvidenceV1::sign(
        EvidenceV1 {
            chain_genesis_hash: chain,
            pool_id,
            order_id,
            round: 1,
            party: EvidenceParty::Payer,
            party_key: key(payer),
            statement_hash: Sha256::digest(&statement).into(),
            bundle_hash: Sha256::digest(&sealed).into(),
            issued_at: at + 2_000,
        },
        &secret(payer),
    )
    .expect("evidence");

    // A payer drawn as an outside judge in another pool's case votes.
    let vote = SignedJudgeVoteV1::sign(
        JudgeVoteV1 {
            chain_genesis_hash: chain,
            pool_id,
            order_id,
            round: 1,
            judge_key: key(judge_a),
            outcome: JudgeOutcome::Refund,
            reasons_commitment: [0x99; 32],
            issued_at: at + 5_000,
        },
        &secret(judge_a),
    )
    .expect("vote");

    json!({
        "status": "test vector, not for production",
        "warning": "every secret here is a fixed test value: 32 copies of one byte",
        "secrets": {
            "sequencer": hex(&[sequencer; 32]),
            "provider": hex(&[provider; 32]),
            "payer": hex(&[payer; 32]),
            "lightning_node": hex(&[node; 32]),
            "judges": [hex(&[judge_a; 32]), hex(&[judge_b; 32]), hex(&[judge_c; 32])],
            "seal_one_time_key": hex(&[seal_key; 32]),
        },
        "chain_genesis_hash": hex(&chain),
        "pool_registration_hex": hex(&registration.encode().expect("encode")),
        "payer_registration": {
            "identity_commitment": hex(&[0x1d; 32]),
            "registered_at": at - 3_600,
            "valid_until": at + 30 * 86_400,
            "signed_hex": hex(&payer_registration.encode().expect("encode")),
        },
        "refund": {
            "salt": hex(&refund_salt),
            "script_pubkey": hex(&refund_script),
            "commitment": hex(&refund),
        },
        "order_intent": {
            "order_id": hex(&order_id),
            "sats_amount": sats,
            "wallet_nonce": hex(&[0x9e; 32]),
            "issued_at": at,
            "expires_at": at + 150,
            "signed_hex": hex(&intent.encode().expect("encode")),
            "request_commitment": hex(&request_commitment),
        },
        "relay_access": {
            "issued_at": at + 61,
            "signed_hex": hex(&relay_access.encode().expect("encode")),
        },
        "pool_block_hex": hex(&block.encode().expect("encode")),
        "package": {
            "invoice_bolt11": invoice.bolt11,
            "payment_preimage": hex(&preimage),
            "terms_hex": hex(&terms.encode().expect("encode")),
            "signed_invoice_binding_hex": hex(&binding.encode().expect("encode")),
            "signed_fiat_offer_hex": hex(&offer.encode().expect("encode")),
        },
        "offer": {
            "rail": "mobile-money",
            "recipient": String::from_utf8(recipient.to_vec()).expect("text"),
            "recipient_salt": hex(&recipient_salt),
            "accepted_at": at + 80,
            "accepted_hex": hex(&accepted.encode().expect("encode")),
        },
        "appeal_hex": hex(&appeal.encode().expect("encode")),
        "evidence": {
            "statement": String::from_utf8(statement).expect("text"),
            "judges": judges.iter().map(|judge| hex(judge)).collect::<Vec<_>>(),
            "content_key": hex(&[0x77; 32]),
            "nonce": hex(&[0x88; 12]),
            "issued_at": at + 2_000,
            "sealed_hex": hex(&sealed),
            "signed_hex": hex(&evidence.encode().expect("encode")),
        },
        "vote": {
            "reasons_commitment": hex(&[0x99; 32]),
            "issued_at": at + 5_000,
            "signed_hex": hex(&vote.encode().expect("encode")),
        },
    })
}
