# Changelog

## Unreleased

- Retry, rather than retain, a finalized mining transaction whose own
  check/advance epoch prefix refused with `WrongDomain` or `EpochAdvanceRequired`
  after the latest epoch moved in flight. Other finalized failures stay terminal.

- Add a finite native root/ordered-leaves worker with a separate plan-bound journal,
  private aggregate bytes, staged membership recovery and atomic collection.
  The corrected local16-client/29-TypeScript gate passes; affected review remains
  required before private publication. Original failed controls are retained.

- Add separate native root/published-leaf records and full-depth staged ordered
  membership for zero/key/Ed25519/PDA claims sharing the existing claim registry.
  The staged legacy transport/compiled16-leaf decision and bounded affected
  Source/DATA reviews are recorded in the root/leaf packet.


- Add immutable runtime PDA pre-work authorization, expiry-only fixed refunds and
  a distinct finalized/fenced finite PDA-worker checkpoint. Retain key signatures,
  the full proof and post-proof handoff, shared claims and conserved collection.
  Bounded local results require independent affected Source/DATA review.


- Add recipient-authorized native reward tip admission, immutable term sidecars,
  exact payee routing and clipped two-payment collection. Genuine Ed25519
  precompile and transaction co-sign controls, real both-token lifecycle tests,
  second-mint rollback and finite client packet tests pass locally. PDA recipient
  self-authorization and durable paid-tip worker support remain open; independent
  affected review is required before publication.

- Propose immutable native airdrop-v3 claims with durable recipient receipts, role-free native recipients, atomic ATA/claim bundles and depth-preserving staged proof transport; source only, with independent affected reviews, generation, compilation and runtime acceptance pending.

- Compile initialization-only v2 Gate-derived mint PDAs and generate actual Anchor v2 interfaces; retain owned local loader, both-token initialization, wrong-domain rollback and genuine old-state lifecycle results. Independent affected reviews and full release qualification remain open.

- Add an independent native supply-gate program owning mint authority, immutable schedule snapshots and burn-resistant cumulative ceilings; verify genuine mining collection and durable-client recovery through the gate.

- Fix standalone advancement self-CPI with distinct latest/last-seeded epochs using an explicit executable account.

- Require authenticated atomic advancement on all existing native proof/economic/rent actions; retain unsigned simulation, exact-wire recovery and readonly no-op scheduling.

- Preserve mining-only source history from PRRP and the original extraction failures.
- Build the token/mine and their original contract tests independently of exchange contracts.
- Keep the reference command focused on mining, tip and emission vectors.
- Check all 55 original mining-reference assertions using a standalone arithmetic oracle.
- Parameterize EVM token metadata and airdrop ceilings in one core implementation.
- Preserve PRRP's named constructor/configuration compatibility adapters.
- Build exact chain-bound unsigned artifacts for two independent currencies.
- Retain real local interrupted-resume/commit/prove/collect/continue receipts on chains31337/31338.
- Publish per-configuration reference vectors checked against native C proofs.
- Add an Anchor v2 native32-byte deployment/epoch/recipient mining lifecycle with real token minting.
- Keep all 64 primality witnesses and RSA2048 verification in resumable proof progress.
- Check duplicate admission, delayed collection, integer dust and account-rent recovery in local SVM.
- Extend the checkpointed GMP miner with explicit native Solana transcript commands, retaining release checks.
- Add an IDL-driven Kit native client with durable signed-transaction reconciliation and actual SVM crash/restart coverage.
- Keep simulation unsigned and append-upload recovery pending until finalized, preserving one journaled signature across rollback.
- Persist finalized read fences across restart and expiry so lagging RPC state cannot select a duplicate proof upload.
- Use native token interfaces for both token programs with checked mint/balance conservation and wrong-program rollback controls.
- Keep native seed fixing idempotent and allow early void only after genuine starting-hash retention expiry.
- Add a standalone one-step native epoch advancement instruction with typed self-CPI and nonblocking hash-unavailability events.

- Add a finite durable v3 airdrop client, exact entitlement journal, checked staged-proof resume, atomic ATA+claim and permanent-receipt-aware rent recovery. Preserve original mining persistence/recovery through a mandatory-format shared checkpoint module.
