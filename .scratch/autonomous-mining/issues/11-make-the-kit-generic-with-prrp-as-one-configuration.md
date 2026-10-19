# 11: Make the kit generic with PRRP as one configuration

**What to build:** PRRP-specific chain layers, release approvals, names and comments move out of the kit source into a PRRP configuration, and both EVM and Solana have at least two named configurations, so another project can deploy a coin without PRRP names.

**Blocked by:** 01 (Fix the open low-severity review findings), 10 (Upstream PRRP-only miner changes into Coremine)

**Status:** ready-for-agent

**Size:** M

- [ ] Kit sources contain no PRRP-specific names outside the PRRP configuration
- [ ] Two named configurations build and pass tests on each chain family
- [ ] PRRP-configured artifacts are byte-identical to before (or the differences are explained)
