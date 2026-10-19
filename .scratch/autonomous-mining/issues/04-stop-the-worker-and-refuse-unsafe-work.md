# 04: Stop the worker and refuse unsafe work

**What to build:** The worker supports stop (graceful, via command or SIGTERM) and status across epochs (current epoch, totals, budget left), and refuses to start new work when funds or the fee cap would be exceeded.

**Blocked by:** 03 (Keep mining across epochs and resume after a kill)

**Status:** ready-for-agent

**Size:** S

- [ ] stop leaves no orphaned miner process and a later start resumes cleanly
- [ ] Insufficient funds and fee-cap breaches refuse with JSON reasons in simulator tests
- [ ] status reports totals that match chain state
