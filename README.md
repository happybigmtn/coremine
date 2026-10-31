# Coremine

Coremine is a kit for launching a coin whose supply is mined by sequential work.
Each epoch has a public seed. A miner squares a number derived from that seed a
fixed number of times (T) modulo an RSA-2048 modulus, records a commitment before
the commitment deadline, then proves the result once that deadline has passed.
The proof is verified on chain. After the proof deadline, every verified claim
collects an equal share of the epoch's budget, minted to the claim's recipient.

The same coin design runs on two chain families:

- **EVM**: the `CoreMine` and `CoreToken` contracts.
- **Solana**: the mining program and the token supply gate.

Each deployment is its own currency with its own supply. The casino games' coin,
**CORE**, is one such currency. Miners run a worker
with their own key and RPC endpoints. It mines epoch after epoch and pays its own
fees. No coordinator, hosted API or aggregator is involved.

> **Trust warning: the modulus.** Mining is sound only with an RSA-2048 modulus
> whose factors nobody knows. Anyone who knows the factors can skip the work and
> take every epoch's reward. Every configuration in this repository uses a test
> modulus whose factors are public, so it is suitable only for local use. A
> deployed currency's modulus and parameters cannot be changed: the mining
> contract and token have no owner, pause or repair path. A public deployment
> needs a modulus with unknown factors, independent review and its own
> authorization. Nothing in this repository authorizes signing or deploying
> with real funds.

## Using CORE in a game

The games' coin is **CORE**. On devnet it is **r3** (release `v1.1.0-devnet`): mint
`BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes`, classic SPL Token, 6 decimals, on-chain
symbol `CMR3`.
The coordinating machine creates it with `solana/tools/devnet-r3.sh`.

**Final allocation (mainnet, decided by G 2026-10-27): 15% team, 35% investors, 50% public
mining.** Team and investor shares both vest in proportion to public emission:
when X% of the public 50% has been mined, X% of each is vested. No cliff, no linear schedule,
and neither is minted at creation on mainnet. See [docs/tokenomics.md](docs/tokenomics.md).

**Devnet r3 supply: 50% team allocation, 50% public mining** (devnet r3 test profile (50/50),
not the final allocation). The total supply is the mined lifetime
plus the airdrop ceiling, and r3 sets them equal (6,999,999.9545 CORE each, 13,999,999.909
CORE in all).
- The team half is minted once, right after creation, to the team wallet
  `4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT`, through the Gate's creation-time
  allocation: a single Merkle leaf.
- The public half is mined on the same schedule as before: 1,000 CORE an epoch, halving
  each era.
- **Trust:** whoever controls the team wallet controls half of all CORE that can ever
  exist, and early on, most of the CORE in circulation. For mainnet, the team wallet should
  be a multisig.

Games start with [docs/game-integration.md](docs/game-integration.md) and the TypeScript
game kit `solana/client/game-kit.ts`. The kit checks the mint, reads balances, builds vault
deposits and payouts, and starts the mining worker. The deployed addresses are in
`solana/deployments/devnet.json`; the first devnet coin, r2 (`81ocvU88…`), is kept as
history in `devnet-r2.json`. Read the trust warning above before you treat CORE as
having value.

- Release notes: [v1.1.0-devnet](docs/releases/v1.1.0-devnet.md) and
  [v1.0.0-devnet](docs/releases/v1.0.0-devnet.md).
- New to the code? Read [docs/walkthrough.md](docs/walkthrough.md), a first-principles
  tour of the whole repository.
- Documentation site: https://coremine.prrp.fun, built from `docs/` by [`site/`](site/README.md).

## Install

You need:

- Python 3.11+ and uv
- a C compiler, make and the GMP development headers
- Foundry (`forge`, `anvil`) with Solidity 0.8.30

For Solana you also need:

- Node 22.12+
- Rust 1.97.1
- the Agave 4.3 release (`cargo build-sbf`, `solana-test-validator`), with
  rustup's `cargo` first on `PATH` so that `cargo build-sbf` can select its
  own toolchain

From a fresh clone:

```sh
make -C perp_miner        # the native miner, perp_miner/build/perp-miner
npm --prefix solana ci --ignore-scripts
cargo build-sbf --arch v2 --manifest-path solana/programs/token-gate/Cargo.toml --sbf-out-dir solana/target/deploy
cargo build-sbf --arch v2 --manifest-path solana/programs/solana/Cargo.toml --sbf-out-dir solana/target/deploy
```

`uv run` installs the locked Python environment the first time it runs.

## EVM: deploy a coin and mine it

A coin is a named configuration, such as `configurations/copper-local.json`.
It holds the token's name and symbol, the modulus, T, the windows, the budget
and the chain number.

```sh
uv run python -B -m coremine.build configurations/copper-local.json --out build/copper-local
uv run python -B -m coremine.local_demo configurations/copper-local.json --out build/copper-local/journey.json
```

The first command compiles the coin and writes
`build/copper-local/unsigned-deployment.json`. Its `unsigned_creation` field is
the creation transaction, which you sign and send with your own wallet. The
command itself signs nothing.

The second command runs the whole journey locally. It starts a throwaway Anvil
and deploys the coin. It then mines two epochs: it interrupts and resumes the
miner, commits, proves and collects. `journey.json` keeps every receipt.

To mine a deployed coin, run the worker against its mine address:

```sh
uv run python -B perp_miner/keep_mining.py --settings <chain settings file> --mine 0x<mine> \
    --recipient 0x<recipient> --sending-key-file <key file> --dir <private directory>
uv run python -B perp_miner/keep_mining.py status --dir <private directory>
uv run python -B perp_miner/keep_mining.py stop --dir <private directory>
```

For each epoch, the worker starts or seeds it when due, then computes, commits,
proves and collects. Before it signs anything, it checks that the mine has code
and that the key can pay for one epoch. It refuses with one JSON line if either
check fails.

The worker saves its jobs in the directory. If it is stopped or killed and
started again, it still proves and collects every epoch it had committed.

The chain settings file names the chain and its endpoints, for example
`perp_services/chains/local.json` for a node on `127.0.0.1:8545`. The worker
mines only on a local chain or on a chain listed in
`configurations/checked-chains.json`. To mine on any other chain, you must give
`--non-local-chain-id` with the chain number as an explicit opt-in.

See [the EVM guide](docs/native-evm.md) and
[the miner's guide](perp_miner/README.md).

## Solana: deploy a coin and mine it

```sh
npm --prefix solana --silent run prepare:deployment -- configs/copper-local.json
npm --prefix solana --silent run smoke:validator
```

The first command reads a public profile from `solana/configs/` and prints one
unsigned `create_currency_v3` instruction. The founder signs and sends it. The
command opens no wallet and makes no RPC call. Its `admission` block, plus the
pins of the four programs, forms the deployment manifest the worker requires.

The second command runs the whole journey on a real local `solana-test-validator`
and takes about 17 minutes. It starts the validator and deploys a coin with the
prepared instruction. It then runs the worker to a collected epoch, reconciles
rewards, fees and rent against chain state, and stops the validator.
`-- --epochs 2` mines two epochs.

To mine a deployed coin, write a config file and run the worker:

```json
{
  "version": 1,
  "rpcUrls": ["https://rpc-one.example", "https://rpc-two.example"],
  "keypairPath": "id.json",
  "currency": "<currency address>",
  "recipient": "<reward recipient address>",
  "deploymentManifest": "deployment.json",
  "budget": { "maximumFeeLamports": "100000", "maximumRentLamports": "100000000",
    "reserveLamports": "1000000", "maximumPriorityMicroLamports": "0" },
  "minerExecutable": "../perp_miner/build/perp-miner",
  "stateRoot": "state",
  "epochLimit": "10"
}
```

```sh
npm --prefix solana --silent run worker -- start --config /absolute/path/worker.json
npm --prefix solana --silent run worker -- resume --config /absolute/path/worker.json
npm --prefix solana --silent run worker -- status --config /absolute/path/worker.json
npm --prefix solana --silent run worker -- stop --config /absolute/path/worker.json
```

Before it signs anything, the worker checks the deployment, both RPC endpoints,
the keypair (a 0600 file), the funds and the fee cap. If a check fails, it
refuses with one JSON document and exit code 2. The exception is an endpoint or
state-root lock that was only briefly unavailable: that exits 1, so systemd restarts the
worker. Every step is saved in the state
root, so a killed worker resumes without re-sending a transaction or losing a
claim. Without `epochLimit`, the worker mines until it is stopped.

To compare local program builds with worker pins and reference IDLs, see the
[worker CLI reference](docs/worker-cli.md#check-builds-against-worker-pins). The offline
checks do not establish that an IDL describes a build or that a live program matches.

See [the Solana client guide](docs/native-solana-client.md).

### Deploy to a network

The smoke test installs the programs at genesis. A real network needs three things:

1. `solana program deploy`, from a funded deployer, with the keypairs of the program IDs. Current source carries the existing devnet Mine `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` and Gate `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU`, matching `solana/deployments/devnet.json`; read-only queries proved those accounts executable under the unchanged founder upgrade authority, not that the current source binary is deployed. Use separate IDs for a new network with `solana/tools/program-ids.ts`.
2. The founder's `create_currency_v3`.
3. A deployment manifest whose pins are rebuilt from your builds.

`solana/tools/network-deploy.sh` runs these steps and records every signature. The
[devnet runbook](docs/solana-devnet-runbook.md) has the exact commands, the SOL they need and
the worker hosts. The same steps can be rehearsed locally on a validator that copies devnet's
feature set:

```sh
solana/tools/localnet-rehearsal.sh start <work dir>
solana/tools/localnet-rehearsal.sh deploy <work dir> solana/configs/localnet-rehearsal.json
solana/tools/localnet-scenarios.sh <work dir>
solana/tools/localnet-rehearsal.sh stop <work dir>
```

The `deploy` step deploys both programs, creates the currency and makes the programs final. It
then checks that the worker admits the final deployment, and that both the CLI and the chain
refuse an upgrade. The scenarios check five refusals before signing:
- keypair permissions
- wrong genesis
- stale program pins
- the fee cap
- insufficient funds

They also run two competing workers. One is killed during its computation and again during
its proof upload, and the other is stopped and restarted. Everything is then reconciled
against the chain (`solana/tools/reconcile.ts`).

The deploy step needs `COREMINE_MINING_KEYPAIR` and `COREMINE_GATE_KEYPAIR`: the program
keypairs whose addresses are the tree's program IDs. What remains before mainnet is in
[the production gaps](docs/solana-production-gaps.md).

## Tests

```sh
uv run python -B -m unittest discover -s tests -v
forge test --root contracts/perp --offline
npm --prefix solana run check
npm --prefix solana test
npm --prefix solana run test:worker-build
cargo +1.97.1 test --manifest-path solana/Cargo.toml --test native_client -- --nocapture
```

The worker build test requires the pinned Anchor and Solana build tools and cached dependencies.
It builds the current programs and runs one worker journey in LiteSVM. See the
[worker build test](docs/worker-cli.md#test-the-current-worker-build).

`tests/test_readme.py` checks that a test or the smoke script exercises every
command in this README.

## More

- [Glossary](GLOSSARY.md) and [changelog](CHANGELOG.md)
- [Native Solana program](docs/native-solana.md) and [token supply gate](docs/native-token-gate.md)
- [Development status and history](docs/development-status.md), the narrative this README used to carry
- [Source provenance](docs/provenance/README.md)
