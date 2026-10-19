Affected Standards Source: **CHANGES_REQUIRED** for `33995415426a39bb2a8e2003abce8078a0e6c806` on `96723375827dbfd6ed763b4935d2464c8649ac11`. Evidence `872bb0ac9fc2aa2349f11cd7e5df3a1ab51913b9`. Runtime/typecheck remain **UNRUN**; the unchanged 848/967 admission clearances retain their original scope.

**P2 — STD-COREMINE-ADMISSION-BANK-001:** the fixture assumes LiteSVM installs programs at slot zero. At `native_client.rs:398`, both new controls immediately assert `installation_clock.slot == 0`. The exact pinned LiteSVM0.18 implementation instead initializes Clock from `MAINNET_DEFAULT_SLOT`, the maximum cached feature activation slot: **447552000**. Thus neither proposed control reaches currency creation or admission.

Removing that assertion alone is insufficient: `native_admission_program_input` reconstructs ProgramData with `slot:0` at line107, while the actual default program loader and Mine/Gate `add_program` serialize the installation Clock slot. The strict equality at line114 would then fail for upgradeable programs. This is a static compatibility counterexample, not an executed test failure.

Bind the independently known cached installation-slot policy consistently through the initial check and expected ProgramData reconstruction. Preserve exact artifact/allocated-account hashes, authority checks and comparison against actual installed state; do not replace trusted expectations with RPC-returned hashes or weaken equality. A faithful corrected proposal must retain both-token positive admission and wrong-pin/stale refusal controls.

The remaining affected design is coherent: ordered duplicate/null batch reads use one selected bank and its Clock; minContextSlot refuses stale observations; private host input hashes are checked before Node RPC; constructor expectations derive from setup inputs. New controls intend genuine currency creation followed by no-C admission/refusal, with setup fees kept separate from zero-send refusal claims. All36 old Rust test bodies remain byte-exact.

I verified all22 sealed Source/evidence/cached-source/artifact records and the seven unchanged Git images. The wrong-lock-path assembly failure remains preserved; it ran no target. No new heuristic advisory was found.

The proposed strict60+15 then host-only2-control180+15 sequence is blocked by this finding. No bank/runtime, full admitted lifecycle, mining proof, worker, shared-supply, live/public or full native qualification follows. Provider holds remain unchanged. Exact pins and the primary-source call chain are in JSON.
