# Solana devnet runbook: deploy a coin, start miners, verify

This runbook takes the Solana programs, a currency and its miners from a clean checkout to
devnet. The same commands, run against a local validator that copies devnet's feature set,
are the localnet rehearsal (`solana/tools/localnet-rehearsal.sh`). The record of the
2026-10-20 deployment is at the end. The page holds no secrets: keys are named by path.

Devnet coins have no value. The rehearsal profile uses the RSA-2048 challenge modulus. Its
factors are believed to be unknown, but that rests on trust (see
[the production gaps](solana-production-gaps.md)). Nothing here authorizes mainnet.

## 1. What you need

- The tools of the README's Install section. The Solana CLI must be on `PATH` (Agave 4.3; `solana`, `solana-keygen`), along with `jq`.
- Three keypair files, kept outside the repository with mode 0600:
  - `deployer.json` pays every deploy and holds the upgrade authority. It is also the currency's founder.
  - `mining-program.json` and `gate-program.json` are the program address keypairs.

  Make the program keypairs once with `solana-keygen new --no-bip39-passphrase -s -o <file>`, and back them up. Losing them is harmless after the first deploy, but whoever holds one before the first deploy can take that address.
- Devnet SOL on the deployer (see section 3).
- Two RPC URLs. Free devnet endpoints, checked 2026-10-20:

  | Endpoint | Result |
  | --- | --- |
  | `https://api.devnet.solana.com` | Works |
  | `https://devnet.rpcpool.com` | Works. Same operator as api.devnet (Triton, node nyc252) and the same rate limit, so it gives no provider independence |
  | `https://solana-devnet.api.onfinality.io/public` | Answers about one request in several seconds (HTTP 429 otherwise). Not usable |
  | Ankr, dRPC, Helius, Alchemy | Need an API key |

  The devnet profile therefore uses api.devnet and devnet.rpcpool. For anything beyond a rehearsal, use two keyed providers from different operators.

## 2. Devnet compatibility (read-only checks, 2026-10-20)

`solana feature status -u devnet --display-all` shows everything the programs and the worker
rely on as active:

| Feature | Status |
| --- | --- |
| SBPF v2 deployment and execution (SIMD-0173/0174, `F6UVKh1u`) | Active since slot 396,576,000. SBPF v3 is also active |
| `sol_get_sysvar` (SIMD-0127), curve25519, keccak, sha256, `sol_log_data`, account data direct mapping | All active |
| Transaction v1 (SIMD-0385) | Active. The worker sends v0 messages, which stay valid |
| Loader v4 (SIMD-0167) | Inactive. Deploys use the upgradeable loader v3, the CLI default |
| Alpenglow (SIMD-0326) | Active. Finalized and confirmed slots were equal in every read, so finality is fast |
| big_mod_exp (SIMD-0529) | Inactive. The default build does not use it (it is behind the `modexp-probe` feature) |
| **SIMD-0500, disable deployment of SBPF v0/v1/v2** | **Inactive on devnet, active by default on a 4.3 `solana-test-validator`.** Once it activates, the `--arch v2` build can no longer be deployed or upgraded. The same sources build for `--arch v3`: the Gate's v3 build deployed to a default 4.3 validator; the mining program's v3 build compiles but is not qualified |

These are the syscalls the built programs import (from `strings` on the `.so` files):
`sol_curve_validate_point`, `sol_get_sysvar`, `sol_invoke_signed_c`, `sol_keccak256`,
`sol_log_`, `sol_log_data`, `sol_mem*`, `sol_sha256`, `sol_try_find_program_address`.

On both endpoints, the RPC behaviour the worker needs is as expected:
- `getGenesisHash` is `EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG`.
- The SlotHashes sysvar holds 512 entries, the newest one slot behind the context slot.
- `getBlock(…, transactionDetails: none, maxSupportedTransactionVersion: 0)` works.
- `getMultipleAccounts` with `minContextSlot` works.
- Program accounts: Tokenkeg is loader-v3 with no upgrade authority, Token-2022 is loader-v3, and the associated-token program is `BPFLoader2`.

Rent is 5,080 lamports per byte (SIMD-0437-2). A local 4.3 validator charges the legacy 6,960
even with devnet's feature set cloned, so local rent is about 1.37 times devnet's.

## 3. SOL needed

Program accounts are rent-exempt allocations of the program size (loader v3: 45 + code bytes
for ProgramData, 36 for Program). The figures are at devnet's 5,080 lamports per byte, for
the 2026-10-20 builds:

| Item | Lamports | SOL |
| --- | --- | --- |
| Mining program ProgramData (682,456 + 45 bytes) | 3,467,755,320 | 3.4678 |
| Gate ProgramData (127,264 + 45 bytes) | 647,379,960 | 0.6474 |
| Two Program accounts (36 bytes each) | 1,666,240 | 0.0017 |
| Deploy transactions (about 680 + 130 writes at 5,000 lamports) | about 4,050,000 | 0.0041 |
| Currency: currency, mint, supply and airdrop accounts, plus 1 fee | about 7,800,000 | 0.0078 |
| **Programs and currency, locked** | **about 4,128,600,000** | **4.13** |
| Transient buffer (written, then drained into ProgramData by the deploy) | peak about 3.47 SOL, refunded in the same deploy | 0 net |

Mining, per miner:
- The worker refuses to start below `103 × maximumFeeLamports + maximumRentLamports + reserveLamports`. With the devnet template that is 103 × 10,000 + 30,000,000 + 1,000,000 = 32.03 M lamports (0.032 SOL).
- Per collected epoch it spends about 103 fees (515,000 lamports).
- Each epoch account a worker starts locks 2,032,000 lamports until someone closes it.
- The recipient's token account (165 bytes, 1,488,440 lamports) is paid once.
- Commitment, proof (2,280 bytes, 12.2 M lamports) and claim accounts are refunded within the epoch.

| Budget | SOL |
| --- | --- |
| Minimum: programs and currency (4.13), one miner at the refusal floor plus 10 epochs (0.032 + 10 × (0.0005 + 0.002)) | **about 4.19** |
| Recommended: programs and currency (4.13); 9 miners × 0.15 (1.35); headroom for one upgrade buffer of the mining program (3.47, refunded); a reserve (0.5) | **about 9.45** |

G funded 9.9 SOL. That covers the recommendation. One rule matters: never start a
second upgrade while a buffer from the first is still open, because each buffer holds 3.47
SOL until it is closed.

## 4. Deploy

From a worktree of the release commit. Current source already carries the devnet IDs, which match
`solana/deployments/devnet.json`; do not rotate them for a routine rebuild. Read-only queries proved
those accounts executable under the unchanged founder upgrade authority, but did not establish that
the deployed binary is the current source build. Confirm the source IDs before building:

```sh
export PATH=$HOME/.local/share/solana/install/active_release/bin:$PATH
cd solana
node --import tsx tools/program-ids.ts --mining 268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm \
  --gate B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU
cargo build-sbf --arch v2 --manifest-path programs/token-gate/Cargo.toml --sbf-out-dir target/deploy
cargo build-sbf --arch v2 --manifest-path programs/solana/Cargo.toml --sbf-out-dir target/deploy
make -C ../perp_miner
```

`cargo build-sbf` also writes random `target/deploy/*-keypair.json` files. Never deploy without
`--program-id`: `solana program deploy target/deploy/solana.so` would deploy to such a random
address, and the program's `declare_id!` check would then refuse every instruction.

```sh
export COREMINE_URL=https://api.devnet.solana.com COREMINE_SECOND_URL=https://devnet.rpcpool.com
export COREMINE_DEPLOYER=~/.config/coremine/devnet/deployer.json
export COREMINE_MINING_KEYPAIR=~/.config/coremine/devnet/mining-program.json
export COREMINE_GATE_KEYPAIR=~/.config/coremine/devnet/gate-program.json
export COREMINE_DEPLOY_DIR=~/coremine-devnet/deploy             # private: record, artifact, manifest
tools/network-deploy.sh check                    # IDs match, builds present, balance, genesis
tools/network-deploy.sh programs                 # solana program deploy x2, upgrade authority = deployer
tools/network-deploy.sh currency configs/devnet-rehearsal.json   # prepare for this genesis and founder, then create
tools/network-deploy.sh manifest deployer        # manifest.json; the worker's own admission must pass
```

`programs` runs `solana program deploy --url $COREMINE_URL --keypair $COREMINE_DEPLOYER
--commitment finalized --program-id <program keypair> --upgrade-authority $COREMINE_DEPLOYER
--output json <so>` for each program. When devnet is busy, add a priority fee with
`COREMINE_COMPUTE_UNIT_PRICE`. Every command's result and signature goes to
`$COREMINE_DEPLOY_DIR/record.jsonl`.

On mainnet, the immutable state is one more step. Do it only after verification, because it
cannot be undone:

```sh
tools/network-deploy.sh finalize                 # set-upgrade-authority --final, both programs
tools/network-deploy.sh manifest none            # re-pin: the authority is part of the ProgramData hash
tools/network-deploy.sh upgrade-check            # CLI and on-chain Upgrade must both be refused
```

On devnet the authority stays with the deployer, so the programs can be upgraded:
1. Run `solana program deploy --program-id <keypair> --upgrade-authority $COREMINE_DEPLOYER <new so>` with the same keypairs.
2. Run `manifest deployer` again: the code hash and the deploy slot change, and workers refuse the old manifest (`deployment_not_admitted`).
3. Copy the new `manifest.json` to every worker and restart it.

A failed or interrupted deploy leaves a funded buffer behind. List buffers with `solana
program show --buffers --keypair $COREMINE_DEPLOYER -u devnet` and recover them with `solana
program close --buffers --authority $COREMINE_DEPLOYER -u devnet`.

## 5. Start the miners

Each host runs one worker under an unprivileged `coremine` user. A host needs Linux x86-64
with systemd, curl, git, a C compiler, make and the GMP headers. The installer puts the
official Node release (checked against its published SHA-256) in `/home/coremine/node`,
because a system Node can belong to another service. A host does not need the Solana CLI.
From the deploying machine:

```sh
git bundle create coremine.bundle deploy/<branch>
cat > worker-template.json <<'EOF'
{ "version": 1,
  "rpcUrls": ["https://api.devnet.solana.com", "https://devnet.rpcpool.com"],
  "keypairPath": "id.json", "currency": "<currency>", "deploymentManifest": "deployment.json",
  "budget": { "maximumFeeLamports": "10000", "maximumRentLamports": "30000000",
    "reserveLamports": "1000000", "maximumPriorityMicroLamports": "0" },
  "minerExecutable": "/home/coremine/coremine/perp_miner/build/perp-miner",
  "stateRoot": "state", "pollIntervalMs": "2000" }
EOF
scp coremine.bundle worker-template.json $COREMINE_DEPLOY_DIR/manifest.json solana/tools/install-worker-host.sh root@<host>:/root/
ssh root@<host> bash /root/install-worker-host.sh /root/coremine.bundle deploy/<branch> /root/worker-template.json /root/manifest.json
#   -> {"host":...,"payer":"<miner address>","recipient":"<reward address>","commit":...}
tools/network-deploy.sh fund <miner address> 0.15
ssh root@<host> systemctl enable --now coremine-worker
```

The installer generates the miner key and the recipient key on the host (0600) and never
prints them. The unit runs `worker.ts start` at `Nice=10` with idle IO. `Restart=on-failure`
covers exit 1. Exit 2, a refusal such as `insufficient_funds`, is left stopped
(`RestartPreventExitStatus=2`).

Operate a host:

```sh
W="runuser -u coremine -- env HOME=/home/coremine PATH=/home/coremine/node/bin:/usr/bin:/bin node --import tsx client/worker.ts"
ssh root@<host> "cd /home/coremine/coremine/solana && $W status --config /home/coremine/worker/worker.json"
ssh root@<host> systemctl stop coremine-worker                       # graceful: SIGTERM to the worker only
ssh root@<host> "cd /home/coremine/coremine/solana && $W stop --config /home/coremine/worker/worker.json"   # same, from the worker
ssh root@<host> journalctl -u coremine-worker -n 50                  # progress lines
```

Uninstall (the keys are destroyed: first move any SOL or tokens you want to keep):

```sh
ssh root@<host> 'systemctl disable --now coremine-worker; rm /etc/systemd/system/coremine-worker.service; systemctl daemon-reload; userdel -r coremine'
```

## 6. Verify

```sh
node --import tsx tools/reconcile.ts --url $COREMINE_URL --currency <currency> --since-slot <slot before funding> \
  --worker <payer>,<recipient>,<status.json>[,<payer balance at that slot>] ...
```

It reads every transaction each payer signed after the slot, and checks:
- the fees, and the counts of transactions that succeeded and that failed, against each worker's `status`;
- each recipient's tokens against `budget / count` for every epoch that worker collected;
- each payer's debit as fees plus the rent still locked in accounts it created;
- the mint supply against `minedTotal` and against the sum of the rewards.

It also reports compute units per instruction and the rent locked and refunded. Run it after
`systemctl stop coremine-worker` on every host. Its `status.json` inputs are each host's
`status` output.

A worker stopped during its proof upload holds one sent transaction that it has not yet
journaled. Its `status` names it (`active[].pendingSignatures`), and reconcile reads that from
the status file (or from `--in-flight <signature>`). The debit then includes the transaction,
and the comparison with the worker's totals leaves it out.

Public devnet allows about 100 requests per 10 s per IP, and reading roughly 300 transactions
per worker hits that limit. Run the reconciliation for each worker on its own host, which
has its own IP. Each run then checks that one worker; the global check is that the
recipients' rewards sum to the mint supply. Restart the workers within one proof window,
or their open journeys expire. An expired journey recovers its proof and commitment rent,
but its epoch earns nothing.

## 7. Record of the 2026-10-20 devnet deployment

This is the record of r2 (CMDEV, the retired mint). The same two programs, `268W6Tk…` and
`B1kRq3cp…`, now serve the current CMR3 mint `BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes`;
see [networks](networks.md).

Deployed from branch `deploy/solana-devnet-20261020`: the rehearsal branch plus one commit
that sets the program IDs. The builds are the ones rehearsed on localnet (same SHA-256). The
evidence is in `evidence/solana/devnet-20261020/`: every signature, the manifest, the hosts,
the funding baselines and the reconciliation.

| What | Address or value |
| --- | --- |
| Mining program (upgrade authority: deployer) | `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm`, `solana.so` SHA-256 `f8107a72...c8243` (682,456 bytes), deployed in slot 513,058,527 |
| Gate program (upgrade authority: deployer) | `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU`, `coremine_token_gate.so` SHA-256 `474cdff0...2e70c` (127,264 bytes), slot 513,058,590 |
| Deployer and founder | `F3nmZ6pBEpBagM8cydQJDhMV4SvtmYp4qJrvwbvUiDwJ` |
| Currency "Coremine Devnet Rehearsal" (CMDEV) | `DXk9VqY689srKkEAKDje1HkH8JTZVYszLA8qunNXZZoF` |
| Mint (classic SPL Token, 6 decimals) | `81ocvU88sg5DBLCH4GXifTJXtWNxCk7CpzY6Sk8FGuLn` |
| Parameters | Modulus RSA-2048; T = 20,000,000; work window 900 s; proof window 1,800 s; epoch budget 1,000 CMDEV |

Signatures:
- Mining deploy: `2W11Yq1qjrYg9ZKCRbzyB5vadrFZzBohbjP7Gxp9iyWy57pNrFKs4699F88fvTugmZyf7XYvkAJYSTWs1kLxs9zV`
- Gate deploy: `2QRTVicedKmQorLmWp7j77gjSophwAjsM1Vnps2LH5s1tHwGme5MTaVbXECLVYv8g4LcdnH2qrUzPMCitz7FiAJh`
- `create_currency_v3`: `65tuDUsUtTavmodnSYKmyLauaLuPWFtqpTQXALt555tTaAfzsEMaa91YXcVx6NkR8TKv93wshoZDUAqGnrYHPRTy`
- Funding of the nine miners: `record.jsonl` in the evidence directory

Costs matched the prediction in section 3 to the lamport:
- Mining program: 3,471,983,440 lamports (rent 3,467,755,320 + Program account 833,120 + 679 write fees).
- Gate program: 648,863,080.
- Currency: 7,777,400.
- Miners: 9 × 0.15 SOL.

The deployer kept 4.42 SOL after funding, which is enough for one upgrade of the mining
program.

Miners ran on `miner-01` to `miner-08` and `miner-10`, one worker each, under systemd as the
`coremine` user. Each host has its own payer and recipient, generated on the host
(`hosts.jsonl`).

Results, 2026-10-20 05:47 to 08:30 UTC (evidence: `summary.json`, `status/`, `reconcile/`):

- **Competition.** All nine workers mined the same epochs: 1, 3 and 5. Each had count 9 and
  collectedCount 9, so each recipient holds 333,333,333 (3 × 1,000 CMDEV / 9). Mint supply =
  minedTotal = the sum of the nine rewards = 2,999,999,997. Eight epochs were started.
- **Reconciliation.** Every per-worker check passed for all nine (run on each host after a
  graceful stop at 07:35, with seven in-flight signatures counted apart): fees and succeeded
  and failed transactions against status, rewards against chain, debit equal to fees plus
  locked rent, and balance equal to the baseline (150,000,000) minus the debit.
- **Cost per collected epoch, per worker.**
  - Fees: about 101 transactions at 5,000 lamports, about 505,000 lamports in all.
  - Refunded within the epoch: the commitment (1,463,040), the proof (12,232,640) and the
    claim (1,503,680).
  - Locked:
    - each epoch account the worker happened to start: 2,032,000;
    - the recipient's token account, once: 1,488,440.
- **Compute units.** The maximum was 1,242,627 (88.75 % of 1.4 M) for
  `check_epoch_advance+advance_native_proof`, the same as on localnet.
- **Kill and restart.** At 06:34 the worker on `miner-03` was SIGKILLed (`systemctl kill -s
  SIGKILL --kill-whom=main`). systemd restarted it 60 s later; it resumed, recorded epoch 1
  as collected, and continued with epoch 3.
- **Stop and status.** On `miner-10`, `status` reported `running`. The `stop` command exited
  `stop_requested`, left no miner running and the unit inactive, and `status` then reported
  `stopped`. `systemctl start` resumed.
- **Graceful restarts.** All nine services were stopped and started three times, for two code
  updates and the reconciliation. The open journeys resumed every time.
- **RPC.** Every worker logged an `rpcRetry` (HTTP 429, Retry-After 10 s) about every 6 to 7
  seconds while active, about 100 in its first quarter hour. With the once-per-run code
  verification, a proof step took about 12 to 15 s, so the 96-step upload took about 20 to
  23 minutes. That is longer than the 15-minute work window, so the workers mined every
  other epoch.
- **Expiry (found and fixed).** Epoch 7 expired while the workers were stopped for the
  reconciliation, and the code running then left each worker's proof and commitment rent
  locked: 9 × 13,695,680 lamports, about 0.123 SOL. The fix (commit `fix(native-client): an
  expired journey recovers its proof and commitment rent`) is deployed on the hosts. The rent
  already locked can be closed by each miner's key with `close_native_proof` and
  `close_native_commitment`; no command for that exists yet.
