# Quickstart: mine on devnet

This page takes you from a fresh machine to a worker mining CORE on devnet (currency r3). It assumes Linux,
and it takes about 20 minutes plus build time. Devnet CORE has no value; this is for trying the
system.

> **Is r3 live yet?** The coordinating machine creates r3 by running `solana/tools/devnet-r3.sh`,
> then commits the worker manifest `solana/deployments/devnet-manifest.json` to `main`. Until both
> have happened, the worker refuses with `invalid_deployment_manifest` or `deployment_not_admitted`.
> To check, run `node --import tsx tools/coin-check.ts` from `solana/`: it reports the mint once r3
> exists.

**What happens when you mine:**
1. The worker computes `T = 20,000,000` squarings in a 2048-bit group, for your own recipient
   address.
2. It commits to the result before the 900-second work window closes.
3. It uploads a short proof that the chain checks in 96 small transactions.
4. After the 1,800-second proof window, it collects an equal share of the epoch's budget.

Your SOL pays the fees: about 0.0005 SOL an epoch, plus rent that is refunded. The CORE goes to
your recipient address.

## 1. Install

You need:
- Node 22.12 or later;
- the Solana CLI (Agave 4.3), for `solana-keygen` and `solana airdrop`;
- a C compiler with GMP: `libgmp-dev` and `make`.

You do not need Rust: the programs are already deployed.

```sh
git clone https://github.com/happybigmtn/coremine && cd coremine
git checkout v1.1.0-devnet      # the release whose program IDs are devnet's
make -C perp_miner               # the native miner, perp_miner/build/perp-miner
npm --prefix solana ci --ignore-scripts
# The r3 worker manifest, committed to main after the coordinator created r3:
git fetch origin main
git show origin/main:solana/deployments/devnet-manifest.json > solana/deployments/devnet-manifest.json
```

Mine from the release tag, not `main`. The worker builds every instruction for the program IDs in
its source tree, and only the release tag carries the devnet ones.

## 2. Keys and funds

```sh
solana-keygen new --no-bip39-passphrase -o miner/id.json   # pays fees; keep it 0600
solana airdrop 1 "$(solana-keygen pubkey miner/id.json)" --url devnet
```

The recipient is any address you control. The worker never needs its key.

## 3. Configure

`miner/worker.json`:

```json
{ "version": 1,
  "rpcUrls": ["https://api.devnet.solana.com", "https://devnet.rpcpool.com"],
  "keypairPath": "id.json",
  "currency": "GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT",
  "recipient": "<your recipient address>",
  "deploymentManifest": "../solana/deployments/devnet-manifest.json",
  "budget": { "maximumFeeLamports": "10000", "maximumRentLamports": "30000000",
    "reserveLamports": "1000000", "maximumPriorityMicroLamports": "0" },
  "minerExecutable": "../perp_miner/build/perp-miner",
  "stateRoot": "state" }
```

What each part means:
- **Paths** are relative to the config file.
- **Two RPC endpoints:** the worker reads finality from both, so use two independent ones. Keyed
  providers make epochs faster.
- **The manifest** pins the deployed programs. The worker refuses to sign anything if the chain
  holds other code.

## 4. Start, check, stop, resume

```sh
cd solana
node --import tsx client/worker.ts start --config ../miner/worker.json    # runs until stopped
node --import tsx client/worker.ts status --config ../miner/worker.json   # from another terminal
node --import tsx client/worker.ts stop --config ../miner/worker.json     # stops between steps
node --import tsx client/worker.ts resume --config ../miner/worker.json   # continues where it stopped
```

Every command prints one JSON document. `status` reports:
- the open epochs (`active`) and the finished ones (`epochs`);
- the totals: epochs collected, transactions and fees;
- `rewardTokens`;
- the budget left.

A killed worker (power loss, `kill -9`) resumes without sending any transaction twice, because
it writes each signed transaction to disk before sending it.

If the worker refuses, the JSON names a `reason`. The [worker CLI reference](worker-cli.md)
lists every one. To run it under systemd, use
[`solana/deploy/coremine-worker.service`](../solana/deploy/coremine-worker.service).

## 5. See your CORE

```sh
node --import tsx tools/coin-check.ts --owner <your recipient address>
```

On public RPC, expect to mine about every other epoch. Uploading a proof can take longer than one
work window, and the next epoch opens only when your proof is in.
