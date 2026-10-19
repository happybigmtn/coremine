# 06: Smoke-test the worker on a real local Solana validator

**What to build:** The worker runs against a local solana-test-validator (real slots and slot hashes) with short windows and a small T, using the v3 deployment tool, and mines at least one epoch to collection.

**Blocked by:** 04 (Stop the worker and refuse unsafe work), 05 (Prepare a currency deployment offline on the v3 interface)

**Status:** ready-for-agent

**Size:** M

- [x] One script starts the validator, deploys, runs the worker and tears down
- [x] At least one epoch is collected and reconciled against chain state
- [x] The script is documented and runnable by a new agent
