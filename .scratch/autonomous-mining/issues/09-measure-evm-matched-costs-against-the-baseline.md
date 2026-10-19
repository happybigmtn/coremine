# 09: Measure EVM matched costs against the baseline

**What to build:** The matched-cost fixture (branch coremine/evm-matched-cost-artifact-capture-20261019, 080909d on 8fceb80) is rebased onto main, re-pinned, run, and reports the per-epoch cost of current CoreMine versus the baseline on the same snapshot and proof, with a break-even (statements 40–41).

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Size:** S–M

- [x] The fixture runs on main and its byte-equality checks pass after re-pinning
- [x] A dated cost report states gas per epoch for both and the break-even
- [ ] The two source branches are deleted after integration
