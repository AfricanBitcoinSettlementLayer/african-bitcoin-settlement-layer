//! Builds the judging log vector; shared by its generator and its test.

/// The checked-in vector `spec/vectors/judging-log-v1/three-judges.json`,
/// rebuilt from its fixed test keys. Signatures are deterministic, so the
/// same bytes come out every time.
#[must_use]
pub fn test_vector() -> serde_json::Value {
    use absl_protocol::{
        block_signature::{BlockSignatureV1, SignedBlockSignatureV1},
        evidence::{EvidenceParty, EvidenceV1, SignedEvidenceV1},
        judge_vote::{
            JudgeDecisionV1, JudgeOutcome, JudgeVoteV1, JudgingBody, SignedJudgeDecisionV1,
            SignedJudgeVoteV1,
        },
        judging_log::{DrawStep, JUDGE_ANSWER_WINDOW_SECONDS, JudgingEntryV1, next_log_hash},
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
    let (chain, pool, order) = ([1; 32], [0x11; 32], [0x22; 32]);
    let (provider, payer, sequencer, committee) = (4_u8, 5_u8, 3_u8, 6_u8);
    let judges_seeds = [7_u8, 8, 9];
    let mut judges: Vec<[u8; 32]> = judges_seeds.iter().map(|seed| key(*seed)).collect();
    judges.sort_unstable();
    let opened = 1_800_000_000_u64;
    let filing = |party: EvidenceParty, seed: u8, at: u64| JudgingEntryV1::Filing {
        filing: SignedEvidenceV1::sign(
            EvidenceV1 {
                chain_genesis_hash: chain,
                pool_id: pool,
                order_id: order,
                round: 1,
                party,
                party_key: key(seed),
                statement_hash: [seed; 32],
                bundle_hash: [seed.wrapping_add(0x40); 32],
                issued_at: at,
            },
            &secret(seed),
        )
        .expect("test filing"),
        filed_at: at,
    };
    let outcomes = [
        JudgeOutcome::Refund,
        JudgeOutcome::NoRefund,
        JudgeOutcome::Refund,
    ];
    let votes: Vec<SignedJudgeVoteV1> = judges_seeds
        .iter()
        .zip(outcomes)
        .enumerate()
        .map(|(index, (seed, outcome))| {
            SignedJudgeVoteV1::sign(
                JudgeVoteV1 {
                    chain_genesis_hash: chain,
                    pool_id: pool,
                    order_id: order,
                    round: 1,
                    judge_key: key(*seed),
                    outcome,
                    reasons_commitment: [0x77; 32],
                    issued_at: opened + 3_600 + index as u64 * 60,
                },
                &secret(*seed),
            )
            .expect("test vote")
        })
        .collect();
    let decision = SignedJudgeDecisionV1::sign(
        JudgeDecisionV1 {
            chain_genesis_hash: chain,
            pool_id: pool,
            order_id: order,
            round: 1,
            body: JudgingBody::OutsideJudges,
            outcome: JudgeOutcome::Refund,
            votes_for: 2,
            panel_size: 3,
            votes_commitment: JudgeDecisionV1::votes_commitment_for(&votes).expect("votes"),
            decided_at: opened + 3_720,
            sequencer_key: key(sequencer),
        },
        &secret(sequencer),
    )
    .expect("test decision");
    let mut entries = vec![
        JudgingEntryV1::Draw {
            order_id: order,
            round: 1,
            step: DrawStep::OutsideJudges,
            entropy: [0x33; 32],
            opened_at: opened,
            deadline: opened + 24 * 3_600,
            judges: judges.clone(),
        },
        filing(EvidenceParty::Provider, provider, opened + 600),
        filing(EvidenceParty::Payer, payer, opened + 1_200),
        JudgingEntryV1::Deadline {
            order_id: order,
            round: 1,
            deadline: opened + 1_200 + JUDGE_ANSWER_WINDOW_SECONDS,
            changed_at: opened + 1_200,
        },
    ];
    for (index, vote) in votes.iter().enumerate() {
        entries.push(JudgingEntryV1::Vote {
            vote: vote.clone(),
            received_at: opened + 3_600 + index as u64 * 60,
        });
    }
    entries.push(JudgingEntryV1::Decision { decision });
    let mut hash = [0; 32];
    let mut listed = Vec::new();
    for entry in &entries {
        let bytes = entry.encode().expect("test entry");
        hash = next_log_hash(&hash, &bytes);
        listed.push(serde_json::json!({"entry_hex": hex(&bytes), "log_hash": hex(&hash)}));
    }
    let signature = SignedBlockSignatureV1::sign(
        BlockSignatureV1 {
            chain_genesis_hash: chain,
            pool_id: pool,
            block_sequence: 4,
            block_hash: [0x44; 32],
            committee_key: key(committee),
            signed_at: opened + 3_780,
            event_count: 3,
            event_hash: [0x55; 32],
            judging_count: entries.len() as u64,
            judging_hash: hash,
        },
        &secret(committee),
    )
    .expect("test block signature");
    serde_json::json!({
        "status": "self-generated-draft",
        "test_only_secret_bytes": {"sequencer": sequencer, "committee": committee, "provider": provider, "payer": payer, "judges": judges_seeds},
        "entries": listed,
        "log_hash": hex(&hash),
        "block_signature_hex": hex(&signature.encode().expect("test block signature")),
    })
}
