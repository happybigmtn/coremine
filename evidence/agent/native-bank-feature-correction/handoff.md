# Bank accessor feature closure — SOURCE ONLY

Proposed correction of STD-COREMINE-BANK-001, independently confirmed by both original reviews. Exact cached LiteSVM0.18 gates get_fee_structure and get_feature_set_ref on persistence-internal; its Cargo feature is empty and introduces no additional dependency. This one-line dev-dependency addition enables that feature alongside the existing precompiles feature. Cargo feature unification is the intended accessor availability for the same LiteSVM package; actual resolver/compiler behavior remains UNRUN.

The fee/IPC implementation and every test assertion are byte-identical to frozen11a/0ff. Cargo.lock is unchanged, pending a separately eligible real offline resolver; no fabricated lock/generation or executed compiler result. The separate6d signer correction is not composed here. Both original adverse reports remain pinned and unchanged; both affected Source votes are required.

No Cargo resolution, compilation/typecheck/import/test/SVM/signing/RPC/miner/native/external/public/continuous work occurred. Genuine both-token bootstrap, bank recovery/ALT/nonce limits and full worker/native/shared/public criteria remain open. Original refusal and all specific continuous/live/externalRPC/window/123/238/SERVER/211 holds remain intact. Root alone integrates Main/remotes.
