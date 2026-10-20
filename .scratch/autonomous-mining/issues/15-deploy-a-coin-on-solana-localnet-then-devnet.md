# 15: Deploy a coin on Solana: production rehearsal on localnet, then devnet

**What to build:** Make the Solana deployment production-grade. Rehearse it on a local `solana-test-validator` the way a real network deploy is done: `solana program deploy` from a funded keypair, then the final immutable state. Run the worker journey on that deployment: kills, refusals, two competing workers, exact reconciliation and measured costs. Then check devnet compatibility, budget the SOL, and write a devnet runbook and profile. The owner authorized the devnet deploy and VPS miners on 2026-10-20, so the last step deploys to devnet, runs workers on several hosts over Tailscale and reconciles against devnet chain state.

**Blocked by:** 06 (Smoke-test the worker on a real local Solana validator), CH (Harden autonomous mining after the review)

**Status:** done (on branch; not merged)

**Size:** L

- [x] The README's Solana journey (prepare:deployment, smoke:validator, `-- --epochs 3`) runs from a fresh worktree; every doc gap is recorded
- [x] The mining and Gate programs are deployed to a local validator with `solana program deploy` from a funded keypair, then made final; the worker's admission accepts the final deployment and an upgrade attempt fails
- [x] On that deployment the worker mines at least 3 consecutive epochs to collection
- [x] SIGKILL during the native computation and during the proof upload, then resume: no lost claim and no double spend
- [x] stop and status give JSON; insufficient funds, fee cap, wrong genesis, wrong program pins and bad keypair permissions each refuse before anything is signed
- [x] Two workers with different keys mine one currency at the same time
- [x] Rewards, fees and rent reconcile exactly against chain state; per-epoch SOL cost and per-instruction compute units are measured
- [x] Devnet compatibility is checked read-only: features, rent, RPC endpoints, sysvars
- [x] The devnet SOL requirement is computed (minimum and recommended) and a runbook and devnet profile are in the repo, with no secrets
- [x] Devnet: programs deployed (upgrade authority kept), currency created, several VPS workers mine and collect, kill/restart, stop/status and reconciliation against devnet chain state
- [x] The production gap list (modulus, audit, key management, monitoring) names the next action for each item

**Resolution (2026-10-20):** Branch `rehearsal/solana-devnet-20261020` holds the tools, fixes, docs and evidence. Branch `deploy/solana-devnet-20261020` is that branch plus one commit that sets the devnet program IDs; it is what runs on devnet and on the hosts.

- **Localnet.** The rehearsal (`localnet-rehearsal.sh` + `localnet-scenarios.sh`) passed all 14 scripted scenarios on the final code (rehearsal-7, deploy branch d7e6d91). Evidence: `evidence/solana/localnet-rehearsal-20261020/`.
- **Devnet.** The programs, currency and nine VPS workers mined epochs 1, 3 and 5 with nine claims each, and reconciled exactly. Evidence: `evidence/solana/devnet-20261020/`.
- **Docs.** Runbook in `docs/solana-devnet-runbook.md`, production gaps in `docs/solana-production-gaps.md`.
- **Unchanged.** Criterion 3's "consecutive" holds on localnet (epochs 1, 2, 3). On devnet with public RPC the workers mine every other epoch, because the proof upload outlasts the 15-minute work window.

**Notes:**

- Branch `rehearsal/solana-devnet-20261020` in `/home/r/Projects/coremine-worktrees/solana-devnet-20261020`. Build outputs, ledgers and logs are kept under `~/.cache/coremine-tmp/solana-devnet-20261020` (`solana/target` is a symlink to it).
- Machine rules: run under `ionice -c3 nice -n 15`, set TMPDIR to the home-disk cache, and keep nothing in /tmp.

**README walkthrough, as a new user (fresh worktree, 2026-10-20):**

- `npm --prefix solana --silent run prepare:deployment -- configs/copper-local.json` printed the unsigned artifact (exit 0). The profile path is relative to `solana/`, because npm runs the script there; the README does not say so.
- `npm --prefix solana --silent run smoke:validator` passed: 983 s, 103 transactions, 515,000 lamports in fees, 9 epochs started, all 8 checks true.
- Gap: the README says "The founder signs and sends it", but no command does that. Added `tools/create-currency.ts`.
- Gap: the README says the admission block "plus the pins of the four programs forms the deployment manifest", but no command produces those pins for a real deploy. Added `tools/deployment-manifest.ts`.
- Gap: nobody holds the keypairs of the repository's program IDs (`FrYq6...`, `3ZvES...`). The main checkout's `target/deploy/solana-keypair.json` is `5Vif6...`, a random keypair written by `cargo build-sbf`. So `solana program deploy` can never deploy at those IDs, and a deploy without `--program-id` lands at a random address that `declare_id!` then refuses. Added `tools/program-ids.ts`; the runbook warns.
- Gap: the smoke installs the programs at genesis. A real `solana program deploy` of the README's `--arch v2` build fails on a default 4.3 `solana-test-validator`, because SIMD-0500 (no new v0/v1/v2 deployments) is active there: "Detected sbpf_version required by the executable which are not enabled". It works on devnet, where SIMD-0500 is inactive, and locally with `--clone-feature-set` from devnet. The same sources build with `--arch v3`; the Gate's v3 build deploys to a default validator.
- Gap: local rent is 6,960 lamports per byte, even with devnet's feature set cloned. Devnet's is 5,080 (SIMD-0437-2). Local costs therefore overstate devnet's by about 1.37 times.
- Known (follow-ups): the cargo test line needs rustup's `cargo` first on PATH (`cargo +1.97.1`), the untracked `solana/target/legacy-ba87` artifacts and `uv sync`.
- `npm --prefix solana --silent run smoke:validator -- --epochs 3` passed: 1913 s, 301 transactions, 1,505,000 lamports in fees, all 8 checks true. The epochs mined were 1, 8 and 16, not consecutive: the smoke's 60 s work window is shorter than the proof upload, so each next journey finds a later epoch. 26 epochs were started and their rent stays locked.
- The Rust `native_client` test also needs the untracked `solana/target/deploy/coremine_advance_proxy.so` and `coremine_faulty_mine.so`. The README does not say so. They were copied from the main checkout.

**Localnet production rehearsal (first complete run, rehearsal-2; the committed evidence is from rehearsal-7, rerun on the final code with every verdict scripted):**

- Validator: `solana-test-validator` 4.3.0 with `--clone-feature-set` from devnet (no feature differs from devnet, Alpenglow included). Devnet's token, Token-2022 and associated-token programs were cloned. The deployer was funded with 9.9 SOL, as on devnet.
- `localnet-rehearsal.sh deploy`:
  - `solana program deploy` of both programs (mining cost 4,755,634,280 and Gate 888,752,960 lamports at local rent), then the currency (10,653,800).
  - The manifest with the deployer as upgrade authority was admitted.
  - `set-upgrade-authority --final` on both; the final manifest was admitted.
  - Both CLI upgrade attempts were refused ("no longer upgradeable"). An Upgrade instruction sent without preflight landed and failed on chain with `Immutable` ("Program not upgradeable"), signature `5d1ENCHhQQ...`. The buffer was closed and its rent returned.
- Refusals, each exit 2 with the payer's signature count unchanged and no state root: `keypair_permissions`, `genesis_mismatch` (manifest for devnet's genesis), `deployment_not_admitted` (the pre-final manifest after finalization), `fee_cap_exceeded` (cap 4,999), and `insufficient_funds` (a worker with 0.05 SOL).
- Two workers, A and B, with their own keys and recipients, both collected epochs 1, 2 and 3. Each epoch had count 2 and collectedCount 2.
  - A was SIGKILLed during its native computation. The miner survived and held the lease, and the resumed worker waited for it (`waiting-journey-lease`), then committed.
  - A was SIGKILLed again after the first proof upload and resumed.
  - B gave `status` "running", was stopped with `stop` (exit `stop_requested`, no miner left), gave `status` "stopped", then `start` continued.
  - Every journal action is unique and there is one collect per journey.
- Reconciliation (`tools/reconcile.ts`) passed every check: for each payer, fees, succeeded and failed transactions against status; rewards against chain; the debit equals fees plus locked rent; the balance equals the baseline minus the debit. Mint supply = minedTotal = 3,000,000,000 = the sum of the rewards.
  - A: 298 + 3 failed transactions, 1,505,000 fees, 7,607,280 locked (2 epoch accounts + ATA), 62,472,960 refunded.
  - B: 301 + 1, 1,510,000 fees, 13,175,280 locked (4 epoch accounts + ATA).
- Per collected epoch: about 100 transactions and about 502,000 lamports in fees. Locked rent is 2,784,000 lamports per epoch account this worker started (local rent; 2,032,000 on devnet) plus the ATA once. The commitment, proof (2,280 bytes) and claim rent is refunded within the epoch.
- Compute units (max per transaction, against the 1.4 M per-transaction limit):

  | Transaction | Max units | Share of 1.4 M |
  | --- | --- | --- |
  | `check_epoch_advance+advance_native_proof` (89 verifier steps) | 1,242,160 | 0.887 |
  | `check_epoch_advance+collect_native_claim` | 49,805 | 0.036 |
  | `advance_epoch+collect_native_claim` | 35,306 | 0.025 |
  | `advance_epoch+begin_native_proof` | 23,461 | 0.017 |
  | atomic cleanup (three closes in one transaction) | 19,622 | 0.014 |
  | `admit_native_proof` | 13,165 | 0.009 |
  | `record_commitment` | 11,286 | 0.008 |
  | `write_native_proof` | 6,947 to 14,966 | 0.011 |
  | `fix_seed` | 3,675 | 0.003 |
  | `start_epoch` | 2,573 | 0.002 |

  The heaviest verifier step leaves only 11 % headroom under the 1.4 M limit. A runtime cost increase, or a different SBPF version, could push it over, and then no proof could complete.
- Defects found and fixed test-first: two workers racing `start_epoch` poisoned the loser's bootstrap journal (fixed in native-client); a final program's ProgramData pin was wrong (fixed in network-deployment); public-endpoint HTTP 429 ended the worker (fixed in rpc.ts). See the commits on the branch.

**Review and fixes after the localnet run:**

- Code review 1 (Standards and correctness, 10 findings) and code review 2 (10 findings) were addressed in the commits that follow each review. Two were not changed:
  - The sliced admission still rehashes the substituted full code each tick (CPU, not bandwidth). Kept so that the verification path stays identical; recorded as a follow-up.
  - The verified-code cache is per process. Tests now use distinct pins per fixture instead of a reset hook.
- Found on devnet and fixed: once-per-run code verification (public RPC rate limits made each proof step about 70 s), and expired-journey rent recovery (reproduced and checked with `tools/localnet-expiry-check.sh`).

**Devnet (2026-10-20):**

- Programs: `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` (mining) and `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU` (Gate), upgrade authority `F3nmZ6pBEpBagM8cydQJDhMV4SvtmYp4qJrvwbvUiDwJ`.
- Currency `DXk9VqY689srKkEAKDje1HkH8JTZVYszLA8qunNXZZoF`, mint `81ocvU88sg5DBLCH4GXifTJXtWNxCk7CpzY6Sk8FGuLn`.
- Costs: mining 3.4720 SOL, Gate 0.6489, currency 0.0078, as predicted. Nine miners were funded with 0.15 SOL each.
- Workers on miner-01..08 and miner-10, one each, under systemd as `coremine`. Results are in the runbook's section 7.

**Verification on the final head (rehearsal branch 7120428 and later; deploy branch d7e6d91):**

| Check | Result |
| --- | --- |
| `npm --prefix solana run check` | clean |
| `npm --prefix solana test` | 100/100 (`miner-exit.test.ts` failed once under load in an earlier run; known flake) |
| `cargo +1.97.1 test --test native_client` | 45/45 |
| `npm --prefix solana run smoke:validator` | passed, 981 s |
| `tools/localnet-rehearsal.sh` + `tools/localnet-scenarios.sh` | 14/14 |
| `tools/localnet-expiry-check.sh` | passed: expired journey, proof and commitment refunded |
| `uv run python -m unittest tests.test_readme` | README command and Solana tests OK |

The devnet hosts run deploy branch d7e6d91. Commits after it touch only tools and docs.

**Owner inputs and decisions still open:** see `docs/solana-production-gaps.md`. They are the production modulus (RSA-2048 or a ceremony), an external audit, the mainnet program and deployer key custody, two keyed RPC providers, and whether the devnet miners keep running.
