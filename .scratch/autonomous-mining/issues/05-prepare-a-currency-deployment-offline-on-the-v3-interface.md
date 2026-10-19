# 05: Prepare a currency deployment offline on the v3 interface

**What to build:** The deployment-preparation tool (WIP commit 47a0049 on coremine/native-window-profile-20261017) is ported to the current v3 create-currency interface: it builds the unsigned instructions offline from a profile, checking windows against work budgets, never signing or sending.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Size:** S

- [x] The tool type-checks and its tests pass on main
- [x] Its output is accepted by the existing deployment admission check after a local deployment
- [ ] The WIP branch is deleted once ported
