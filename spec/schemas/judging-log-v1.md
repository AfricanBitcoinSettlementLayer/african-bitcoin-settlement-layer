# ABSL-JLOG/1: a pool's judging log (draft)

Everything that happens while a pool's cases are judged is one entry in a log per pool, in the order the service recorded it. Entries are chained by hash, and the pool's key holders pin the log's length and last hash in every block they sign ([`block-signature-v1.md`](block-signature-v1.md)). Once a block is signed, the service cannot drop a vote, move a deadline or replace a draw without the pinned log no longer matching.

## Entry

Every entry starts with the tag `ABSL-JLOG/1` padded with zero bytes to 16, then one kind byte. Numbers are u64 big-endian, Unix seconds.

| Kind | Body |
|---|---|
| 1 draw | order id (32), round (1, 1 to 4), step (1: outside judges, 2: outside judges again, 3: key holders, 4: key holders' second vote), the Bitcoin block hash the draw was made from (32), opened at (8), deadline (8), number of judges (1, 1 to 9), the judges' keys in key order (32 each) |
| 2 deadline | order id (32), round (1), new deadline (8), changed at (8). Written when every statement is in and the vote's 12 hours start, or when a late statement extends the window once. |
| 3 filing | a side's signed `ABSL-EVIDENCE/1` record (the statement itself stays sealed and private; the record carries its hash), filed at (8) |
| 4 vote | a judge's signed `ABSL-JVOTE/1`, received at (8) |
| 5 decision | the signed `ABSL-JDECISION/1` |

An entry has one encoding: decoding and encoding again gives the same bytes, and every signed record inside must verify.

## Chain

The log's hash after an entry is SHA-256(`ABSL/JLOG/1/link\0` || hash before || entry), starting from 32 zero bytes. `GET /v1/pools/{pool}/judging/log?from=N` lists entries from number N (at most 1,000 at a time) with the hash after each, the log's length and how many entries the key holders have pinned.

## Who checks what

- Each key holder, before it signs a block: the rules in [`block-signature-v1.md`](block-signature-v1.md).
- `abslctl check-pool`: the log chains, every block's pin is a prefix of it and pins never shrink, every vote is by a judge its round drew, and every logged decision is the votes logged for its round and the decision the service shows.

## What this does not do

The log proves what the service recorded and the key holders pinned. It does not prove a statement is true, and it does not make the service record a vote a judge sent nobody but the service: a judge whose vote is not recorded sends it to a key holder.
