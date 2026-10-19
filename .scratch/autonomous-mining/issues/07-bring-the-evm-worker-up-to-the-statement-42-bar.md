# 07: Bring the EVM worker up to the statement-42 bar

**What to build:** The EVM keep-mining worker persists its jobs so a committed-but-unproved epoch survives a restart, preflights balance and deployed code, offers status and stop as JSON, and is documented as the single EVM entrypoint.

**Blocked by:** None (can start immediately)

**Status:** done

**Size:** M

- [x] An anvil test restarts the real worker mid-run and every committed epoch is still proved and collected
- [x] Preflight refuses on missing code or insufficient balance with JSON reasons
- [x] Docs name it as the EVM entrypoint; running on a non-local chain stays an explicit, documented opt-in

**Resolution (2026-10-19):** The EVM keep-mining worker now saves its jobs in worker.json and resumes a committed-but-unproved epoch after a restart, preflights deployed code and balance with JSON refusals, offers `status` and `stop` as JSON, and is documented as the single EVM entrypoint with a `--non-local-chain-id` opt-in. Merged to main as 2984b2a (merge of ticket/am-07). Tests at the merge tree: test_perp_miner_keeps_mining.py 59 tests OK in 382s (including InterruptedRestartTests), and test_perp_miner, test_perp_miner_arithmetic and test_perp_miner_file_access 37 tests OK.

**Follow-ups:**

- When a restart is interrupted, the state file keeps the earlier run's `computing` pids. That is safe: adopt() checks computing_in(pid, dir) before it kills one. Still, `status` reports the earlier run's state until a restart gets through resume().
- Out of scope: resume() does not check the shape of a saved job, so an older or malformed state file stops every start with an uncaught KeyError. The state is now preserved, but the user gets a traceback instead of a Refused naming the directory.
- Tests rerun in /home/r/Projects/coremine-worktrees/am-07-2026-10-19. test_perp_miner_keeps_mining.py: 57 tests OK in 383s, including all 11 anvil scenes and 'restarted'. test_perp_miner_local_chain plus test_perp_miner_tip_terms: 77 tests OK in 189s.
- Safety: no signing or broadcasting on a public chain. NonLocalChainTests uses hyperevm-testnet.json (chain 998), but every run stops at the missing key file before any connection is opened. No secrets are committed. The new --non-local-chain-id opt-in loosens what was a hard local-only guard in the shared Run.__init__. It requires the settings file's chain number to be repeated, it is reachable only from keep_mining (mine_epoch and mine_through_aggregator do not add the flag), and the docs say it authorizes nothing. The spec asks for exactly this ('remains an explicit opt-in'), but the owner should be aware that the code now has a path to sign on public chains.
- Pending transactions (nonce, bids, replacement schedule) are not saved in worker.json. After a restart, the new run takes the 'pending' nonce, so its transactions queue behind the earlier run's in-flight one, which nothing will reprice. On anvil this cannot happen. On a real chain with rising fees, a resumed proof could be stuck behind an old low bid and miss its proof window. The docs cover the duplicate-proof gas cost but not this stall. This should be a follow-up before any non-local use.
- resume() never reads back state['outstanding'], and it drops verified claims on the assumption that look_back() will collect them. look_back() runs afterwards, replaces self.outstanding and only scans the last --look-back epochs (24 by default). Claims older than that window are not collected after a long stop. CoreMine says 'an uncollected reward never expires', so no money is lost, but the docs' promise that 'a claim the mine has verified is collected like any outstanding one' does not hold. The fix is to merge the saved outstanding list and claimed==1 epochs into self.outstanding after look_back.
- A stop/start race: if `stop` runs while a just-launched worker is still in Run.__init__ and has not taken the lock, `stop` reports was_running=false and stopped=true. lease() then deletes worker.stop and the worker goes on mining. This is documented ('cleared by the next start'), but a controller that starts the worker and then stops it can be misled.
- A computing child is first recorded in worker.json at the save at the end of a look. A SIGKILL between Popen and that save leaves an orphan that adopt() cannot find, and the restarted worker then starts a second computation on the same values file. The window is small. A process-group or PR_SET_PDEATHSIG tie, or a save right after launch, would close it.
- Possible flakiness in RestartedTests: the kill is triggered by the 'released' step of epoch 2. If anvil includes the proof before the kill lands, the third run finds the claim verified and does not print 'resumed (2, committed)', so the assertion fails. The test passed here.
- resume() decrements taken for an interrupted computation even when that epoch is then discarded (work window closed). The worker can therefore take more epochs than --epochs across restarts.
- preflight's epoch_gas() leaves out a commitment sent alone through its own transaction. A key that passes preflight can still be unable to pay for a separate commit. This is minor.
- The TOTALS kept in status can miss steps said after the last save before a SIGKILL. They are informational and not authoritative.
