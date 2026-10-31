# Worker CLI reference

The Solana mining worker is one command with five actions. Every run prints exactly one JSON
document on stdout, and progress lines on stderr. The source is
[`solana/client/worker.ts`](../solana/client/worker.ts).

```sh
node --import tsx client/worker.ts start|resume|status|stop|quote --config <worker.json>
```

| Action | What it does |
| --- | --- |
| `start` | Preflight, then mine epoch after epoch until stopped or until `epochLimit` epochs have finished. Creates the state root on first use. |
| `resume` | Like `start`, but only over a state root that an earlier `start` left. |
| `status` | Reports the state root's epochs, totals and budget. It runs while a worker is running too. |
| `stop` | Asks the running worker to stop between steps and waits up to two minutes for it to exit. |
| `quote` | Reads fees, rent and finished epochs, then reports cadence options. Loads no keypair, signs nothing and opens no journey. |

## Test the current worker build

Install the locked Node dependencies and use Rust 1.97.1, Anchor CLI 2.0.0-rc.2,
`cargo-build-sbf` 4.4.0, platform tools v1.57, a C compiler, and GMP. Cache the
locked Cargo dependencies before running the offline test. From the repository root, run:

```sh
npm --prefix solana run test:worker-build
```

The command generates both JSON IDLs and TypeScript type helpers from this source, compares
them with the checked-in files, and typechecks the client. It builds Mine, Gate, and the
test-only advance proxy in a private directory, then runs the existing Classic Token worker
journey in LiteSVM. The test checks
the actual worker admission pins against the built Mine and Gate binaries and generated
IDLs before starting the worker. It reports the checker result, artifact hashes, tool
versions, and a digest of selected source inputs. Keep source files unchanged while it runs.

The pins are created for the local test bank. They do not identify an independently trusted
release or a deployed program. The journey exercises selected instructions and does not prove
the full ABI or historical compatibility. No live deployment is checked.

## Check builds against worker pins

From `solana`, compare local Mine and Gate builds with a deployment record and worker
manifest. Supply each program's code-space length in bytes, excluding the loader's
45-byte ProgramData metadata. This example uses the lengths recorded for the historical
r2 deployment in the [independent review](reviews/2026-10-21-independent-review.md)
and [r2 release notes](releases/v1.0.0-devnet.md).

```sh
node --import tsx tools/check-worker-build.ts \
  --deployment deployments/devnet-r2.json \
  --manifest deployments/devnet-r2-manifest.json \
  --mining-build target/deploy/solana.so \
  --gate-build target/deploy/coremine_token_gate.so \
  --mining-code-space 682456 \
  --gate-code-space 127264
```

The command supports upgradeable loader v3 pins. It hashes each build after zero padding
to the supplied code-space length, compares the result with the manifest's code pin,
and checks the deployment's program IDs against this tree's worker IDLs. The JSON output
records the build and IDL hashes. The equivalent npm script is
`npm --silent run check:worker-build --`, followed by the same arguments.

To also compare the worker IDLs with a pair of reference JSON IDLs, add both
`--mining-reference-idl <path>` and `--gate-reference-idl <path>` to the command. To compare
only the IDLs, run the following command from `solana`:

```sh
npm --silent run check:worker-idl -- \
  --mining-reference-idl /tmp/reference-mine.json \
  --gate-reference-idl /tmp/reference-gate.json
```

The IDL-only mode requires both paths and refuses deployment, manifest, build, and code-space
arguments. It reads no deployment, manifest, or ELF files. The comparison checks both complete
JSON objects, including instruction discriminators, account order and flags, type layouts,
documentation, metadata, and unknown fields. Object key order and JSON formatting do not affect
the comparison. This is stricter than ABI compatibility, so a documentation-only difference
causes a refusal.

The output identifies `mode` as `build-pins` or `idl-only`, `buildPins` as `matched` or
`not_checked`, and `idlComparison` as `matched` or `not_checked`. A matched IDL comparison
records the reference files' raw-byte SHA-256 hashes in `referenceIdlSha256`, alongside the
worker IDL hashes in `idlSha256`. Equivalent JSON files with different formatting can have
different hashes. Exit code 0 means the checks named in the output matched. Exit code 2 means
the input or a comparison was refused. Exit code 1 means an unexpected failure.

Generate reference IDLs from the source revision whose interfaces you want to compare, in a
separate checkout so the worker IDLs stay intact. For this tree, `solana/rust-toolchain.toml`
selects Rust 1.97.1 and `solana/Anchor.toml` selects Anchor CLI 2.0.0-rc.2 with IDL resolution
enabled and lint skipping disabled. With that toolchain and the source revision's locked
dependencies available locally, the commands from its `solana` directory are:

```sh
anchor idl build -p solana --out /tmp/reference-mine.json -- --lib --offline --locked
anchor idl build -p coremine_token_gate --out /tmp/reference-gate.json -- --lib --offline --locked
```

Record the source revision, lockfile, toolchain, and generation settings with any reference
IDLs you use. The checker accepts caller-provided files and does not establish their provenance.

Neither an IDL match nor a build-pin match proves that an IDL describes an ELF build, that the
supplied manifest is trusted, or that a live program matches the manifest. Every successful
output therefore reports `abiCompatibility` and `liveDeployment` as `unverified`. The command
does not validate the manifest's other account pins or loader metadata. Those checks require
separate release provenance and worker admission evidence.

## Config

| Field | Meaning |
| --- | --- |
| `version` | `1` |
| `rpcUrls` | two distinct http(s) endpoints of the same chain |
| `keypairPath` | the fee payer's Solana CLI keypair file: mode 0600, owned by you, not a symlink |
| `currency` | the currency account to mine |
| `recipient` | the address rewards are minted to |
| `deploymentManifest` | the pins of the deployed programs and currency |
| `budget` | `maximumFeeLamports`, `maximumRentLamports`, `reserveLamports`, `maximumPriorityMicroLamports`, as decimal strings |
| `minerExecutable` | the native miner |
| `stateRoot` | a private directory for journals and state |
| `pollIntervalMs` (optional) | the wait between rounds while only waiting on the chain; default 2000 |
| `epochLimit` (optional) | stop after this many finished epochs |
| `requestBudget` (optional) | `{ requests, intervalMs }`, to pace RPC use under a provider's limit |
| `cadence` (optional) | `{ "claimsPerDay": "24", "phaseSeconds": "auto" }`; defaults to `every_epoch`. Valid on every cluster. |
| `cadenceApi` (optional) | A public schedule endpoint URL, or `{ "url": "https://…/v1/cadence", "site": "native-worker" }`. The signed cluster is derived from the full RPC genesis hash, never a config label; site pins the signed origin. Mainnet-beta applies no signed record until MT-114. |

Relative paths are resolved from the config file's directory.

`claimsPerDay` accepts `every_epoch`, `paused` and canonical decimals `1` through `96`;
`96` means `every_epoch`. Phase is `auto` or a decimal offset `0` through `86399` seconds.
With no API, `<stateRoot>/cadence-v1.json` overrides the config and is read each round.
When `cadenceApi` is set, local settings are ignored: the worker verifies the API sketch's
exact Ed25519 message, deployment, recipient and revision, and caches the last verified record
at `<stateRoot>/cadence-record-v1.json`. It reports `server`, `server-cached` or `none`;
local configuration reports `local`. A revoked helper's record reports `none`, never `server-cached`.
An outage logs once and is retried at most once a minute.

Scheduling uses epoch `start_time` and an offset chain day of 86,400 seconds. A rate or phase
change applies at the next round on the new grid. Claims already selected count toward the
new day's cap, including failed or expired claims. `paused` prevents new journeys immediately;
selected journeys continue through collection and cleanup. Helpers also need a remaining
lifetime claim quota and registration expiry at or after the epoch's proof deadline.

The quote derives advance counts from the planner: a steady legacy claim has 66 transactions,
and a batched claim averages about 57. Starter and cleanup fallback transactions are separate.
Refundable rent and a missing recipient ATA's one-off rent are reported separately from gas.
Devnet and unpriced mainnet quotes show gas only, with no reward comparison or reward warnings.
Mainnet's price source remains unset; priced warnings are advisory.

The rent hold estimate uses up to 120 seconds of sequential work and 30 seconds of seed finality.
Unmeasured non-advance transactions use a 1.4M CU bound; journaled chosen limits replace it.

## Exit codes

| Code | Meaning | Under systemd |
| --- | --- | --- |
| 0 | A requested stop, the epoch limit reached, or a report | stays stopped |
| 1 | A failure (`mining_failed` after ten failed steps in a row, `preflight_failed`, `stop_timeout`), or a refusal that waiting cures (`rpc_unavailable`, `state_root_locked`) | restarted after 60 s |
| 2 | A refusal that needs an operator, or a journey paused by journey control | stays stopped (`RestartPreventExitStatus=2`) |

`workerExitCode` in `worker.ts` is the one decision. Tests:
- [`worker.test.ts`](../solana/tests/worker.test.ts): "exit codes: systemd restarts what waiting
  cures and leaves an operator's decision stopped".

## Refusals

A refusal prints `{"status":"refused","reason":...}`. Preflight refusals come before anything is
signed. Two of them, `fee_cap_exceeded` and `insufficient_funds`, are also checked again before
each new epoch and before each transaction, so they can end a run that has already signed
earlier transactions.

| `reason` | What failed |
| --- | --- |
| `invalid_arguments` | the command line |
| `invalid_config` | the config's shape or values |
| `keypair_permissions` | the keypair file is not private to you |
| `invalid_keypair` | the keypair file is not a 64-byte Solana keypair |
| `signer_not_possessed` | the private key does not produce the file's public key |
| `payer_mismatch` | the keypair's public key differs from the optional configured `payer` |
| `miner_unavailable` | the miner is missing or not executable |
| `state_root_unsafe` | the state root is not a private (0700) directory, or is a symlink |
| `no_worker_state` | `resume` or `status` found no state left by an earlier `start` |
| `state_root_mismatch` | the state root belongs to another currency, payer, recipient, manifest or budget |
| `invalid_worker_state` | the state file is damaged |
| `state_root_locked` | another live worker holds the state root |
| `invalid_deployment_manifest` | the manifest is malformed or pins another currency |
| `rpc_unavailable` | an endpoint did not answer |
| `rpc_genesis_disagrees` | the two endpoints serve different chains |
| `genesis_mismatch` | the endpoints serve another chain than the manifest's |
| `deployment_not_admitted` | the deployed programs, mint or currency differ from the manifest's pins |
| `fee_cap_exceeded` | a transaction at the full compute limit costs more than `maximumFeeLamports` |
| `insufficient_funds` | the payer cannot cover one epoch's fees at the cap, the rent cap and the reserve |

## Status document

`status` returns:

```json
{ "version": 1, "family": "solana", "status": "running",
  "currency": "…", "recipient": "…", "payer": "…", "stateRoot": "…",
  "currentEpoch": "0007", "active": [ { "journey": "0007", "state": "committed", "…": "…" } ],
  "epochs": [ { "journey": "0001", "epoch": "…", "epochNumber": "1", "outcome": "collected" } ],
  "totals": { "epochsCollected": 1, "epochsExpired": 0, "transactions": 101,
    "failedTransactions": 0, "feeLamports": "505000", "rewardTokens": "1000000000" },
  "budget": { "balanceLamports": "…", "reserveLamports": "…", "budgetLeftLamports": "…",
    "epochRequirementLamports": "…", "newEpochFunded": true } }
```

`status` is `running` while a worker holds the state root, and `stopped` otherwise. Amounts are
decimal strings in lamports or token base units. If a collected epoch's account has been closed,
`totals` names it in `rewardsUnavailable` instead of reporting `rewardTokens`.

Status also returns `cadence`, `costQuote`, `cadenceOptions` and `costInputs`. Cadence includes
the source and record sequence, effective time, last selected epoch/start, claims used in the
chain day, and the next chain-day/round boundaries plus all rounds in that day. Boundaries
are Unix seconds; the `…Local` display strings use the host timezone without changing the
schedule. If quote reads fail, `costQuoteError` explains why; existing totals remain available.

The separate read-only devnet check is `node --import tsx tests/claim-cost-devnet.ts` from
`solana/`. Run it on miner-06 with network access. Its transport rejects every RPC method
outside the read allowlist and spies on signing. It writes measured fees, rent, budget,
claimants, transaction estimates and quotes to a new receipt under `docs/evidence/`.
For another run, set `COREMINE_QUOTE_RECEIPT` to a fresh path; existing receipts are preserved.
