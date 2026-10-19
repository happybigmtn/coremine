# 12: Switch PRRP to pinned Coremine and delete duplicate mining sources

**What to build:** PRRP depends on a tagged Coremine commit for its mine, token, miner and reference code, and its duplicate copies are deleted; PRRP's suites pass on the pinned version.

**Blocked by:** 11 (Make the kit generic with PRRP as one configuration), PRRP first-playable-998 ticket 13 (owner decided: after first-playable)

**Status:** ready-for-agent

**Size:** L

- [ ] PRRP pins a Coremine tag (contracts remapping and Python dependency)
- [ ] PRRP's duplicate mining contracts, miner and reference modules are deleted
- [ ] PRRP's mining, exchange and journey suites pass on the pin
- [ ] Work happens in papertrade-sim and does not overlap a running hash-verifying experiment
