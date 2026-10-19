# 01: Fix the open low-severity review findings

**What to build:** Coremine's open review findings are fixed test-first: the Solana miner wrapper reports the real crash cause (exit code before parsing output); proof chunk uploads carry an expected offset so a retried chunk cannot be appended twice (program change, rebuild, vectors); CoreMine refuses a zero-address recipient; the Elysium chain layer fails instead of silently returning block 0; the aggregator driver handles the chain_tag settled rule and refuses a positive tip with no resolved payee.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Size:** S–M

- [x] Each finding has a failing test before its fix
- [ ] The native_client simulator suite, TypeScript tests and forge default profile pass
- [x] Program and vector changes are rebuilt reproducibly and recorded in the changelog
