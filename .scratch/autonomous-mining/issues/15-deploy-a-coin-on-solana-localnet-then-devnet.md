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
