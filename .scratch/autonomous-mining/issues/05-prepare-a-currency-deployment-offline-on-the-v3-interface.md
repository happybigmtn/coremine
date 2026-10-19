# 05: Prepare a currency deployment offline on the v3 interface

**What to build:** The deployment-preparation tool (WIP commit 47a0049 on coremine/native-window-profile-20261017) is ported to the current v3 create-currency interface: it builds the unsigned instructions offline from a profile, checking windows against work budgets, never signing or sending.

**Blocked by:** None (can start immediately)

**Status:** done

**Size:** S

- [x] The tool type-checks and its tests pass on main
- [x] Its output is accepted by the existing deployment admission check after a local deployment
- [ ] The WIP branch is deleted once ported

**Resolution (2026-10-19):** The offline deployment preparer (`solana/client/deployment.ts`, `npm run prepare:deployment`, example profile and doc section) was ported to the v3 create-currency interface and merged to main in d0e168c (ticket/am-05). On the merged tree `tsc --noEmit` is clean, `tests/deployment.test.ts` passes 6/6, `npm test` passes 64/64, and `cargo test --offline --test native_client deployment_admission` passes 4/4. That includes `prepared_deployment_admission_{classic,extensions}_inputs`, where the unchanged admission check accepts a local deployment built from the prepared bytes. Criterion 3 stays open (see the first follow-up).

**Follow-ups:**
- WIP branch `coremine/native-window-profile-20261017` (tip 47a0049) was not deleted. 47a0049 is on no remote and no tag. Deleting the branch would make it unreachable, and automatic gc (default `gc.pruneExpire` of 2 weeks) could then drop a commit cited by hash. Before running `git branch -D coremine/native-window-profile-20261017` and ticking criterion 3, keep the commit reachable some other way, for example `git tag archive/native-window-profile-20261017 47a0049` (pushed) or `git config gc.pruneExpire never`. Never prune.
- Fresh worktrees need `make -s -C perp_miner` before `npm test`. Without it, `tests/miner-lock.test.ts` fails because the C miner is missing. Note this in the README/setup (ticket 08).
- Ticket 08 (README rewrite) can point to the "Prepare a currency deployment offline" section in docs/native-solana-client.md and to `npm run prepare:deployment`.
- The ticket 02/04 worker preflight could take its admission manifest from this artifact's `admission` block plus trusted program pins. Deployment admission would then be mandatory.
- Provenance nit in `solana/tests/native_client_svm.ts`: in prepared mode, the testResult record pairs `trustedFileSha256` with `pins: admissionPins`. The currency hash in those pins comes from the prepared artifact, not the trusted file. Consider also recording `prepared.sha256`.
- `solana/client/deployment.ts` (around line 256): the `created` object hand-copies the initial state that create_currency_v3/v2 writes, so that it can compute the admission hash before deployment. It can drift, and only the cargo SVM tests catch a drift, not `npm test` (possible duplicated code).
- `windowBudget()` in deployment.ts repeats `positive(config.X, "X")` for 8 fields. A field list would shorten it (carried over from the WIP branch).
- The main checkout's `solana/node_modules` is a partial local install. `npx tsc` and `npm test` fail there; they pass in worktrees that symlink the full node_modules. Merges were verified in a temporary worktree of the merge commit.
