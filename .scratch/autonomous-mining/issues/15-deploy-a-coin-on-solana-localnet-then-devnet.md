# 15: Deploy a coin on Solana: production rehearsal on localnet, then devnet

**What to build:** Make the Solana deployment production-grade. Rehearse it on a local `solana-test-validator` the way a real network deploy is done: `solana program deploy` from a funded keypair, then the final immutable state. Run the worker journey on that deployment: kills, refusals, two competing workers, exact reconciliation and measured costs. Then check devnet compatibility, budget the SOL, and write a devnet runbook and profile. The owner authorized the devnet deploy and VPS miners on 2026-10-20, so the last step deploys to devnet, runs workers on several hosts over Tailscale and reconciles against devnet chain state.

**Blocked by:** 06 (Smoke-test the worker on a real local Solana validator), CH (Harden autonomous mining after the review)

**Status:** in progress

**Size:** L

- [ ] The README's Solana journey (prepare:deployment, smoke:validator, `-- --epochs 3`) runs from a fresh worktree; every doc gap is recorded
- [ ] The mining and Gate programs are deployed to a local validator with `solana program deploy` from a funded keypair, then made final; the worker's admission accepts the final deployment and an upgrade attempt fails
- [ ] On that deployment the worker mines at least 3 consecutive epochs to collection
- [ ] SIGKILL during the native computation and during the proof upload, then resume: no lost claim and no double spend
- [ ] stop and status give JSON; insufficient funds, fee cap, wrong genesis, wrong program pins and bad keypair permissions each refuse before anything is signed
- [ ] Two workers with different keys mine one currency at the same time
- [ ] Rewards, fees and rent reconcile exactly against chain state; per-epoch SOL cost and per-instruction compute units are measured
- [ ] Devnet compatibility is checked read-only: features, rent, RPC endpoints, sysvars
- [ ] The devnet SOL requirement is computed (minimum and recommended) and a runbook and devnet profile are in the repo, with no secrets
- [ ] Devnet: programs deployed (upgrade authority kept), currency created, several VPS workers mine and collect, kill/restart, stop/status and reconciliation against devnet chain state
- [ ] The production gap list (modulus, audit, key management, monitoring) names the next action for each item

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
