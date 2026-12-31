# ABSL security work order (gaps G1 to G8)

**Updated:** 27 December 2026. This page set the eight security gates in October 2026. The table below says where each stands now; the rest of the page is the original work order, kept as history. For a review today, start with the [audit pack](audit/README.md).

## Where each gap stands

| Gap | Now |
|---|---|
| G1 — signed orders | Closed in the prototype: short-lived signed orders from registered payers, replay protection, limits per business and a provider's own block list. Who is one business is the registrar's word, and the registrar is the sequencer. |
| G2 — release of reserved collateral | Closed: signed events, the 30-minute window, a silent-provider appeal, and the key holders pinning every event. |
| G3 — the provider's fiat promise | Closed: `ABSL-OFFER/1`, signed by the provider, accepted by the payer before paying, and published rails with their proof. There is no shared registry of rail names. |
| G4 — the refund address | Closed: committed in the order, checked through Terms and binding, and paid by refunds the provider signed in advance to it. |
| G5 — decision to Bitcoin | Closed: a decision for refund leads to the refund signed in advance, completed by the key holders after a 144-block round. Key holders have no checking command for it yet (audit pack, section 8). |
| G6 — collateral checked before it counts | Closed: two nodes, a monitor, pauses and halts, reorg handling, and `check-pool --node-rpc` for anyone. Run on Signet; nodes run by different people not yet. |
| G7 — service security and operations | Mostly closed: TLS, request limits, signed requests, locked keys, backups, a watchdog, standbys and fault proofs. Scheduled off-machine backups are not built. |
| G8 — Lightning | Built: LND over REST with a pinned certificate, the provider's LNURL-pay link with LUD-21 verify, and the payer's node paying over a channel. Open: the LUD-06 metadata check. |

The independent TypeScript verifier this page asked for (section 1) exists in `clients/absl-verify-ts`. The Node.js integration layer it describes was not built: payers use the TypeScript payer SDK, which signs with the payer's own key.

---

## The original work order (October 2026)

## 1. Agreed Rust and Node.js split

### Production path

- Rust is the authoritative production implementation for canonical protocol records, cryptographic signing and verification used by state-changing services, capacity decisions, order transitions, and sequencer commits.
- Rust owns the sequencer database and all atomic ledger changes. Private signing keys remain in the Rust service or its configured key-management boundary; Node.js does not receive private keys.
- Provider and sequencer daemons may expose a narrow local interface to Node.js. Prefer a Unix-domain socket when processes share a host. Use loopback HTTP only where deployment requires it, and protect it with authenticated local access. Do not expose this interface to the public network as part of the prototype.
- Node.js may handle application orchestration, API adaptation, and transport. It must not construct, edit, or sign canonical protocol records. It forwards validated inputs and relays the completed records returned by Rust.

### Independent verification path

- Write a separate TypeScript verifier from the written wire specifications. It must not call Rust, consume Rust-generated logic, or share implementation code with the Rust encoder/verifier.
- Rust and TypeScript must consume the same checked-in valid and invalid vectors. Differential fuzzing should compare accept/reject outcomes and decoded fields; a mismatch fails CI.
- A Rust-to-WASM build may provide a convenient browser/npm verifier, but it is the Rust implementation running in another environment. It does **not** count as the independent TypeScript implementation required for cross-implementation assurance.
- Consider a native Node addon only if measured WASM performance is insufficient. Mobile bindings can reuse Rust after the protocol and interfaces stabilize.

## 2. Security gaps to close before Node integration

The following are protocol and implementation gates. The Node integration must not be used to paper over them.

### G1. Authenticate and bind order intents

The sequencer now requires `SignedOrderIntentV1`: a BIP340 wallet signature binds the chain, pool, order ID, exact sats amount, refund commitment, wallet nonce, issuance time, and expiry. Admission verifies the signature and time window before queueing; a unique `(wallet_key, wallet_nonce)` constraint blocks replay, exact retries are idempotent, and prototype limits bound pending requests per wallet and pool. Accepted/rejected queue outcomes are only final in a signed pool block; queue acknowledgement is not insurance. These controls do not stop Sybil identities, network floods, or IP-level abuse. Those require authenticated public ingress and network-level rate limits before deployment.

### G2. Define safe reservation release

Implemented for the normal paid-order/no-appeal path. `PoolOrderActionV1` binds a provider-signed `FIAT_PAID` report or payer-signed appeal to an accepted block entry. The sequencer appends a sequencer-signed event with a monotonic per-pool sequence, prior-event hash, and sequencer append time. `FIAT_PAID` starts the adopted 30-minute appeal window at append time. A timely payer appeal remains encumbered and cannot be auto-released. Without an appeal, the sequencer worker appends a terminal release at or after the deadline. SQLite uses an immediate transaction for append; future admission blocks reconstruct states from the signed block and lifecycle histories. The provider's `FIAT_PAID` report remains an assertion, not proof of fiat delivery; this short window is an explicit trust/risk choice.

Added 2026-12-14: the appeal window is 30 minutes, and a payer can appeal an order whose provider never reported `FIAT_PAID` once 55 minutes have passed since the accepting block. Still open: appealed-order final resolution, unpaid-invoice terminal expiry, independent payment evidence, and the 14-day late-payment correction plus 24-hour top-up-or-suspend remedy. The invoice timeout alone must never release capacity. Keep exposure if payment is pending, unknown, or possibly in flight. All releases must remain pool-scoped, append-only, linked to the accepted block entry, and verifiable from public history. A provider-local database edit must never release a public reservation.

### G3. Bind the provider's fiat promise before payment

Current Terms and invoice binding do not commit to a complete fiat-delivery promise. Define a versioned private offer/terms record that identifies the fiat amount and currency, quoted rate or fixed amount, delivery method, recipient/destination commitment, delivery deadline, and applicable claim window. The provider signs it; the wallet explicitly accepts it before invoice payment; its digest is bound into the accepted order package. Keep private personal and payment details out of the public ledger, while publishing only the commitment required to prove which promise applied.

### G4. Bind refund destination end to end

The accepted intent commits to a refund destination, and the invoice Terms carry a refund commitment. The verifier must require exact equality between these commitments and bind the value through the accepted block entry, private Terms, invoice binding, and wallet-verified package. The direct comparison between `intent.refund_commitment` and `terms.refund_onchain_commit` is implemented in `InvoiceBindingV1::verify_accepted_intent` and covered by a test that simulates a provider re-signing a package with a substituted refund commitment; the test confirms rejection. End-to-end refund opening still needs to validate the committed Bitcoin network and script against the revealed salt/script and must not permit destination substitution.

### G5. Specify and implement the dispute-to-Bitcoin path

The state machine includes dispute labels and a claims allocator, but the end-to-end case workflow and Bitcoin spend authorization are absent. Specify filing eligibility and deadlines, evidence access, response windows, reviewer selection and conflict handling, decision record format, appeal/finality rules, payout amount (exact sats owed), fee-reserve use, and the Bitcoin transaction/script branch that executes each outcome. Do not release collateral because a provider reports fiat paid. A decision record must be linked to the order, accepted terms, and the exact payout/refund transaction; ambiguous or missing evidence must fail closed under an explicit rule.

### G6. Verify collateral before counting it

The two-node Bitcoin Core verifier checks Signet/genesis/tip, unspent outputs, exact descriptor scripts, confirmations and cross-pool outpoint exclusivity. It writes a verification record into the same SQLite database used by the sequencer. Pool registration, intent admission and block commit require matching evidence; the verifier's persistent halt is checked by the sequencer, including for queued orders. The current code is mock-tested only. Still needed: run it against live Signet nodes, deploy a monitor that regularly calls revalidation and halts on reorg/spend/RPC failure/node disagreement, define controlled outpoint release and recovery, and independently review the implementation. Until the monitor runs, the database reflects the last verification event, not a continuously guaranteed live chain state.

### G7. Authenticate and protect service operations

The sequencer prototype lacks production authentication, TLS, rate limits, secure key custody, recovery, and operational controls. Before a controlled integration, define identities and authorization for wallet submissions, provider invoice packages, registrations, releases, status reports, and administrative actions. Keep the local Rust interface private; protect public ingress separately. Add durable audit records, backup/restore procedures, key rotation, and fail-closed behavior for stale or unavailable dependencies.

### G8. Verify Lightning invoice and settlement evidence

The provider flow still depends on an injected backend. The sequencer's private relay now exists but stores the BOLT11 string without decoding it, and has no settlement integration. ABSL must decode and validate the invoice itself against the accepted intent and signed provider offer before delivery. Define how a wallet-provided preimage and the provider node's settlement result are checked and what each proves; a matching preimage alone is not proof of settlement when the provider created the invoice. `Unknown`, `Pending`, mismatched amount/hash/payee, and unavailable backend states must retain exposure and never be treated as paid or unpaid automatically.

## 3. Work order

1. Ratify the record authority and actor/key model for signed intents, offers, lifecycle events, disputes, and collateral registration.
2. Version the affected records and amend the schemas and vectors. Do not silently change existing canonical bytes.
3. Complete the Rust end-to-end verifier for the accepted private package and the Bitcoin refund-opening path; the refund-intent/Terms equality check is implemented and workspace-tested.
4. Implement collateral verification, lifecycle/release records, fiat-offer binding, dispute decisions, and Lightning invoice validation as explicit Rust core/service boundaries.
5. Write the independent TypeScript verifier and run shared-vector plus differential-fuzz checks in CI.
6. Only then add the Node.js integration service/client. Node relays Rust-created canonical records and owns no signing keys or ledger database.
7. Validate the integrated flow on local deterministic fixtures and Bitcoin/Lightning test networks before any real-funds use.

## 4. Scope and limitations

This plan preserves the selected single shared sequencer for the first prototype. It remains a trusted coordinator that can censor or equivocate; a signed public history makes decisions inspectable but does not create consensus. The plan also does not claim that a signed receipt or provider status proves collateral, Lightning settlement, or fiat delivery. Those claims require the checks and evidence rules above.

