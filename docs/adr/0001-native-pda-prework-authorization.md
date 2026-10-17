---
status: accepted
date: 2026-10-17
---
# Native PDA recipients authorize paid work before computation

[Section4, “The reference miner program,” Keys paragraph](../specs/prrp/token-and-mining.md) requires exact recipient authorization before paid computation; key recipients must still produce and verify that signature. A PDA has no signing key. The existing [PDA handoff](../../solana/programs/solana/src/instructions/pda_tip.rs), `authorize_native_pda_tip`, already requires verified work, so it cannot establish earlier consent. The accepted design is an additive, immutable, Mine-owned canonical **pre-work consent receipt**, created by the recipient's genuine runtime `invoke_signed` before work. Recognizing this receipt as the native PDA equivalent of section4's key signature is an accepted Coremine-only design adaptation under the owner’s native Solana scope, not literal Ed25519 parity or a key-mode exception. Existing key signatures, zero-tip gifts, proof verification, admission guards and supply remain unchanged.

The receipt binds the existing complete native authorization digest: genesis, Mine, currency, epoch address/number, recipient, positive u64 tip and tagged optional32-byte payee. It additionally binds the fixed epoch seed, controller, logical submitter=PDA, original rent-refund payer and proof deadline. Initialization requires a seeded epoch, `0 < tip <= configured epoch budget`, and the current work-window guards including `Clock < commitDeadline`; receipt address derivation, owner and full fields must be canonical. Genuine recipient `Signer` authority must come from `invoke_signed`, with canonical same-currency Advance/Check immediately before the controller instruction. Account ownership or an off-curve address alone supplies no authority. No update, admin substitute or mint/count permission is added. An open route resolves to the PDA; the sponsor funds fees/rent independently.

Before C work, the finite client reads the receipt and its epoch/configuration finalized, validates every binding and persists the receipt identity plus their maximum context slot. Subsequent/restarted reads retain that monotonic minimum-context fence; absent, provisional, stale or mismatched approval cannot start work. This requires a new versioned checkpoint kind, not fake Ed25519 bytes or reinterpretation of existing records. Matching approval can support resume; changed terms require new genuine approval. The original post-proof handoff, complete RSA2048/64-round predicate, windows, shared claim identity and one-count minting remain required. Approval alone cannot admit a proof.

The receipt remains immutable through `proofDeadline`. Close/refund is permitted only for `Clock > proofDeadline`, to its fixed original payer. Initialization remains forbidden at/after `commitDeadline`, so closing or recreating an account cannot reopen approval. This costs a real transaction, rent and finalized-read delay inside the work window; existing10s/14s examples remain unqualified. No live feasibility or public authority is inferred.

## Considered options

- Keep PDA paid workers unsupported: preserves literal key-only section4 Keys rule but leaves native program-recipient recovery incomplete.
- Use only the post-proof handoff: authentic at admission, too late for pre-work authorization.
- Accept an owner/admin key or controller assertion: does not prove the recipient's runtime authority. A PDA cannot supply a genuine Ed25519 key signature.
- Use the immutable runtime receipt: adds rent, state lifetime and finality dependencies, while establishing recipient authority before computation without weakening proof verification.

## Required distinguishing controls

At design-only acceptance (`f007a00`), implementation and all controls below were unrun. Subsequent bounded implementation/results are described in [the native pre-work notes](../native-pda-prework.md). This ADR supplies no implementation, executable, proof, economic or public-operation clearance.

1. First RED: in an owned seeded epoch with no C values/proof, the current post-proof handoff cannot create pre-work consent and the paid client refuses the PDA before work. Retain exact refusal and zero computation/transaction-signing/submission effects.
2. Actual controller `invoke_signed` creates approval before the work deadline. Forged/on-curve or merely Mine-owned signers, wrong controller/deployment/epoch/seed/recipient/u64 amount/tagged route and late/unseeded initialization and over-budget tips refuse. Assert no partial receipt/rent/economic writes after refusal, distinguishing a separately valid standalone Advance.
3. Genuine provisional/stale-bank snapshots and wrong receipts refuse before C; finalized matching approval starts work. Restart preserves the exact receipt/domain/fence. Changed terms require new approval rather than a new interpretation of the old receipt.
4. Both Token programs complete full work, interrupted resume, the existing exact post-proof handoff and atomic collection. Verify open-route=PDA, sponsor separation, duplicate/admission replay, one count, exact split and token/counter/fee/rent conservation.
5. Approval is not consumed by a read or restart. Closing at/before the proof deadline refuses; closing after it refunds only its original payer. Late recreation, cross-epoch reuse and claim-account closure cannot reopen work or produce a second reward.

Both original design-only axes found no blocker; Root accepted this design under owner statement18/direct native Solana scope. Independent affected Standards and Spec/funds Source/DATA reviews remain required before implementation acceptance. Full native/shared/public scope and original external/continuous/live/RPC/window/123/238/SERVER/211 holds remain open.
