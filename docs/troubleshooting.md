# Troubleshooting the Signet run

Problems met while running ABSL on a private Signet, and what fixed each. Setup is in [the Signet run guide](ABSL_SIGNET_LIVE_RUN.md).

## Building and running

**`abslctl: unknown command`, or a step fails on a command that should exist.**
`cargo run --example signet_daemon_run` rebuilds only the run, not the programs it calls. Build everything first:

```
cargo build --workspace
```

## Bitcoin Core

**`Cannot obtain a lock on directory ... Bitcoin Core is probably already running`.**
The node is already running. Nothing to do.

**`Could not connect to the server` from `bitcoin-cli`.**
The node is not running. Start it: `bitcoind -datadir=$HOME/absl-signet/node1 -daemon`, and the same for `node2`.

**`Requested wallet does not exist or is not loaded` (error -18).**
After a restart the wallet is not loaded by itself:

```
bitcoin-cli -datadir=$HOME/absl-signet/node1 loadwallet test
```

**`the two nodes did not both reach block N`, or `node 1 mined no block in three tries`.**
The private Signet has become hard to mine. Each run mines a few hundred blocks within minutes, so every 2,016 blocks the difficulty rises, by up to four times. After a few thousand blocks, Bitcoin Core makes fewer blocks than asked, without an error. Start a fresh chain: see "Start a fresh Signet" in the [run guide](ABSL_SIGNET_LIVE_RUN.md). The old chain is moved aside, not deleted.

**The two nodes show different heights.**
Check both, and that node 2 has a connection:

```
bitcoin-cli -datadir=$HOME/absl-signet/node1 getblockcount
bitcoin-cli -datadir=$HOME/absl-signet/node2 getblockcount
bitcoin-cli -datadir=$HOME/absl-signet/node2 getconnectioncount
```

If node 2 is not running, start it. The run hands node 2 any block it is slow to fetch; if the failure prints where each node stands, include that when you report it.

## LND

**`brew install lnd` finds nothing.**
Homebrew has no LND formula. Download the release for your machine from <https://github.com/lightningnetwork/lnd/releases> and put `lnd` and `lncli` on your `PATH`.

**LND quits at once: `expected network Unknown BitcoinNet (...), got SigNet`.**
Through Bitcoin Core's RPC (`bitcoin.node=bitcoind`), LND takes a private Signet for the public one. Use Neutrino, which connects over Bitcoin's peer-to-peer link. In node 1's `bitcoin.conf` add `blockfilterindex=1` and `peerblockfilters=1`, restart it, and in each `lnd.conf` set:

```
bitcoin.node=neutrino
[neutrino]
neutrino.connect=127.0.0.1:38333
```

The full `lnd.conf` is under "Lightning in the run" in the [run guide](ABSL_SIGNET_LIVE_RUN.md).

**`unable to read macaroon path ... admin.macaroon: no such file`.**
LND did not start, so it never made its files. Read why in its output: `tail ~/absl-signet/lnd-provider/lnd.out`.

**A second `lnd` exits with status 1 straight away.**
One is already running on that folder and those ports. Check with `lncli ... getinfo`.

**`"synced_to_chain": false` and it stays false.**
LND counts itself synced only when the chain's newest block is recent. On a private Signet nobody mines while you are away, so mine one block:

```
bitcoin-cli -datadir=$HOME/absl-signet/node1 generatetoaddress 1 \
  $(bitcoin-cli -datadir=$HOME/absl-signet/node1 -rpcwallet=test getnewaddress) 2000000000
```

**`server is still in the process of starting`.**
The same cause: LND is not synced yet. Mine a block and wait a few seconds.

**`Unable to retrieve initial bootstrap peers: no addresses found` in LND's log.**
Harmless. LND looks for other nodes on the public Signet and finds none.

**`abslctl lnurl-invoice failed: cannot reach the service at 127.0.0.1:18300`.**
The provider's LNURL service, `absl-providerd`, was not listening yet. A newly built program can take several seconds to start the first time on macOS. The run now waits up to a minute for it. If it says `absl-providerd stopped at once`, port 18300 is in use or the provider's LND node is down.

**The run fails at "the provider's LND node shows it settled".**
The provider's node marks an invoice settled a moment after the payer's node has the preimage. The run asks several times; if it still fails it prints what the provider's node said. Check the channel is active and the payer has funds on its side: `lncli ... listchannels`.

## zsh on macOS

**`zsh: no such file or directory: /path/bitcoin-cli -datadir=...`.**
zsh does not split a variable into words, so `W="bitcoin-cli -datadir=..."; $W getblockcount` looks for one program with that whole name. Use a function:

```
function w { ~/bitcoin/bin/bitcoin-cli -datadir=$HOME/absl-signet/node1 -rpcwallet=test "$@"; }
```

**`zsh: defining function based on alias` and `parse error near ()`.**
An alias of the same name exists. Remove it first (`unalias name`), and define the function with `function name { ...; }`. When zsh hits a parse error in a pasted block, it runs none of it.

## The sandbox

**The sandbox will not start its nodes.**
It needs Bitcoin Core at `~/bitcoin/bin`, or `ABSL_LIVE_BITCOIN_CLI` and `ABSL_LIVE_BITCOIND` set, and ports 39332, 39333, 39342, 39343 and 18190 free. A sandbox left running holds them: press Enter in its terminal, or stop its nodes with `bitcoin-cli -datadir=<its node folder> stop`.

## Reporting a problem

Include the last step the run printed, the line starting `DAEMON RUN FAILED`, and the daemon log it names. Never include key files or passphrase files.
