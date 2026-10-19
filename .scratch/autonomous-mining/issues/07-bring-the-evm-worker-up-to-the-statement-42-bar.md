# 07: Bring the EVM worker up to the statement-42 bar

**What to build:** The EVM keep-mining worker persists its jobs so a committed-but-unproved epoch survives a restart, preflights balance and deployed code, offers status and stop as JSON, and is documented as the single EVM entrypoint.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Size:** M

- [ ] An anvil test restarts the real worker mid-run and every committed epoch is still proved and collected
- [ ] Preflight refuses on missing code or insufficient balance with JSON reasons
- [ ] Docs name it as the EVM entrypoint; running on a non-local chain stays an explicit, documented opt-in
