# Test vectors

Each vector directory stores valid and invalid JSON inputs plus expected canonical bytes, digests, signatures, state changes, and rejection codes. Never use placeholder label hashes as public keys; key fixtures must be valid secp256k1 points and test-only private keys must be clearly marked.

Every vector here is made by this repository's Rust code. The TypeScript
packages in `clients/` reproduce `core-records-v1`, `judging-log-v1`,
`judge-vote-v1` and `payer-v1`; they were written from the schemas by the same
project, so they are a second reading, not outside conformance evidence.

Each record family's `invalid-cases.json` lists rejection cases and expected
stable error codes. Those cases must be implemented as executable conformance
checks before the format is frozen.

The refund commitment fixture shows a public test script and salt so the exact
preimage and digest can be reproduced. Never reuse its salt or script as a
real payer destination.

Payer receipt fixtures are signed claims from a deterministic test key. They
demonstrate attribution and wire encoding only, not Lightning settlement.

Exposure/checkpoint/fork fixtures show the provider-only append model. Their
fork summary is a deterministic reconciliation manifest, not a spend decision.

- `fiat-offer-v1/`: self-generated accepted fiat offer with its rail ID, recipient commitment and both signatures.
- `payer-registration-v1/`: self-generated payer registration with payer and registrar signatures.
- `relay-access-v1/`: self-generated signed relay-access request.
- `payer-block-v1/`: self-generated provider-signed payer block.
- `committee-seat-v1/`: self-generated provider admission and committee seat.
- `judge-vote-v1/`: self-generated judge votes and the decision that commits to them.
- `judging-log-v1/`: self-generated judging log for one case (draw, statement records, deadline, votes, decision) and the key-holder block signature that pins it.
- `core-records-v1/`: self-generated pool registration, order, block, events, head, fault, handover, takeover, late-statement note and rails, linked as in one real order.
- `payer-v1/`: everything a payer signs, checks or seals for one order: registration, order, relay pass, Terms, invoice binding, a real BOLT11 invoice, fiat offer and acceptance, appeal, sealed statement and its record, and a vote.
