# 04: Stop the worker and refuse unsafe work

**What to build:** The worker supports stop (graceful, via command or SIGTERM) and status across epochs (current epoch, totals, budget left), and refuses to start new work when funds or the fee cap would be exceeded.

**Blocked by:** 03 (Keep mining across epochs and resume after a kill)

**Status:** done

**Size:** S

- [x] stop leaves no orphaned miner process and a later start resumes cleanly
- [x] Insufficient funds and fee-cap breaches refuse with JSON reasons in simulator tests
- [x] status reports totals that match chain state

**Resolution (2026-10-19):** The worker now stops gracefully on SIGTERM or the `stop` command (no orphaned miner, leases freed, a later `start` resumes the same state root), refuses fee-cap breaches and insufficient funds with JSON reasons, and `status` reports epoch totals and budget left matching the chain. Merged as be53b53 (merge of ticket/am-04 at 0ceb096). On the merged main: `npm run check` exited 0, `npm test` passed 79/79, and `cargo test -j 6 --test native_client` passed 43/43 in 533.4s, including both native_worker_ tests (classic and Token-2022).

**Follow-ups:**

- Spec deviation: the stop flag is a separate file, `<stateRoot>/stop-request-v1.json`, not a field in `worker-state-v1.json`, because the running worker is the only writer of its state file.
- No cumulative spend cap yet. 'Budget left' means balance above the reserve plus whether one more epoch is funded (101 x fee cap + rent cap + reserve). A total-spend cap in the config (e.g. `budget.maximumSpendLamports`) would need a binding decision and is not built.
- The check before each new epoch does not budget for the open epochs' remaining collect and cleanup transactions, or for rent on later epoch accounts. The per-transaction guard still protects the reserve.
- The fee-cap and funds refusals in the simulator are simulated by the test RPC (a higher fee quote, a lower reported balance). Pre-work and rent-cap refusals ('Native allocation rent exceeds mining budget') are not covered by a worker-level test; the rent-cap breach is still a plain retried error, not a refusal.
- While reading an idle state root, `status` and `stop` hold its lock briefly, so a `start` at that exact moment refuses `state_root_locked`. This is documented.
- `totals.transactions` counts journal actions; a transaction that landed and failed is in feeLamports but not in the count.
- The ticket 02 follow-ups still stand: `deployment_not_admitted` also covers RPC outages; the paused status wording; `EPOCH_TRANSACTIONS` is hard-coded.
- For the merger: set TMPDIR to a home-disk directory for the cargo tests, and build perp_miner (`make -s -C perp_miner`) before `npm test`, or miner-lock.test.ts fails.
- Verification (worktree /home/r/Projects/coremine-worktrees/am-04-2026-10-19 at 0ceb096, fixed point 6e2a0f7): the miner was rebuilt (`make -s -C perp_miner`), `npm run check` exited 0, `npm test` passed 79/79, and `cargo test -j 6 --test native_client` passed 43/43 in 533.6s with TMPDIR on the home disk. That run includes both native_worker_ classic and Token-2022 tests, so the 2/2 worker rerun is covered too. The worktree is still clean.
- Review method: no Agent tool was available in this run, so I did the two-axis review (Standards + Spec) myself instead of in parallel sub-agents. The repo documents no coding standards (no CONTRIBUTING, CODING_STANDARDS, AGENTS or CLAUDE file), so the Standards axis applied only the smell baseline.
- Spec: all three ticket 04 criteria are met and covered by the simulator test (solana/tests/native_worker_svm.ts). (1) SIGTERM and the `stop` command end a held miner wrapper and its child, every journey lease is free afterwards, and a later `start` carries on with the same state root. (2) A fee-cap refusal mid-journey and an insufficient_funds refusal before a new epoch both give JSON reasons; the mid-journey refusal exits 2 and a later resume continues the journey. (3) `status` totals (transactions, feeLamports, rewardTokens, epochs) and budget numbers are checked to be exactly equal to the bank ledger and the payer balance. The reward formula `budget / count` matches the program's collect logic (programs/solana/src/instructions/native.rs:809).
- status robustness: `status` computes rewardTokens by fetching every collected epoch's nativeEpoch account. close_native_epoch is permissionless once the epoch is fully collected and is no longer the latest or last-seeded epoch, so anyone advancing can close it. Once one is closed, the whole chain section, including the unrelated payer `budget`, turns into `chainError`. Suggested follow-up: record each claim's reward in the journey when it is collected, or fall back per epoch, and keep the balance read separate from the reward fetch (solana/client/worker.ts, status()).
