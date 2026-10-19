# 02: Start a Solana mining worker from one command (one epoch)

**What to build:** The tracer for statement 42: one documented command starts a worker from a config (two RPC URLs, keypair path with strict permissions, currency, recipient, deployment manifest, budget, miner binary, state root). Before any signing it runs mandatory preflight (genesis, deployment admission, signer possession, balance against budget, fee cap), then mines one epoch to collection and prints JSON status.

**Blocked by:** 01 (Fix the open low-severity review findings)

**Status:** ready-for-agent

**Size:** M

- [ ] On the simulator, the command takes a fresh state root from cold start to a collected epoch
- [ ] Each preflight failure refuses before any transaction with a distinct JSON reason
- [ ] Status is printed as one JSON document
