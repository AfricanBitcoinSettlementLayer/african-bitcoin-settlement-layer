# A provider's first pool

**Updated:** 27 December 2026. For any provider joining ABSL. ABSL is a prototype on Signet: follow this on Signet only, never with real funds.

This guide goes from nothing to a pool that takes orders, and then to what a provider does while the pool runs. Each step says who does it and which `abslctl` command does it. Every command that signs a transaction checks it first and recomputes what it signs. The Signet run (`apps/absl-sequencerd/examples/signet_daemon_run.rs`) uses these same commands.

## What you need first

| What | Why |
|---|---|
| Bitcoin for the collateral: exactly 1,000,000 sats at stage 1 (2,000,000 at stage 2, at least 2,000,000 at stage 3), plus a little for the funding fee | Every order is backed in full by it |
| A Bitcoin Core wallet on Signet | To fund the pool, and later to top it up |
| Your payout rails, for example a mobile money account or a bank account | Where you pay local money out from |
| Three key holders (five or nine at later stages): other admitted providers, none of them you | They hold the collateral with you and sign the pool's blocks |
| A network of at least four admitted providers (six, ten) | A pool's stage needs that many |
| A sequencer service to join, and its public key from somewhere other than the service | It orders your pool's record |

## 1. Make your keys

You need two keys: your **provider key**, which you use every day, and a **backup key**, which you keep offline. Either one can sign with the key holders; the six-month path out of a pool also takes either.

```bash
abslctl key new --out provider.key
abslctl key new --out provider-backup.key
abslctl key show --file provider.key           # your provider public key
abslctl key show --file provider-backup.key    # your backup public key
```

Each file is locked with a passphrase you type. Commands that sign find your key in `ABSL_PROVIDER_KEY_FILE`, and a key holder's in `ABSL_COMMITTEE_KEY_FILE`. Keep the passphrase and a copy of each file offline: **neither can be recovered**. Put the backup key's file somewhere other than the machine you work on.

## 2. Get admitted, and publish your rails

**Admission** (`ABSL-PROVIDER/1`) is signed by you and by the registrar, who checks who you are; today the registrar is the sequencer's operator. You sign your half:

```bash
export ABSL_PROVIDER_KEY_FILE=provider.key
abslctl provider-admission --chain-genesis <genesis hash> --registrar-key <registrar key> \
                           --identity <hex of your identity commitment> --out admission.txt
```

The registrar checks it, countersigns and hands it to the service:

```bash
ABSL_SEQUENCER_KEY_FILE=sequencer.key abslctl admit-provider --admission admission.txt --daemon <service>
```

**Rails** (`ABSL-RAILS/1`) are the rails you pay out on, each with the proof you will show judges in a dispute: `operator` (the mobile money operator's statement), `bank` (the bank's statement) or `biller` (a biller's receipt). An order can only use a rail you listed.

```bash
abslctl publish-rails --chain-genesis <genesis hash> \
                      --rail mpesa-tz:TZS:operator --rail crdb-tz:TZS:bank --daemon <service>
```

## 3. Agree your key holders

Each key holder gives you the public key of its **committee key**, and signs a **seat** record (`ABSL-SEAT/1`) with its operator key and its committee key:

```bash
ABSL_OPERATOR_KEY_FILE=operator.key ABSL_COMMITTEE_KEY_FILE=committee.key \
  abslctl seat --chain-genesis <genesis hash> --pool-provider-key <your key> --out seat.txt
```

No key holder may hold two seats, and you hold none in your own pool. Put the seats in one file, `seats.txt`, one per line.

## 4. Fund the pool

The first run of `pool-entry` gives the pool's address, and with `--pool-sats` a transaction of twenty equal notes for your wallet to fund:

```bash
abslctl pool-entry --provider-key <your key> --backup-key <your backup key> \
                   --committee-keys <key holder 1>,<key holder 2>,<key holder 3> \
                   --pool-sats 1000000
```

It prints a **NUMS tweak**: write it down, you need it again. Then fund, sign and send with your wallet:

```bash
bitcoin-cli -signet fundrawtransaction <hex it printed>
bitcoin-cli -signet signrawtransactionwithwallet <hex from fundrawtransaction>
bitcoin-cli -signet sendrawtransaction <hex from signrawtransactionwithwallet>
```

Wait for six confirmations. Then run `pool-entry` again with the same keys, the tweak and the funding transaction; it writes the pool's **entry file**:

```bash
abslctl pool-entry --provider-key <your key> --backup-key <your backup key> \
                   --committee-keys <key holder 1>,<key holder 2>,<key holder 3> \
                   --nums-tweak <tweak> --chain-genesis <genesis hash> \
                   --funding-tx <signed hex> --seats seats.txt --out pool.json
```

The genesis hash is `bitcoin-cli -signet getblockhash 0`. `pool.json` holds nothing secret, but every later command checks transactions against it, so keep it safe and give a copy to each key holder.

## 5. Open the pool

The sequencer's operator registers it while the service runs:

```bash
abslctl register-pool --pool pool.json --fee-reserve 166400 --daemon <service>
```

The service checks the seats and the collateral on both of its Bitcoin nodes, signs the registration and starts watching the pool. The fee reserve is a part of the collateral kept back from the order limits, as a buffer for your own spends; refunds pay their fee from the order's own notes. The Signet runs use 166,400 sats.

Check it yourself, with a Bitcoin node of your own if you have one:

```bash
abslctl check-pool --pool <pool id> --sequencer-key <sequencer key> --daemon <service> \
                   [--node-rpc 127.0.0.1:38332 --node-cookie <your node's .cookie>]
```

## 6. Your key holders start their programs

Each key holder runs, for your pool:

```bash
abslctl sign-blocks --pool-file pool.json --daemon <service> --listen <host:port>
abslctl witness-head --pool <pool id> --sequencer-key <sequencer key> --state head.json --daemon <service>
abslctl keyholder-watch --pool-file pool.json --daemon <service>     # if the pool has standbys
```

Until enough of them sign, your pool's blocks do not count and no order is accepted.

## 7. For every order

1. An order arrives in a block. The service gives it notes of its own.
2. **You sign its refund in advance**, at 2, 15 and 100 sat/vB, to the payer's committed address, before any invoice is shown. The payer gives you its refund script and salt privately; the command refuses them unless they open the order's commitment, and refuses a refund that spends anything but the order's notes, pays the payer less than the full amount, or sends the rest anywhere but the pool:

   ```bash
   abslctl presign-refund --pool <pool id> --order <order id> --pool-file pool.json \
                          --salt <payer's salt> --script <payer's script> --daemon <service>
   ```

3. **You send the package:** your Lightning invoice, payable for at most 10 minutes, bound to the accepted order (`ABSL-TERMS/2`, `ABSL-INVOICE/1`), and your fiat offer (`ABSL-OFFER/1`): the local amount, currency, rail and the payer's hidden reference to the person who gets the money. The command makes the payer's own checks before it sends anything:

   ```bash
   abslctl send-package --pool <pool id> --order <order id> --invoice <bolt11> \
                        --rail mpesa-tz --currency TZS --local-amount 7500000 \
                        --recipient-commitment <from the payer> --parameter-set <hex> --daemon <service>
   ```

4. The payer accepts your offer and pays. You pay the local money out on the rail.
5. **You report it paid.** The command refuses until the payer has accepted the offer. The payer then has 30 minutes to appeal.

   ```bash
   abslctl report-paid --pool <pool id> --order <order id> --daemon <service>
   ```

If a payer appeals, **you file your statement** (the operator's or bank's record of the payout) within 12 hours for mobile money or 48 for a bank. The command seals it to the round's drawn judges, so only they can open it:

```bash
abslctl file-statement --pool <pool id> --order <order id> --statement statement.txt --daemon <service>
```

If the judges rule for a refund, it is paid from the notes with the refund you signed in advance; you sign nothing more. Each key holder checks it before signing: that the judges decided a full refund, that it pays the script the payer committed to in the order a block accepted, the full amount, from the order's own notes:

```bash
ABSL_COMMITTEE_KEY_FILE=committee.key abslctl sign-refund --pool <pool id> --order <order id> \
                                      --pool-file pool.json --sequencer-key <sequencer key> --daemon <service>
```

## 8. While the pool runs

| When | What | Command |
|---|---|---|
| Every day | Check the notes' age; exit code 2 means renewal is due, 3 means old notes no longer back orders | `abslctl notes --pool <pool id>` (run it from a scheduled job) |
| About every four months | Renew the free notes, so the six-month path never opens | `abslctl renew --pool <pool id> --pool-file pool.json`, then each key holder `abslctl sign-renewal` |
| After a refund, if you choose | Top the pool back up with your own coins | `abslctl top-up --pool <pool id> --pool-file pool.json --coin <txid>:<vout> --change-script <hex>`, your wallet signs, `abslctl top-up-finish`, each key holder `abslctl sign-top-up` |
| Any time | Check the record | `abslctl check-pool` |

A short pool keeps taking orders with a smaller limit; below half its stage size it takes none until topped up, but still pays what it owes.

## 9. Leaving, or moving up a stage

You ask to leave. The pool takes no new orders, and payers have three weeks to appeal:

```bash
abslctl leave --pool <pool id> --daemon <service>
```

Once the window has passed and nothing is open, you open the release of your notes to your own script, and each key holder signs it. Both commands check it first: every free note in, one output to your script, the fee the service states.

```bash
abslctl release --pool <pool id> --pool-file pool.json --payout-script <your script> --daemon <service>
ABSL_COMMITTEE_KEY_FILE=committee.key abslctl sign-release --pool <pool id> --pool-file pool.json \
                                      --payout-script <your script> --daemon <service>
```

If a release sits in no block, the service puts out the same release at a higher fee; everyone runs `sign-release` again (you with `--as-provider`). If the key holders refuse a release, the six-month path is yours alone.

Moving to new key holders or a higher stage works the same way, into twenty full notes under the new script. You add a coin of your own to make up the new stage size; the change and the fee come from that coin, never from the notes. Each key holder checks the move before it signs:

```bash
abslctl move-up --pool <pool id> --pool-file pool.json --target-script <new pool script> \
                --target-key-holders <n> --coin <txid>:<vout> --change-script <your script> --daemon <service>
ABSL_COMMITTEE_KEY_FILE=committee.key abslctl sign-move --pool <pool id> --pool-file pool.json \
                                      --target-script <new pool script> --change-script <your script> --daemon <service>
bitcoin-cli -signet signrawtransactionwithwallet <move transaction hex>     # your coin
abslctl move-finish --pool <pool id> --signed-tx <hex from the wallet> --daemon <service>
```

The new pool is then registered from the moved notes like any other, with the new key holders' seats.

## What can go wrong

- **You lose a key file or its passphrase:** use the backup key. Lose both and nobody can move the notes: every path needs one of them.
- **A key holder stops signing:** blocks need a threshold, not all of them; a key holder who skips a case has its own pools stop.
- **The sequencer stops or cheats:** standbys carry the pool on, and a proven fault moves it to a new key; the coins never move for this.
- **Fees spike:** a stuck refund is replaced by the next level you signed, up to 100 sat/vB. While fees are above 50 sat/vB the pool takes no new orders.

## What is still missing

- **Lightning is not connected yet.** The invoice in step 7 comes from your Lightning node; ABSL's link to it (LNURL-pay with LUD-21 verify) is planned.
