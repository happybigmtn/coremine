# Worker CLI reference

The Solana mining worker is one command with four actions. Every run prints exactly one JSON
document on stdout, and progress lines on stderr. The source is
[`solana/client/worker.ts`](../solana/client/worker.ts).

```sh
node --import tsx client/worker.ts start|resume|status|stop --config <worker.json>
```

| Action | What it does |
| --- | --- |
| `start` | Preflight, then mine epoch after epoch until stopped or until `epochLimit` epochs have finished. Creates the state root on first use. |
| `resume` | Like `start`, but only over a state root that an earlier `start` left. |
| `status` | Reports the state root's epochs, totals and budget. It runs while a worker is running too. |
| `stop` | Asks the running worker to stop between steps and waits up to two minutes for it to exit. |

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

Relative paths are resolved from the config file's directory.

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
