# ABSL Block 6: an honest case record

**Status:** built and run on Signet, stages 1 and 3 (27 December 2026). A prototype: not audited, not for real funds.

Block 5 ([Judging](ABSL_BLOCK5_DISPUTE_ENGINE.md)) decides a case. Block 6 makes sure the one service that runs it cannot quietly bend the record: drop a vote, move a deadline, redraw the judges, draw from a different list, or leave a payer off the list.

## The judging log

Every draw, deadline change, filed statement record, vote and decision is one entry in a log per pool, chained by hash (`ABSL-JLOG/1`, [`judging-log-v1.md`](../spec/schemas/judging-log-v1.md)). The pool's key holders pin the log's length and hash in every block they sign, the same way they pin the order events. Once a block is signed, a changed or missing entry no longer matches what the key holders signed. Statements themselves never go in the log: only the signed record with the statement's hash.

## What each key holder checks before it signs a block

- The log is the service's, and starts with what this key holder pinned before.
- Each new entry is dated as it saw it, within 150 seconds.
- Each vote is by a judge its round drew. Each decision is the votes logged for its round.
- Each draw of outside judges is the draw its published list and block hash give.

## When the service ignores someone

- **A judge whose vote is not recorded** sends it to a key holder (`POST /v1/votes`). The key holder hands it to the service and keeps it. If the round then ends without it, though it came in time, or the service said it recorded it and two minutes later it is still not in the log, the key holder signs no more blocks for the pool.
- **A payer left off a judge list** sends its registration to a key holder (`POST /v1/payers`). Before the key holder signs a block with a draw from that list, it asks the service why the payer is not on it. The service must show a registration that explains it: another key of the same business is listed, or the business is a party to the case or tied to the provider or a key holder. Otherwise the key holder signs no more blocks for the pool. A suspension is the service's word, and is noted.

The pool's blocks stop, so new orders stop, until the service fixes it. Refunds signed in advance and exits do not depend on blocks.

## The record checker

`abslctl check-pool`, and the TypeScript checker, check the log with no key and no trust in the service: it chains, the key holders' pins match it, every vote is by a drawn judge, and every decision is its round's votes and the decision the service shows. With a Bitcoin node of its own, the Rust checker (`--node-rpc 127.0.0.1:<port> --node-cookie <file>`) also checks that each draw value is a real block mined after its appeal was seen, and that each refund the record calls paid has six confirmations and pays the order's amount. It also confirms that the pool's collateral is unspent, deep enough and locked to the script rebuilt from the provider's and the seats' keys.

## What is left out

- A payer that does not look for itself on a list, or a judge that sends its vote only to the service, is protected only by the key holders' other checks and the checker.
- The registrar's word on who is one business, and on a suspension, is not proven.

## Removed

The earlier dispute engine (weighted panels of providers and wallets, commit and reveal ballots, partial outcomes, the E and F exit paths) and the case journal built for it were never connected to the service and did not match the rules agreed since. They are removed from the code and the specs.
