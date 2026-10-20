# Follow-ups after the 2026-10-19 hardening pass

Review of main since 5d70547 (Standards + Spec), done in the ticket/am-hardening worktree. The
blocking findings it fixed are in that branch's commits. The non-blocking findings and
pre-existing failures below take one line each: the file, then the next action. Each ticket's
own **Follow-ups** list still holds details beyond these lines.

## Non-blocking review findings

- solana/client/worker.ts `epochRequirement`: the funds check covers one epoch's rent cap. It does not cover the rent of the epochs the worker's own advances start (9 to 22 epochs per mined epoch on short windows, ticket 06). Next: budget the advance rent per epoch, or have the worker close fully collected epochs with the permissionless `close_native_epoch`.
- solana/client/worker.ts `mayOpen`: the requirement for a new epoch ignores the collection and cleanup fees still due on open journeys. Next: add the remaining transactions of each open journey to the requirement.
- solana/client/worker.ts `EPOCH_TRANSACTIONS` (now 103): hard-coded from the current proof layout. Next: derive it from the verifier step count and the cleanup mode, or pin it with a test against the measured journey.
- solana/client/worker.ts `status`: the reward of a collected epoch whose account was closed is now listed in `rewardsUnavailable`, not summed. Next: record each epoch's `budget / count` in the worker state when its journey closes, so `rewardTokens` survives a close.
- solana/client/worker.ts `chainPreflight`: every admission error, including an RPC outage, is reported as `deployment_not_admitted`. Next: map transport failures to `rpc_unavailable`.
- solana/client/worker.ts `attempt`: a `JourneyLockedError` (a miner orphaned by a killed worker) is waited on with no bound. Retries are counted without a sleep while other journeys progress. Next: bound the lease wait and sleep between retries of one journey.
- ~~solana/client/native-client.ts `readNativeDeploymentV1`: every tick rereads about 1.6 MB of program accounts on three endpoints.~~ Done in ticket 15 (f1018b8): code accounts are read in full once per run and every 10 minutes, and sliced to 4 KB otherwise.
- solana/client/miner.ts `run`: the miner's JSON lines are parsed in two loops (lenient on failure, strict on success). Next: one helper with a strict flag.
- solana/client/deployment.ts `prepareNativeDeployment`: `created` hand-copies the state that create_currency_v3 writes, and only the cargo SVM tests catch a drift. Next: add an `npm test` check against the IDL account layout, or derive the copy from it.
- perp_miner/keep_mining.py `main`/`Run.__init__`: `--non-local-chain-id` also skips the checked-configuration fact comparison for a chain that has one (998). Next: require `admit` to pass for listed chains even under the opt-in.
- perp_miner/keep_mining.py `save`: pending transactions (nonce, bids) are not saved, so a resumed run can queue behind an old low bid. Next: persist the pending transaction and reprice it on resume.
- perp_miner/keep_mining.py `resume`: verified claims older than `--look-back` (24 epochs) are not collected after a long stop, and `taken` is decremented for epochs that are then discarded. Next: read `outstanding` back from the state and count only resumed computations.
- perp_miner/keep_mining.py `compute`: a computing child is first recorded at the next save, so a SIGKILL in between leaves an orphan that `adopt` cannot find. Next: save right after launch, or tie the child with PR_SET_PDEATHSIG.
- perp_miner/mine_epoch.py `compute`: the `compute_path_timing` step (`timing_perturbation=True`), upstreamed from PRRP, is instrumentation in the user-facing step stream. Next: drop it or put it behind an explicit flag.
- perp_miner/mine_epoch.py `REFUSALS`: the new `ZeroRecipient()` revert has no code. Next: map it to `invalid_field` for `recipient`.
- contracts/perp/foundry.toml: the elysium and default profiles share `out/` and `cache/`, so the anvil scenes can deploy an Elysium build after an elysium run. Next: give each profile its own `out` and `cache_path`.
- contracts/perp/foundry.toml: the `elysium-test-values` and `checklist-standin` profiles point at test directories Coremine does not have. Next: remove the profiles or add the directories.
- tests/test_readme.py: several README commands count as exercised when a string merely exists in a file. Next: run them, or say in the test which commands are only located.
- tests/test_coremine_native.py `CounterfactualNativeCosts`: the opt-in matched-cost fixture pins a CoreMine.sol hash that main no longer has. Next: re-pin or retire it.
- ~~solana/tools/local-validator-smoke.ts: the 17-minute run was not repeated.~~ Done in ticket 15: the one-epoch and three-epoch runs passed on 2026-10-20.

## Spec axis (open, not blocking)

- .scratch/autonomous-mining/issues/12-*.md: PRRP's switch to a pinned Coremine is not started; it waits on PRRP's first-playable (owner decision 2026-10-19). Next: start it once PRRP ticket 13 is done, using the path changes listed in ticket 11's follow-ups.
- .scratch/autonomous-mining/issues/13-*.md: the shared cross-chain currency waits on the owner's bridge choice. Next: write the ADR from bridge-options.md once the owner answers its three questions.
- .scratch/autonomous-mining/issues/05-*.md: criterion "WIP branch is deleted" is open on purpose (47a0049 is on no remote). Next: tag or push 47a0049, then delete `coremine/native-window-profile-20261017`.
- solana/client/worker.ts: the spec's "worker state file with current epoch, totals and stop flag" is met differently. The stop flag is `stop-request-v1.json`, and status derives the totals from the journals. Next: amend spec.md's Worker shape line to match.

## Pre-existing failures and environment gaps (present at 5d70547)

- solana/programs/solana/tests/native_lifecycle.rs and native_roots.rs: in a fresh worktree, 9 and 10 tests fail with NotFound until `uv sync --frozen` creates `.venv`, because they run `.venv/bin/python -m coremine.solana_reference`. Next: name `uv sync` in the README's test section.

- solana/programs/solana/tests/native_lifecycle.rs: a fresh worktree cannot compile the cargo tests. They `include_bytes!` the untracked `solana/target/legacy-ba87/{solana.so,coremine_token_gate.so,coremine.json}`. Next: document how to produce them (or copy them from the main checkout) in the README test section.
- README.md build block: `cargo build-sbf` fails with `no such command: +1.95.0-sbpf-solana-v1.57` when the rustup toolchain's bin directory comes before `~/.cargo/bin`, as in the PATH used for the Rust tests. Next: give the test and build PATHs separately in the README.
- solana/tests/miner-exit.test.ts: "an aborted miner run ends its whole process group" failed once in four runs under CPU load (ticket 11). Next: wait on the process group's exit, not a fixed delay.

## Opened by ticket 15 (Solana localnet rehearsal and devnet, 2026-10-20)

- solana/client/worker.ts: the worker never closes the epoch accounts it started, so each one locks 2.03 M lamports on devnet. `close_native_epoch` is permissionless and refunds the starter. Next: close finished epochs the worker started, or ship a sweeper.
- solana/client/native-client.ts tick: a proof step makes about 20 RPC calls; public devnet rate-limits nine workers to about one step every 12 to 15 s. Next: fewer reads per step, and a longer `pollIntervalMs` while waiting.
- Proof verifier: `advance_native_proof` uses up to 1,242,160 compute units (88.7 % of the 1.4 M limit). Next: a CI ceiling at the measured value, and qualify the `--arch v3` build.
- SIMD-0500 (no new deployments of SBPF v0, v1 or v2) is inactive on devnet and active on a default 4.3 test validator. Next: move releases to `--arch v3` before it activates on devnet or mainnet.
- solana/tests/miner-exit.test.ts: failed again once under load (passed 3 times alone). Unchanged pre-existing flake.
- solana/programs/solana/tests (cargo native_client): needs the untracked `target/deploy/coremine_advance_proxy.so` and `coremine_faulty_mine.so`. Next: name them in the README test section.
