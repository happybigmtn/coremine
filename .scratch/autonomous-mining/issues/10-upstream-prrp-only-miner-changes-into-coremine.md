# 10: Upstream PRRP-only miner changes into Coremine

**What to build:** Changes that exist only in PRRP's copy of the miner (startup work in mine_epoch, allow_recipient_sender, and any other PRRP-only diffs) are brought into Coremine with tests, so Coremine's miner is a superset before PRRP switches to it.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Size:** S

- [ ] A diff of the two miner trees shows no PRRP-only behaviour left
- [ ] Coremine's miner tests pass with the upstreamed changes
