**CLEAR — affected fixture Source and retained static TypeScript DATA only. Cold runtime DATA remains NOT_RUN.**

Reviewed `2af248177c5b558004a0a3f52952036f58ae4cb5` → `bd088c9b4b40e1a776f412258f8018b968e9960f`, evidence `0a207767e2d72f8bdd054489e55ea801770741b4`. The only Source change copies `bytes(addresses.currency)` into `new Uint8Array(...)` for the existing local PDA helper’s mutable seed type. The encoded32-byte currency value, seed order, `native-epoch` label, latest-epoch u64, program/domain and refusal assertions are unchanged. Production is byte-exact; the complete test file differs only by this expression replacement. Prior full Source and stale-read correction reviews carry unchanged.

The original pinned configured `tsc --noEmit` failed TS2739 at967:61: readonly encoded address bytes lacked mutable typed-array methods. Actual child/outer exit1,0.432s, integrity0; units, host build, miner and SVM never started. That failure and27 raw members remain preserved. Its unused599.568s is not transferred.

The distinct corrected static preflight passed child/outer/integrity0 in0.408s with empty stdout/stderr. Verified19 new raw members,351 Source images,43 named inputs and4155 cache entries, including their before/after checks. Apart from the corrected test, normalized source/input hashes are unchanged. Four ignored artifact inputs explicitly reference the prior frozen execution paths; they were hash inputs only, not newly loaded or built. Compiler/config/cache identities remain exact.

Manifest SHA256: `b4c5751b41c2f9e6fea74b5f81033b655faaecb29c9150f7645140fa52a1887b`; corrected test SHA256: `6f4649f43a42837804b943e633a81078eb142bc9f49dd63d0531e108eb65a963`.

This resolves the observed static diagnostic only. No new unit, full-proof, transaction, fee/rent/CU or recovery success is established. The two cold SVM journeys, full worker, pre-C executable/layout admission, budgeted PDA, later lifecycle, shared supply/full costs/live/public qualification and every original provider/operation hold remain open. No execution or new authority is supplied by this review.
