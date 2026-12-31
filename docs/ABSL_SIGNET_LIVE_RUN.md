# Running ABSL on a private Signet

**Updated:** 27 December 2026.

`apps/absl-sequencerd/examples/signet_daemon_run.rs` runs ABSL end to end against two real Bitcoin Core nodes, with the real service and the real `abslctl` commands. It acts only as the payers, the provider, the key holders, the judges and the standby would, over HTTP. The service's own timers make the blocks, draw the judges, run the refund round, put the refund out on Bitcoin and close the order.

In one run, at stage 1 (three key holders) or stage 3 (nine key holders):

- a pool is funded, checked on both nodes and registered while the service runs;
- an order is accepted in a block the key holders sign, its refund is signed in advance, its invoice and offer go through the private relay, and the payer proves payment with the preimage;
- the provider reports the fiat paid, the payer appeals through a key holder, both sides file sealed statements, the judges vote, and the refund is paid on Bitcoin after its 144-block round;
- the short pool takes a second order and is topped up, its notes are renewed, and a reorg and a stuck transaction are handled;
- the record is checked with `abslctl check-pool`, with and without its own Bitcoin node, and saved (`--record`) so it can be replayed;
- a backup and restore are taken while the service runs;
- a sequencer caught signing two heads is frozen and its pools handed to a new key; a silent sequencer's pools are carried on by its standby;
- a provider leaves, and a pool moves to new key holders.

## What is real and what is not

Real: every Bitcoin fact. Every collateral output, refund, top-up, renewal, release and move is a real transaction that both nodes check and mine, and both nodes must agree on every reading. The service, its timers, TLS and the key holders' commands are the real programs.

Not real: the people. One program holds every key. Lightning is real with `ABSL_LIVE_LND=1` and two LND nodes (see [Lightning in the run](#lightning-in-the-run)); without it, the run plays the provider's Lightning node: it makes a real BOLT11 invoice and hands the payer the preimage. Both nodes run on one machine, so the run says nothing about independent operators.

If something goes wrong, see [Troubleshooting](troubleshooting.md).

## Set up two nodes

Bitcoin Core 31.0 or newer is required (`txospenderindex`). A private Signet
with the challenge `51` lets anyone mine, so no coins need to be requested.

```
mkdir -p ~/absl-signet/node1 ~/absl-signet/node2

cat > ~/absl-signet/node1/bitcoin.conf <<'CONF'
signet=1
[signet]
signetchallenge=51
txindex=1
txospenderindex=1
server=1
port=38333
rpcport=38332
fallbackfee=0.0001
CONF

cat > ~/absl-signet/node2/bitcoin.conf <<'CONF'
signet=1
[signet]
signetchallenge=51
txindex=1
txospenderindex=1
server=1
port=38343
rpcport=38342
addnode=127.0.0.1:38333
fallbackfee=0.0001
CONF

bitcoind -datadir=$HOME/absl-signet/node1 -daemon
bitcoind -datadir=$HOME/absl-signet/node2 -daemon

bitcoin-cli -datadir=$HOME/absl-signet/node1 createwallet test
bitcoin-cli -datadir=$HOME/absl-signet/node1 -rpcclienttimeout=0 \
  generatetoaddress 110 \
  $(bitcoin-cli -datadir=$HOME/absl-signet/node1 getnewaddress) 2000000000
```

Signet blocks need real proof of work, so mining takes a second or two per
block and `generatetoaddress` needs the large last argument (its try limit).

### Start a fresh Signet

Each run mines a few hundred blocks within minutes, so every 2,016 blocks
Signet raises the difficulty, by up to four times. After a few thousand
blocks, mining slows to many seconds a block and the run fails with
"mined no block" or "did not both reach block". Then start the chain again
from block 0. The old chain is moved aside, not deleted:

```
bitcoin-cli -datadir=$HOME/absl-signet/node1 stop
bitcoin-cli -datadir=$HOME/absl-signet/node2 stop
sleep 10
mv ~/absl-signet/node1/signet ~/absl-signet/node1/signet-old-$(date +%s)
mv ~/absl-signet/node2/signet ~/absl-signet/node2/signet-old-$(date +%s)
bitcoind -datadir=$HOME/absl-signet/node1 -daemon
bitcoind -datadir=$HOME/absl-signet/node2 -daemon
sleep 10
bitcoin-cli -datadir=$HOME/absl-signet/node1 createwallet test
bitcoin-cli -datadir=$HOME/absl-signet/node1 -rpcclienttimeout=0 \
  generatetoaddress 110 \
  $(bitcoin-cli -datadir=$HOME/absl-signet/node1 getnewaddress) 2000000000
```

## Run

```
cargo build --release -p absl-sequencerd -p abslctl
cargo run --release -p absl-sequencerd --example signet_daemon_run                    # stage 1
ABSL_LIVE_STAGE=3 cargo run --release -p absl-sequencerd --example signet_daemon_run  # stage 3
```

Run one stage at a time: both use the same two nodes. Each run ends with `DAEMON RUN PASSED: every step held.` or with the step that failed, uses new keys and a new ledger beside the node directories, and prints `record kept in <file>`: the saved pool record.

## The sandbox

A test setup on your machine in one command, for trying ABSL rather than testing it:

```
cargo build -p absl-sequencerd -p abslctl
cargo run -p absl-sequencerd --example signet_daemon_run -- --sandbox
```

It needs Bitcoin Core 31.0 or newer at `~/bitcoin/bin` (or set `ABSL_LIVE_BITCOIN_CLI` and `ABSL_LIVE_BITCOIND`). It does not use the two nodes above: it makes a fresh private Signet in `~/absl-sandbox/<time>`, with nodes of its own on ports 39332 and 39342, and mines its first 110 blocks. Then it runs the first seven steps of the run: the sequencer, providers and a payer admitted, a stage-1 pool funded and registered, its key holders signing blocks, and one order accepted, its refund signed in advance and its offer accepted.

It stops there and prints the service's address, the sequencer key, the pool, the pool file, the key files and their passphrase file, and commands to try, such as `abslctl check-pool`, `abslctl notes` and `abslctl report-paid`. The service and the key holders keep running until you press Enter; then the nodes stop. The files stay, and each sandbox starts on a fresh chain, so its blocks are always quick to mine.

## Lightning in the run

With `ABSL_LIVE_LND=1` the run uses two LND nodes on the private Signet, one for the provider and one for the payer, with a channel from the payer to the provider:

1. It starts `absl-providerd`, the provider's LNURL-pay link (LUD-06), from the provider's node.
2. It asks the link for the order's invoice, as a wallet does (`abslctl lnurl-invoice`), and gets a LUD-21 verify URL with it. The invoice goes into the Terms and the package.
3. The payer's node pays the invoice over the channel and gets the preimage (`abslctl lnd-pay`). The provider's node shows it settled (`abslctl lnd-invoice-state`).
4. Anyone can confirm the payment at the verify URL (`abslctl lnurl-verify`), which checks the preimage against the payment hash. That preimage is the payer's proof in the appeal.

LND reaches its node with Neutrino, over Bitcoin's peer-to-peer link: through Bitcoin Core's RPC, LND takes a private Signet for the public one and refuses to start. So node 1 serves block filters (`blockfilterindex=1` and `peerblockfilters=1` in its `bitcoin.conf`). Each LND node's `lnd.conf`:

```
[Application Options]
alias=absl-provider            # absl-payer for the payer
listen=127.0.0.1:9735          # 9736
rpclisten=127.0.0.1:10009      # 10010
restlisten=127.0.0.1:8080      # 8081
noseedbackup=true              # test nodes only
[Bitcoin]
bitcoin.signet=true
bitcoin.signetchallenge=51
bitcoin.node=neutrino
[neutrino]
neutrino.connect=127.0.0.1:38333
```

The nodes live in `~/absl-signet/lnd-provider` and `~/absl-signet/lnd-payer` (or set `ABSL_LIVE_LND_PROVIDER_DIR`, `ABSL_LIVE_LND_PAYER_DIR` and the `_REST` addresses). LND counts itself synced only when the chain's newest block is recent, so mine one block after a pause. Fund both nodes, open a channel of 1,000,000 sats from the payer to the provider, then:

```
ABSL_LIVE_LND=1 ABSL_LIVE_STAGE=1 cargo run -p absl-sequencerd --example signet_daemon_run
```

## How the run grew

The sections below are the run's history, oldest first. The earliest, store-level run is still in the repository:

```
cargo run --release -p absl-adapters --example signet_live_run
```

The run mines about 160 blocks, most of them the 144-block refund round, and
prints each step with its checks. It ends with `LIVE RUN PASSED` or with the
step that failed. Each run uses new keys and a new ledger database beside the
node directories, so it can be repeated.

Settings, all optional: `ABSL_LIVE_BITCOIN_CLI`, `ABSL_LIVE_NODE1_DIR`,
`ABSL_LIVE_NODE2_DIR`, `ABSL_LIVE_NODE1_RPC`, `ABSL_LIVE_NODE2_RPC`,
`ABSL_LIVE_WALLET`, `ABSL_LIVE_ORDER_SATS`. Defaults are listed at the top of
the example file.

## Result of the first run

2026-12-16, two Bitcoin Core 32.1 nodes on one Mac, private Signet: all twelve
steps passed. The nodes accepted and mined the refund transaction, so the
committee leaf, the two-of-three signatures and the fee were valid on real
Bitcoin. The refund paid 50,000 sats, the miner fee was 554 sats, and the
successor pool held 949,446 sats. Both nodes were run by one person on one
machine, so this says nothing about independent operators.

## Daemon run

`apps/absl-sequencerd/examples/signet_daemon_run.rs` is the same order with
the real daemon. It starts `absl-sequencerd` against the two nodes and acts
only as a payer, a provider and the key holders would, over HTTP. The daemon's
own timers commit the block, draw the judges, run the refund round, broadcast
the refund, close the order and register the successor pool. No time is
simulated: the dispute is a provider reporting the fiat as paid and the payer
appealing inside the 30-minute window.

```
cargo build --release -p absl-sequencerd -p abslctl
cargo run --release -p absl-sequencerd --example signet_daemon_run
```

The pool is registered with the operator command while the daemon runs:

```
ABSL_SEQUENCER_KEY_FILE=sequencer.key ABSL_KEY_PASSPHRASE_FILE=passphrase abslctl register-pool --pool pool.json --fee-reserve 166400
```

The daemon checks the seats, verifies the collateral on both nodes, signs the
registration, starts watching the pool on its next timer run and saves it to
its pools file. The request is signed with the sequencer key; an unsigned one
is refused. Only funding and mining are done outside the daemon, with
`bitcoin-cli`. After the refund the
run shows the short pool accept a second order, then has the provider top it
up by choice: its wallet signs its own input, two key holders sign the
collateral input, and the daemon broadcasts the transaction and registers the
full pool. The run ends by checking the first pool's whole public record with
`abslctl check-pool`, which holds no key and does not trust the daemon. The daemon's log and ledger database are written beside the
node directories.

## Result of the daemon run

2026-12-16, same two nodes: all fourteen steps passed. Getting there took
three fixes to the collateral monitor, all found by this run and none by the
mock-node tests, whose chain never moved:

1. A check that could not be completed (a block arrived mid-check, a node did
   not answer, the nodes briefly disagreed) halted the pool for good. It now
   pauses the pool, and the next clean check lifts the pause. Only a finding
   (collateral spent, wrong script, wrong amount, too few confirmations)
   halts.
2. Every clean recheck on a new block replaced the verification reference the
   pool's signed registration commits to, so the pool looked unverified after
   the next block. A recheck now keeps the reference.
3. An output read twice, with a block arriving between the reads, was reported
   as missing because its depth differed. That is now a check to repeat.

One pass does not prove the third is gone, since it depends on when a block
lands; the run can be repeated.

## Not covered (at the time of the first daemon run)

Outside judges (stages two and three), a second vote, combined refunds, a
top-up, fee bumping, a reorganization, a silent provider, and independently
run nodes. Outside judges, a top-up, stuck transactions and a reorg have since
been added to the run. Refunds are now paid one after another, not combined.
A second vote and a silent provider are covered by tests only; nodes run by
different people, and Lightning, are not covered.

## Signed heads in the run

After the first block a key holder runs `abslctl witness-head`: it replays the
record, countersigns the daemon's signed head and keeps it. Near the end two
key holders countersign the newest head, each after checking the record still
contains the head it kept; a key with no seat is refused. The run then plays a
lying sequencer once, signing a second head for another record, and
`abslctl prove-fault` proves the fault from the two heads alone. The last step
runs `abslctl check-pool --kept-head` against the key holder's kept head.

## Locked keys and leaving in the run

The run locks the sequencer key and each key holder's key in `ABSL-KEY/1`
files with `abslctl key lock`, and gives the daemon and `abslctl` only the
files and a passphrase file. It checks that a key given in the clear is
refused.

Then the provider renews its notes. The service shows the block each note
was made in and when it is due. The renewal takes every free note; the notes
the open second order holds stay, as its refund was signed on them. The key
holders' signatures alone do not complete it; the provider's does. Six
blocks deep, the daemon registers the renewed notes as the pool, and they
start their six months again.

In the last step the provider leaves. It asks to exit; a new order for the
pool is refused, and the release is refused while the appeal window runs (one
minute in this run, set with `ABSL_EXIT_WINDOW_SECONDS`; three weeks for
real). After the window, with nothing open in it, one transaction returns
the pool's notes to the provider: all twenty, less any an order carried
from a silent service still holds. The key holders' signatures alone do not
complete it; the provider's does. Both nodes accept it, and after six
confirmations the daemon records that the provider has left. The run has
twenty-three steps.

## Provider commands in the run (20 December 2026)

The run builds the pool's entry file with `abslctl pool-entry` from the
provider's keys and the funding transaction, and checks it is the same entry
the run builds by hand. The top-up uses `abslctl top-up` (the provider opens
it and signs for the pool's note), `abslctl sign-top-up` for each key holder
and `abslctl top-up-finish` for the wallet's signature. Before the renewal,
`abslctl notes` shows that nothing is due yet. The renewal uses `abslctl
renew` and `abslctl sign-renewal`. Each signing command rebuilds the pool's
script from the entry file and recomputes what it signs. Invoices in the run
last 10 minutes.

## The same run at stage two

```
ABSL_LIVE_STAGE=2 cargo run --release -p absl-sequencerd --example signet_daemon_run
```

The pool holds exactly 2,000,000 sats under five key holders, of whom four
sign, in a network of six providers. The case is not judged by the key
holders: the daemon draws three registered payers by lot from a block mined
after it saw the appeal, never the payer in the dispute, the provider or a
key holder. Two of the three decide. A vote from a key holder, or from a
payer who was not drawn, is refused. The list of who can be drawn is
public before the draw block is mined, a payer registered after that is not
added, and `abslctl check-pool` repeats the draw from the list. The four key holders then sign the
refund, and later the top-up, exactly as at stage one. The floor is
1,000,000 sats.

## The same run at stage three

```
ABSL_LIVE_STAGE=3 cargo run --release -p absl-sequencerd --example signet_daemon_run
```

The pool holds 2,000,000 sats under nine key holders, of whom six sign, in a
network of ten providers. Five registered payers are drawn by lot; votes go
refund, no refund, refund, no refund, and the fifth decides: three of five.
Six key holders sign the refund, the top-up, the renewal and the release.

## A cheating sequencer, the watchdog and a new key (20 December 2026)

Steps 21 and 22 of every run. `abslctl watch --once` first finds the service
well. The two heads from step 18 become a proof with `abslctl prove-fault
--out`, and `abslctl report-fault` shows it to the service, which freezes its
own key: a new order is refused with HTTP 423, the watchdog raises the alarm
and exits 4, and a key holder's `witness-head` countersigns nothing. A second
service starts with a new key, its own database and the next port. Each key
holder runs `abslctl sign-handover`; fewer than the pool's threshold cannot
hand it over. The new service takes the pool on with `abslctl register-pool
--handover-fault --handover-approvals`, checking the notes on both nodes as
they are after the renewal, and the frozen service is told with `abslctl
hand-over` and does nothing more for the pool (HTTP 410). In step 22 the
provider leaves through the new service.

## Key holders sign each block (26 December 2026)

From step 5 the key holders run `abslctl sign-blocks`, as many as the collateral needs. The daemon proposes each block and it is stored only once they have signed it; step 6 checks the signatures on the first block. In step 8 the payer sends its appeal to a key holder, who hands it on; the next block, empty, pins the fiat report and the appeal with their times. In step 15 the payer's wallet sends the second order to a key holder instead of the service: the key holder hands it on, and the block that answers it is signed as before. In step 10 the first judge sends its vote to a key holder instead of the service: the key holder hands it on, and the next block pins the whole judging log (the draw, both statement records, the deadline that moved, every vote and the decision). From stage two a second key of one judging business is registered: the list holds that business once, the second key shows its registration to a key holder, and the service shows the listed key of the same business when asked why. In step 19 `abslctl check-pool` verifies the key holders' signatures on every block and the judging log they pinned, and, asking node 1 itself (`--node-rpc`, `--node-cookie`), that the refund has six confirmations and pays the order's amount and, from stage two, that the draw's block is real and newer than the list. No key holder may refuse a block over the judging log, a judge list or a missing vote. Then `abslctl check-pool` runs on the pool that holds the coins now and confirms on node 1 that they are unspent, six deep and locked to the script rebuilt from the provider's and the seats' keys; `abslctl backup` copies the ledger while the daemon runs and `abslctl restore` puts the copy back as a new file. From step 21 they sign the new service's blocks.

## The standby over TLS (26 December 2026)

The run makes a certificate for itself and the standby answers only over TLS with it. The new service learns of the takeover from the standby, the key holders' watches ask it, and `abslctl check-pool` replays the carried pool from it, all at `https://`, trusting that one certificate. In the clear the standby gives no answer.

## A silent sequencer and its standby (23 December 2026)

Step 22. The new service named a third service as the pool's standby. The standby starts with its own key and database and copies the pool. Each key holder's `abslctl keyholder-watch` sees the new service running. The run stops the new service; the watchdog raises the alarm. An order is open at the new service when it stops: accepted, its refund signed in advance, the offer accepted and the fiat reported paid. Too soon, a key holder confirms nothing. After a minute of silence (ten minutes for real) the standby asks; one key holder short of the threshold is not enough, and with the last one the standby checks the notes on both nodes and carries the pool on. The standby checks its copy of the open order against the head the key holders named, finishes the order under its own key and watches its notes on both nodes. The payer appeals at the standby within the 30 minutes; a new order for the old pool is refused; `abslctl check-pool` replays the old pool at the standby and switches keys where the key holders confirmed. The stopped service starts again, learns of the takeover from its standby and does nothing more for the pool. In step 23 the provider leaves through the standby with the free notes; the open order's notes stay with the order.

## Block 7 in the run (26 December 2026)

The run now also does what goes wrong with Bitcoin itself:

- **A stuck refund.** After the refund goes out, no block is mined for half a minute (`ABSL_FEE_BUMP_AFTER_SECS=30` in the run). The service replaces it with the next refund the provider signed in advance, the key holders sign it, and both nodes take the replacement in place of the first.
- **A stuck renewal and a stuck release.** The same: the service puts each out again at a higher fee, the provider and the key holders sign again, and both nodes take the replacement.
- **A reorg.** Once the successor pool is registered, both nodes drop the newest block (`bitcoin-cli invalidateblock`, on each node). The refund that made the successor's collateral has one confirmation fewer than six. The service sees the block go, pauses the pool instead of halting it (`ABSL_REORG_GRACE_SECS=60` in the run), and after two new blocks the pool is open again.
- **Moving up a stage.** At stages one and two the last step is a move instead of a release: after the window the provider moves its notes and a coin of its own to twenty notes under new key holders, one stage up. The run admits the new key holders' operators, registers the new pool with their seats, and checks that it is linked to the old one. At stage three, which cannot go higher, the last step is the release as before.

Nothing to set up: the same two nodes and the same commands as before.

