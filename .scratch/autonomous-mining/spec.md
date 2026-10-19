# Spec: Autonomous Coremine mining worker and PRRP adoption

**Status:** ready-for-agent · Synthesized 2026-10-19 from a code-grounded review of Coremine main (c5547d4), PRRP ticket 254 and owner statements 40–42. Tickets: `issues/` (work the frontier: any ticket whose blockers are done).

## Problem Statement

An agent in a chat cannot yet start autonomous mining with Coremine. The Solana client can mine one already-seeded epoch, and pieces exist (deployment admission, fee budget guard, start/seed logic, journal pause/resume), but nothing joins them into a worker that runs epoch after epoch from one command with safe preflight and JSON control. The EVM worker loops but loses committed epochs on restart and lacks preflight and control. PRRP still carries its own drifted copy of the mining code.

## Solution

One documented command per chain family starts a durable, user-paid worker that preflights deployment, RPC, signer, funds and fee caps before any signing, then mines epoch after epoch (start or seed, prove, collect, clean up) with JSON status, resume and stop, and no coordinator, hosted API or aggregator. Accept it locally on the simulator and on a real local validator. Then make the kit generic and have PRRP pin it and delete its duplicates (after PRRP's first-playable).

## User Stories

1. As an agent in a chat, I want to start mining with one command and a config file, so that I can mine without a coordinator.
2. As a miner, I want preflight to refuse before signing if the deployment, RPC, signer, funds or fee cap are wrong, so that I never waste fees.
3. As a miner, I want the worker to keep mining epoch after epoch, so that I don't have to babysit it.
4. As a miner, I want a killed worker to resume without losing a claim or double-spending, so that crashes are harmless.
5. As a miner, I want stop and status as JSON, so that an agent can control and report on the worker.
6. As a miner, I want the worker to refuse work that would exceed my budget, so that costs are capped.
7. As a miner, I want a transaction that lands just after an epoch boundary to be retried, not to halt the worker (done 2026-10-19).
8. As an EVM miner, I want the same bar: persisted jobs, preflight, status and stop, so that both chain families behave alike.
9. As a project deploying a coin, I want to prepare a currency deployment offline from a profile, so that I can review it before signing.
10. As a new user, I want a short README to deploy a coin and start mining, so that I can begin without reading process history.
11. As the owner, I want per-epoch cost measured against a baseline, so that I can decide on cost reductions.
12. As another project, I want the kit to be generic with PRRP as one configuration, so that I can reuse it.
13. As PRRP's maintainer, I want PRRP to depend on a pinned Coremine and drop its duplicate mining code, so that there is one source of truth.

## Implementation Decisions

- **Owner decisions (2026-10-19):** Codex is retired; PRRP adopts pinned Coremine only after PRRP's first-playable (PRRP ticket 13); the shared cross-chain currency waits for an owner bridge choice.
- **Worker shape (Solana):** a TypeScript entrypoint with start, status, resume and stop; config of two RPC URLs, keypair path with strict permissions, currency, recipient, deployment manifest, budget, miner binary and state root; deployment admission becomes mandatory; one state directory per epoch (the existing single-epoch client pins one epoch per directory); a worker state file with current epoch, totals and stop flag; SIGTERM handling and a lease on the native prover process.
- **Worker shape (EVM):** extend the existing keep-mining worker rather than writing a new one; persist its jobs; running on non-local chains remains an explicit opt-in.
- **Generic kit:** PRRP chain layers, release approvals and names move into a PRRP configuration; PRRP-only miner changes are upstreamed first so Coremine is a superset.

## Testing Decisions

- The seam is the worker's JSON command interface, exercised first over the in-process Solana simulator (multi-epoch, kill and resume, stop, refusals, exact reward/fee/rent conservation) and then over a real local solana-test-validator; on EVM, over anvil with a real worker restart.
- Good tests check external behaviour (JSON outputs, chain state), not internals; changes are driven test-first and reviewed.
- Prior art: the native_client simulator suite and IPC harness, the TypeScript transaction tests, and the keep-mining anvil scenes.

## Out of Scope

Public-network deployment of Coremine coins, the shared cross-chain currency implementation (until a bridge is chosen), hosted or relayed mining services, and any real-capital signing.

## Further Notes

Owner/external inputs only for public deployment: an RSA-2048 modulus with unknown factors (the fixture's factors are public), deployment keys, funded wallets and public RPC endpoints. Everything in the critical path to a local end-to-end worker is agent-doable.
