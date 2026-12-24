# Coremine

Coremine is an open-source, permissionless toolkit and SDK for adding sequentially mined currencies to games on **Solana** and **EVM**.

Each currency runs entirely on chain with no central coordinator, hosted API, aggregator, admin key, or freeze authority. Every epoch publishes a seed; miners compute a fixed number (T) of sequential squarings modulo an RSA-2048 modulus, commit before the commitment deadline, and submit a verifiable proof before the proof deadline. Every verified claim collects an equal share of the epoch's supply budget, minted directly to its chosen recipient.

Whether you are building an indie game, an on-chain world, or a shared multi-game economy, you can integrate against the public Solana devnet reference deployment in minutes or deploy your own independent currency with your own emission schedule and modulus.

## Why Coremine for Games

- **Drop-in TypeScript Game Kit (`solana/client/game-kit.ts`):** Verify mint and supply-authority invariants at startup, read player balances, build player-signed vault deposits and game payouts, and manage a local mining worker with no custodial backend.
- **Fair, sequential-work issuance:** Equal-share epoch rewards computed from sequential modular squaring (VDF-style work) resist instant pre-mine bursts and trivial parallelization.
- **Dual-chain, self-contained stack:** The same currency model ships on **EVM** (`CoreMine` and `CoreToken` in Solidity) and **Solana** (Anchor/Rust mining program and supply-enforcing Token Gate), paired with a C/GMP native prover (`perp_miner`) and deterministic Python, TypeScript, and Rust test suites.
- **Fail-closed, self-hosted workers:** Miners run a worker with their own key and dual RPC endpoints. Before signing anything, the worker verifies program pins, RPC finality, keypair permissions, balances, and fee caps—and persists state locally so interrupted runs resume without losing a claim.
- **No admin keys, no freeze authority, no lock-in:** Once deployed with finalized programs and an unknown-factor modulus, nobody can pause, inflate, freeze, or seize a player's balance.

## Architecture & Repository Layout

| Path | Purpose |
| --- | --- |
| `solana/client/game-kit.ts` | Reusable TypeScript SDK for games (`verifyCoin`, `playerBalance`, `depositInstructions`, `payoutInstructions`, worker lifecycle helpers). |
| `solana/examples/game-kit-example.ts` | Runnable end-to-end Game Kit integration sample exercised against LiteSVM in CI. |
| `solana/client/worker.ts` | Autonomous, crash-safe Solana mining worker CLI. |
| `solana/programs/solana/` | Solana mining program (epoch seeds, commitments, on-chain proof verification, claims). |
| `solana/programs/token-gate/` | Supply-enforcing SPL Token Gate (the sole mint authority PDA, enforcing the emission ceiling). |
| `contracts/perp/` | EVM `CoreMine` and `CoreToken` Solidity contracts (Foundry). |
| `perp_miner/` | Native C/GMP sequential-squaring prover (`perp-miner`) and EVM mining worker (`keep_mining.py`). |
| `coremine/` | Python CLI for building unsigned EVM deployments and running local Anvil demos. |
| `solana/fv/` | Kani formal-verification harnesses and differential checks for core invariants. |
| `docs/` & `site/` | Integration guides, specs, walkthrough, and the Astro Starlight docs site ([`site/README.md`](site/README.md)). |

## Security & Trust Model

Before accepting any currency in a game or running a worker, verify the chain state directly rather than trusting configuration files or third-party APIs:

- **On-chain guarantees:** The mint has no freeze authority, the Token Gate supply PDA is the sole mint authority, and the mining contract/program exposes no owner, pause, or arbitrary mint path.
- **Fail-closed workers:** Workers refuse to sign if program pins, RPC genesis, keypair permissions (`0600`), funds, or fee caps fail validation.
- **Zero-trust game startup:** Call `verifyCoin` before enabling deposits or payouts so your game refuses misconfigured or spoofed mints.

> **Trust warning: the modulus.** Mining is sound only with an RSA-2048 modulus whose factors nobody knows. Anyone who knows the factors can skip the work and take every epoch's reward. Every configuration in this repository uses a test modulus whose factors are public, so it is suitable only for local use. A deployed currency's modulus and parameters cannot be changed: the mining contract and token have no owner, pause or repair path. A public deployment needs a modulus with unknown factors, independent review and its own authorization. Nothing in this repository authorizes signing or deploying with real funds.

For the full security overview and pre-mainnet checklist, see [docs/security.md](docs/security.md) and [docs/solana-production-gaps.md](docs/solana-production-gaps.md).

## Integrate into a Game (TypeScript Game Kit)

Games integrate Coremine through [`solana/client/game-kit.ts`](solana/client/game-kit.ts). The SDK signs and sends nothing on its own: it returns `@solana/kit` instructions for your game's existing transaction pipeline, and accepts an `AccountReader` so identical code runs against live RPC endpoints or LiteSVM tests. All amounts use integer base units (`bigint`) with exact decimal conversion helpers (`toBaseUnits`, `formatBaseUnits`).

```typescript
import { createSolanaRpc, type Address, type Instruction, type TransactionSigner } from "@solana/kit";
import {
  COREMINE_DEVNET,
  depositInstructions,
  formatBaseUnits,
  payoutInstructions,
  playerBalance,
  rpcAccountReader,
  spawnWorker,
  stopWorker,
  toBaseUnits,
  verifyCoin,
  workerStatus,
  writeWorkerConfig,
} from "./solana/client/game-kit.js";

type Send = (payer: TransactionSigner, instructions: Instruction[]) => Promise<void>;

// 1. Connect and verify the coin's on-chain mint & Gate supply authority at startup.
const read = rpcAccountReader(createSolanaRpc("https://api.devnet.solana.com"));
const { decimals, supply } = await verifyCoin(read, COREMINE_DEVNET); // throws CoinMismatch
console.log(`${COREMINE_DEVNET.symbol}: ${formatBaseUnits(supply, decimals)} minted`);

// 2. Read a player's balance (0n if they do not have a token account yet).
const balance = await playerBalance(read, COREMINE_DEVNET, playerAddress);

// 3. Build player-signed deposit and operator/vault payout instructions.
const depositIxs = await depositInstructions({
  coin: COREMINE_DEVNET,
  player: playerSigner,
  vaultOwner: vaultOwnerAddress,
  amount: toBaseUnits("2.5", COREMINE_DEVNET.decimals),
});
await send(playerSigner, depositIxs);

const payoutIxs = await payoutInstructions({
  coin: COREMINE_DEVNET,
  vaultAuthority: vaultSigner,
  player: winnerAddress,
  amount: toBaseUnits("1", COREMINE_DEVNET.decimals),
});
await send(vaultSigner, payoutIxs);

// 4. Optional: configure and run a background mining worker alongside your app.
await writeWorkerConfig("./worker/worker.json", {
  coin: COREMINE_DEVNET,
  rpcUrls: ["https://api.devnet.solana.com", "https://devnet.rpcpool.com"],
  keypairPath: "id.json", // mode 0600 fee payer
  recipient: recipientAddress, // rewards go here; recipient key is never required
  deploymentManifest: "../solana/deployments/devnet-manifest.json",
  minerExecutable: "../perp_miner/build/perp-miner",
  stateRoot: "state",
});
await spawnWorker("./worker/worker.json", "./worker/worker.log");
const { output } = await workerStatus("./worker/worker.json");
await stopWorker("./worker/worker.json");
```

The complete runnable sample lives in [`solana/examples/game-kit-example.ts`](solana/examples/game-kit-example.ts) and is executed against LiteSVM by `npm --prefix solana test`.

### Public Solana Devnet Sandbox

To prototype your game integration before deploying your own currency, use the public devnet reference deployment (`v1.1.0-devnet`), exported as `COREMINE_DEVNET` from [`solana/deployments/devnet.json`](solana/deployments/devnet.json):

- Mint: `BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes` (classic SPL Token, 6 decimals, symbol `CMR3`)
- Documentation & integration guide: [docs/game-integration.md](docs/game-integration.md)
- First-principles architecture tour: [docs/walkthrough.md](docs/walkthrough.md)
- Release notes: [v1.1.0-devnet](docs/releases/v1.1.0-devnet.md) and [v1.0.0-devnet](docs/releases/v1.0.0-devnet.md)
- Hosted documentation site: https://coremine.prrp.fun (built from `docs/` via [`site/`](site/README.md))

Note that devnet sandbox deployments use the public test RSA-2048 modulus and upgradeable programs for testing only; they carry no monetary value. Always deploy your own independent currency (or wait for an audited, finalized mainnet deployment) for production games.

## Install

You need:

- Python 3.11+ and `uv`
- a C compiler, `make`, and the GMP development headers (`libgmp-dev`)
- Foundry (`forge`, `anvil`) with Solidity 0.8.30

For Solana you also need:

- Node 22.12+
- Rust 1.97.1
- the Agave 4.3 release (`cargo build-sbf`, `solana-test-validator`), with rustup's `cargo` first on `PATH` so `cargo build-sbf` can select its own toolchain

From a fresh clone:

```sh
make -C perp_miner        # the native miner, perp_miner/build/perp-miner
npm --prefix solana ci --ignore-scripts
cargo build-sbf --arch v2 --manifest-path solana/programs/token-gate/Cargo.toml --sbf-out-dir solana/target/deploy
cargo build-sbf --arch v2 --manifest-path solana/programs/solana/Cargo.toml --sbf-out-dir solana/target/deploy
```

`uv run` installs the locked Python environment the first time it runs.

## EVM: Deploy a Coin and Mine It

A coin is defined by a JSON configuration such as `configurations/copper-local.json`, holding its token name, symbol, modulus, work parameter T, window lengths, epoch budget, and chain ID.

```sh
uv run python -B -m coremine.build configurations/copper-local.json --out build/copper-local
uv run python -B -m coremine.local_demo configurations/copper-local.json --out build/copper-local/journey.json
```

The first command compiles the contracts and writes `build/copper-local/unsigned-deployment.json`. Its `unsigned_creation` field is the unsigned creation transaction you sign and broadcast with your own wallet; the command itself signs nothing.

The second command runs the full lifecycle locally: it starts a throwaway Anvil node, deploys the coin, and mines two epochs (including interrupting and resuming the miner, committing, proving, and collecting), saving every receipt to `journey.json`.

To mine a deployed EVM coin, run the worker against its mine address:

```sh
uv run python -B perp_miner/keep_mining.py --settings <chain settings file> --mine 0x<mine> \
    --recipient 0x<recipient> --sending-key-file <key file> --dir <private directory>
uv run python -B perp_miner/keep_mining.py status --dir <private directory>
uv run python -B perp_miner/keep_mining.py stop --dir <private directory>
```

For each epoch, the worker starts or seeds the epoch when due, computes, commits, proves, and collects. Before signing anything, it checks that the mine contract has code and that the sending key can cover one epoch, refusing with a single JSON line if either check fails. Job state is persisted in `--dir` so restarting resumes every committed epoch.

The chain settings file names the chain and its endpoints (for example, `perp_services/chains/local.json` for `127.0.0.1:8545`). The worker mines only on local chains or chains listed in `configurations/checked-chains.json`; other chains require an explicit `--non-local-chain-id` opt-in.

See [the EVM guide](docs/native-evm.md) and [the miner's guide](perp_miner/README.md).

## Solana: Deploy a Coin and Mine It

```sh
npm --prefix solana --silent run prepare:deployment -- configs/copper-local.json
npm --prefix solana --silent run smoke:validator
```

The first command reads a public profile from `solana/configs/` and prints one unsigned `create_currency_v3` instruction with no wallet access and no RPC call. Its `admission` block, together with the pins of the four programs, forms the deployment manifest required by the worker.

The second command runs a full journey on a real local `solana-test-validator` (~17 minutes): it deploys a coin from the prepared instruction, runs the worker through a collected epoch, reconciles rewards, fees, and rent against chain state, and stops the validator. Pass `-- --epochs 2` to mine two epochs.

To mine a deployed Solana coin, write a worker config file and invoke the CLI:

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

Before signing, the worker verifies the deployment manifest, both RPC endpoints, keypair permissions (`0600`), funds, and fee caps. Validation failures exit `2` with one JSON document; transient endpoint or lock contention exits `1` so supervisors such as `systemd` can retry. Every step is checkpointed in `stateRoot` so a killed worker resumes without double-sending transactions or losing claims.

To compare local program builds with worker pins and reference IDLs, see the [worker CLI reference](docs/worker-cli.md#check-builds-against-worker-pins) and [the Solana client guide](docs/native-solana-client.md).

### Deploy to a Network & Rehearse Locally

The smoke test installs programs at genesis. A live network deployment needs three steps:

1. Deploy the programs with `solana program deploy` using your own program IDs (generate fresh IDs with `solana/tools/program-ids.ts`; the source tree carries the reference devnet Mine `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` and Gate `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU` matching `solana/deployments/devnet.json`).
2. Sign and send `create_currency_v3`.
3. Rebuild a deployment manifest whose program pins match your builds.

`solana/tools/network-deploy.sh` runs those steps and logs every signature; see the [devnet runbook](docs/solana-devnet-runbook.md). You can rehearse the full flow locally on a validator matching devnet's feature set:

```sh
solana/tools/localnet-rehearsal.sh start <work dir>
solana/tools/localnet-rehearsal.sh deploy <work dir> solana/configs/localnet-rehearsal.json
solana/tools/localnet-scenarios.sh <work dir>
solana/tools/localnet-rehearsal.sh stop <work dir>
```

The `deploy` step deploys both programs, creates the currency, finalizes the programs, and verifies that both the CLI and chain refuse further upgrades. The scenarios test five pre-signing refusals (keypair permissions, wrong genesis, stale program pins, fee cap, insufficient funds) plus two competing workers interrupted mid-compute and mid-upload, reconciled against chain state via `solana/tools/reconcile.ts`.

The deploy step expects `COREMINE_MINING_KEYPAIR` and `COREMINE_GATE_KEYPAIR` matching the tree's program IDs.

## Tests & CI

```sh
uv run python -B -m unittest discover -s tests -v
forge test --root contracts/perp --offline
npm --prefix solana run check
npm --prefix solana test
npm --prefix solana run test:worker-build
cargo +1.97.1 test --manifest-path solana/Cargo.toml --test native_client -- --nocapture
```

- `npm --prefix solana run test:worker-build` builds the current Solana programs and executes a worker journey in LiteSVM (see [docs/worker-cli.md](docs/worker-cli.md#test-the-current-worker-build)).
- `tests/test_readme.py` enforces that every `sh` command, relative link, and trust warning in this README stays exercised and accurate.
- GitHub Actions CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) runs the native prover build, TypeScript typechecks, `node:test` suites (including LiteSVM and the Game Kit example), and the Starlight documentation site build with link validation on every push and pull request.

## Contributing & Maintenance

Contributions, game integrations, and security reviews are welcome. Before opening a pull request, run the relevant test suites above and ensure `tests/test_readme.py` passes if you touch commands or documentation links.

High-impact areas for contributors and automated maintainer workflows:

- **Cross-chain parity & verification:** Keep EVM (`contracts/perp/`), Solana (`solana/programs/`), native C/GMP (`perp_miner/`), and Kani formal-verification models (`solana/fv/`) aligned on exact arithmetic and edge cases.
- **Game Kit ergonomics:** Expand reusable SDK adapters, examples, and deterministic test fixtures for EVM and Solana game engines.
- **Release & pin verification:** Strengthen reproducible builds, IDL/binary pin checking, and CI automation.
- **Security auditing:** Review on-chain proof verification, supply-gate accounting, and key/RPC handling ahead of finalized mainnet deployments ([docs/solana-production-gaps.md](docs/solana-production-gaps.md)).

## More Documentation

- [Glossary](GLOSSARY.md) and [Changelog](CHANGELOG.md)
- [Game integration guide](docs/game-integration.md) and [Architecture walkthrough](docs/walkthrough.md)
- [Native Solana program](docs/native-solana.md) and [Token supply gate](docs/native-token-gate.md)
- [Security overview](docs/security.md) and [Production gaps](docs/solana-production-gaps.md)
- [Development status and history](docs/development-status.md)
- [Source provenance](docs/provenance/README.md)

## License

Coremine is licensed under the [MIT License](LICENSE).
