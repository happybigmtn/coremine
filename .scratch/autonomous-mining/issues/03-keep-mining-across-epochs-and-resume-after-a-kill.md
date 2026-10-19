# 03: Keep mining across epochs and resume after a kill

**What to build:** The worker loops epoch after epoch (start or seed when due, prove, collect, clean up) with one state directory per epoch, and a killed worker resumes where it stopped without double-spending or losing a claim.

**Blocked by:** 02 (Start a Solana mining worker from one command (one epoch))

**Status:** ready-for-agent

**Size:** M

- [x] A simulator test runs at least two consecutive epochs through collection
- [x] Killing the worker mid-epoch and restarting completes that epoch and continues
- [x] Rewards, fees and rent reconcile exactly across the run
