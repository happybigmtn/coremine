# CH: Harden autonomous mining after the Standards and Spec review

**What to build:** Fix the blocking findings of the 2026-10-19 review of main since 5d70547: worker status and transaction counts match the chain (failed transactions included), the funds check budgets the full journey, and keep_mining refuses a malformed worker state as JSON instead of a traceback.

**Blocked by:** none

**Status:** done

**Size:** S

- [x] Journals count landed failed transactions; status and the smoke reconcile them
- [x] Status keeps the budget and names epochs whose closed account hides their reward
- [x] The per-epoch funds check budgets the three-close cleanup fallback (103 transactions)
- [x] keep_mining refuses a worker state it did not write, before any epoch is taken up

**Resolution (2026-10-19):** The hardening fixes from ticket/am-hardening (head 03889b9) landed on main as merge 8a10a32, closing the recorded follow-ups of tickets 04 and 07. On the merged main: `npm run check` clean, `npm test` 85/85, `cargo test -j 6` all pass (native_client 45/45, native_lifecycle 24/24, native_roots 27/27, airdrop_client 4, native_airdrop 10, token_gate 4, verifier_cost 5 + 2 ignored, loader_acceptance 1), `forge test` 361 passed / 0 failed / 2 skipped, Python discover OK (3 skipped), and `tests.test_perp_miner_keeps_mining tests.test_readme` 71 OK.

**Follow-ups:**

- See .scratch/autonomous-mining/follow-ups.md (one line per item, each with its file and next action).
- solana/client/worker.ts funds check: budget the rent of the epochs the worker's own advances start (9 to 22 epochs per mined epoch on short windows), or close finished epochs.
- solana/client/worker.ts `status`: record each epoch's budget/count in the worker state when its journey closes, so rewardTokens survives close_native_epoch.
- perp_miner/keep_mining.py `--non-local-chain-id`: still require the checked-configuration comparison for chains that have one (998).
- README test section: name `uv sync --frozen` (.venv) and the untracked solana/target/legacy-ba87 artifacts that the Rust lifecycle and roots tests need.
- Merger process: build the SBF programs with ~/.cargo/bin first on PATH, run cargo tests with TMPDIR on the home disk, and run `make -C perp_miner` before `npm test`.
- solana/client/worker.ts `readJournal`: checks that `failedActions` is an array but not that every element is a string, which `decodeCheckpoint` in solana/client/checkpoint.ts does check. Next: share one validator, or add the element check.
- solana/client/worker.ts `status`: the RPC-failure path (`chainError` alongside a partial `budget`/`rewardTokens`) has no test; worker.test.ts only asserts that `chainError` is absent. Next: add a status test with an unreachable first endpoint, and one where only the reward read fails.
- solana/client/worker.ts `status`: the `errors` array is collected but only `errors[0]` is reported (possibly Speculative Generality, a judgement call). Next: use a single optional error message.
- solana/client/worker.ts `status`: `createSolanaRpc`/`new Program` are built outside any try; a throw there would escape `status` and skip the `chainError` reporting. Next: keep the construction inside the guarded block.

Review notes: verification was run independently on the reviewed head 03889b9 (npm check clean, npm test 85/85, keeps_mining + readme 71 OK, `cargo test --test native_client` 45/45; forge and other cargo binaries not rerun there since the branch touches no contracts or Rust). Coremine has no standards document (no CONTRIBUTING.md, CODING_STANDARDS.md or AGENTS.md), so the Standards axis used only the smell baseline; all smell findings are judgement calls. The spec axis checked the diff against spec.md and tickets 02, 03, 04 and 07: no scope creep.
