# Standards: startup boundary correction

**SOURCE CLEAR for this affected correction; DATA NOT_RUN.** Reviewed `4360c1f4985f3247941ec8b47066788b4171f96a` → `85e5e1d0c9d40cf0baf030016d9dfe998cc9f4e9` (production edit `e879494`), sealed by evidence-only `52cf344a76536518d3245869ccba57e2f6a7d880`. Exactly three leased paths,33 insertions/2 deletions. Reuse unchanged b79 assessment; original adverse reports and `version01` remain intact.

**STD-STARTUP-DATA-001 closed in Source.** The supplied-startup boundary now requires nonempty actual strings for both modulus and airdrop root before legacy validation. JSON null/bool/number/array/object cannot reach `.removeprefix()`. Malformed strings still use existing hexadecimal/length checks and the deterministic `invalid_manifest` refusal; no broad exception catch conceals unrelated defects.

**STD-STARTUP-DATA-003 closed in Source.** `validate_configuration` now rejects non-dictionaries before copying. Both direct calls and file loading reject a complete JSON array of key/value pairs, preserving the old object-only file domain. The load wrapper and validation body after the new type guard remain AST-exact; this closure depends on the guard, not body identity alone.

**STD-STARTUP-DATA-002 closed.** The successful TypeScript result uses a local `Array<string>` declaration, following the applicable documented Solana TypeScript convention. No TypeScript semantic or compiler result is inferred.

The two added Python test definitions cover both hex fields across JSON types/malformed strings, redacted pending/not-ready output and immutability, plus direct/file object-domain rejection and canonical normalization/fingerprints. All13 prior Python methods remain AST-exact; the four TypeScript test definitions and all other old client bytes remain unchanged apart from the style correction. Manifest, all three Git postimages, unchanged TypeScript test and both declared artifacts were verified.

No additional documented-standard breach or material heuristic advisory. All new tests, TS compilation and runtime remain **UNRUN**; there is no executed RED/GREEN claim. Returned consistency remains `ready_to_mine:false`/`runtime_admission:pending`. Full worker/entrypoint, live deployment and signer admission, authentic work/proofs, lifecycle recovery, fees/funds and private-state observation remain unfinished. No test, compiler, worker, transport, RPC, key, signing, deployment or public authority follows. All original provider/continuous/live/native holds remain; Root alone owns Main/remotes.
