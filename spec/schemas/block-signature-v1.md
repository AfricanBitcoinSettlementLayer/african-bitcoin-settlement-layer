# ABSL-BLOCKSIGN/1: key holders sign each block (draft)

A pool's sequencer proposes a block; the block counts only when as many of the pool's key holders as its collateral needs have signed it: two of three at stage 1, four of five at stage 2, six of nine at stage 3. Until then no order in it is accepted and the next block is not made. A proposal not completed within a minute is made again from the orders waiting then.

## Record

| Field | Bytes |
|---|---|
| tag `ABSL-BLOCKSIGN/1` | 16 |
| chain genesis hash | 32 |
| pool id | 32 |
| block sequence (u64, big-endian) | 8 |
| block hash | 32 |
| committee key (x-only) | 32 |
| signed at (u64, Unix seconds) | 8 |
| order events pinned (u64) | 8 |
| hash of the last pinned event (zero if none) | 32 |
| judging log entries pinned (u64) | 8 |
| judging log hash after the last pinned entry (zero if none) | 32 |

240 bytes, then a BIP340 signature by the committee key over SHA-256(`ABSL/BLOCKSIGN/1/sign\0` || record): 304 bytes in all.

Every key holder's signature on a block pins the same order events and the same judging log ([`judging-log-v1.md`](judging-log-v1.md)): the pool's events and judging entries up to the moment the block was proposed. When events or judging entries happen and no order waits, the block is empty and only pins them.

## What a key holder checks before it signs

- The block is the pool's, on the pool's chain, signed by the service's key.
- It follows the block the service stored before it.
- It has not signed a different block at the same sequence in the last minute.
- It answers every order the key holder saw waiting for more than two minutes whose wallet signature is still valid at the block's time. The key holder sees waiting orders in the service's list and from payers' wallets that send it an order no block answered. Those it hands to the service.

- Each new order event it pins is dated no more than 150 seconds before the key holder sees it, and not after.
- No appeal it holds is missing from the record two minutes after it got it, if the service said it recorded it or it came within 30 minutes of the fiat report; and no release frees such an order. A payer sends an appeal the service did not record to a key holder with `POST /v1/appeals`; the key holder hands it to the service.

- The judging log it pins is the service's log, and starts with the entries this key holder pinned before. Each new entry is dated no more than 150 seconds before the key holder sees it, and not after; each vote is by a judge its round drew; each decision is the votes logged for its round, signed by the service's key.
- Each new draw of outside judges is the draw its published list and block hash give. For every payer that sent the key holder its registration before the draw (`POST /v1/payers`) and is not on the first list, the service must show why (`GET /v1/pools/{pool}/orders/{order}/judging/candidates/{payer}`): the registration of another key of the same business that is listed, or of a key of the same business that is a party to the case, the provider's or a seat holder's. A suspension is the service's word and is only noted.
- No vote a judge sent the key holder (`POST /v1/votes`) is missing when it should have been counted: the judge was drawn in that round, the vote came before the round's deadline, and the round then ended (a later draw or a decision) at least two minutes after the vote could be counted, without it; or the service answered that it recorded the vote two minutes ago and it is still not in the log. Votes count from when the round's votes open, twelve hours before its deadline. A vote for a side that filed nothing while the other side filed does not count.

An order the pool's free notes cannot cover is refused in a block after 90 seconds, so every order is answered in a block within the two minutes: accepted, or refused with a reason.

## What this does and does not do

- One sequencer cannot quietly delay or drop an order: the pool's blocks stop until it answers it.
- Nor can it drop a vote, move a deadline, replace a draw, draw from a list other than the one it published, or leave a payer off a judge list without a reason it can show, once a key holder knows of it.
- If too many key holders are offline, new orders wait. Refunds signed in advance, judging and exits do not depend on blocks.
- A key holder is trusted to sign at most one block per sequence. Two stored blocks at one sequence, each signed by the sequencer, are a proof of fault (`ABSL-FAULT/1`).
