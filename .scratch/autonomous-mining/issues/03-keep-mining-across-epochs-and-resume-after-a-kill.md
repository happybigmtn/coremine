# 03: Keep mining across epochs and resume after a kill

**What to build:** The worker loops epoch after epoch (start or seed when due, prove, collect, clean up) with one state directory per epoch, and a killed worker resumes where it stopped without double-spending or losing a claim.

**Blocked by:** 02 (Start a Solana mining worker from one command (one epoch))

**Status:** done

**Size:** M

- [x] A simulator test runs at least two consecutive epochs through collection
- [x] Killing the worker mid-epoch and restarting completes that epoch and continues
- [x] Rewards, fees and rent reconcile exactly across the run

**Resolution (2026-10-19):** The worker now mines epoch after epoch, with one journey state directory per epoch and a worker state file. A worker killed during a proof resumes, finishes that epoch and continues, without resending anything. A held journey lease is now its own error type (`JourneyLockedError`). Merged to main in 26da382 (branch ticket/am-03). Reran on main: `npm run check` exit 0, `npm test` 73/73 pass, `cargo test --test native_client native_worker_` 2/2 pass (classic and Token-2022, 495s), full `--test native_client` suite 43/43 pass (490s).

**Follow-ups:**

- Waiting for an orphaned miner's journey lease (JourneyLockedError) is not exercised by a worker-level test, because a kill during the miner's run can't be timed reliably in the simulator. Ticket 04's miner lease and stop work should add one.
- Overlapping journeys: on the real profile (workWindow 3600, proofWindow 7200), up to three journeys can be open at once. The commit-phase miner run (sequential work) blocks the single loop while it runs. That is harmless for journeys only waiting to collect, but ticket 06 should confirm the timing on a real validator.
- Preflight checks the balance for one epoch only (101 × fee cap + rent cap + reserve). The protocol's advance also makes each journey pay rent for later epoch accounts (4 epochs were started in a 2-epoch run). Ticket 04's budget-left and status totals should account for this.
- The worker state records finished epochs but not running totals (fees, rent, rewards). Ticket 04's status command should derive them and check them against chain state.
- /tmp's user quota (EDQUOT) is nearly exhausted by other agents' scratchpads (about 5.6G in this session's scratchpad). The Rust worker tests create their temp directories under TMPDIR, so the merger should set TMPDIR to a home-disk directory.
- Verification rerun in the worktree (now clean: the interrupted attempt's uncommitted edits to worker.ts and worker.test.ts are committed in e116d20 and 76f1b07, fixed point c51d4d4). `npm run check` exit 0. `npm test` 73/73 pass. `cargo test -j 6 --test native_client native_worker_` 2/2 pass (classic and Token-2022, 426.9s). Full `--test native_client` suite 43/43 pass (548.4s). This review ran both axes in one context because no sub-agent tool was available.
- Spec axis: all three criteria are met. (1) Two consecutive epochs are collected: the output `epochs` is checked against journeys 0001 and 0002, both `collected`. (2) The worker is SIGKILLed mid-proof, after 10 or more `advance:` actions in the first journey; `resume` completes that epoch and the next one. (3) Exact reconciliation: recipient balance = mint supply = minedTotal = 2 epoch budgets; fees = 5000 x committed; payer debit = fees + rent still held in started epochs and the ATA; committed transactions = journal actions with no repeats; a further resume sends nothing. One gap in coverage: only one kill point is tested (mid-proof). A kill between a journey reaching `closed` and the worker-state save, or during bootstrap, relies on journal idempotence but is not exercised.
- Spec axis, partial against spec.md 'a worker state file with current epoch, totals and stop flag': worker-state-v1.json records next/active/epochs, with no totals and no stop flag. SIGTERM handling and status/stop belong to ticket 04 ('stop ... status across epochs (current epoch, totals, budget left)'), so this is deferred, not missing.
- Spec axis, design note: the next journey opens only once the newest one reports `waiting-finality` (proof admitted). An epoch whose commitment window closes before the previous epoch's proof is admitted will be missed. Its journey then picks a later epoch. The test proves 2 consecutive epochs under the simulator's timing, but whether real deployment timing keeps every epoch is not shown. Worth a check in ticket 06 (real local validator).
- Correctness, worker.ts attempt(): after a failed step it no longer sleeps per failure. The loop sleeps only when no journey made progress. While another journey is progressing (for example 96 proof submissions), a lagging-endpoint failure in one journey can use up its 10 retries in fewer than 10 x pollIntervalMs. That makes 'a transient observation is retried' weaker with overlapping journeys. Suggest sleeping or backing off per journey after a failure.
- Correctness, worker.ts attempt(): a JourneyLockedError makes the worker wait forever, never counting as a failure. If the orphaned miner hangs, the worker reports `waiting-journey-lease` with no timeout or exit. Acceptable for now; consider a bound or a status surface in ticket 04.
- worker.ts openWorkerState(): every store.lock() failure is reported as `state_root_locked` ('another worker holds the state root'). That includes an unsafe lock file, a missing flock binary, or a flock exit code other than 1. Now that JourneyLockedError exists, only that error should map to `state_root_locked`; anything else should get a distinct reason.
