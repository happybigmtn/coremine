# Cleanup first validation and literal-only repair

Tested Source: `192eef718ea84d9f3b5d483005a5018d63c33763`.
Correction: `d6482af6cf33fbc2d39e2ed741f76c93864fbcfc` (one line only,
`solana/tests/native_client_svm.ts:455`). SDK address parsing rejected the new
probe's shortened Instructions sysvar literal: decoded length27, required32.
The correction uses the exact canonical literal already used by the client.
Corrected file SHA256: `c5355a5bdbcaba342d71bf2aca7ab8143accbe1434b0df468cc8aec598188f14`.
No corrected compiler/runtime invocation has run.

Pinned offline TypeScript checking passed, exit0/0.416s. The four focused
`direct_cleanup_` owned-SVM cases compiled, then failed:0PASS/4FAIL, exit101,
6.65s tests/8.607s wrapper. Every failure occurs in `cleanup-controls` before
constructing/submitting the wrong-refund rollback probe. This is a real failed
gate, not four successful cleanup journeys.

Before that failure, each bank genuinely executed101 successful transactions,
including the unchanged89 proof steps, proof admission and collection. The four
retained checkpoint files each contain exactly one completed `collect`,89 proof
actions, no cleanup action and no pending wire. The raw404 successful records
have passing payer/rent equations and2,020,000 fee lamports in total. Those fees
and unrecovered account rent belong to incomplete journeys. They do not establish
full lifecycle cost, successful cleanup, refunds or savings. The final
token/supply/count assertions, rollback probe, atomic/fallback cleanup crash
controls and closed restart were not reached. Their assertions remain intact.

All tracked Source hashes before/after the invocation match. Admitted cached
Mine `b95dc42a…65d897`, Gate `3d71426f…01545` and controller
`ab0cd7f6…126e`, actual IDL and lock hashes match both before and after. Versions
are Node26.8.2, hostRust/cargo1.97.1, Anchor2.0.0-rc.2, Kit8.3.0 and TypeScript7.0.2.
No SBF rebuild, syscall probe, full suite/Python replay or network operation ran.

`validate.sh` is the exact admitted command script. `cleanup-{strict,four}` raw
stdout/stderr/meta, `versions.stdout`, source hashes, input admission/postchecks,
failed checkpoints and `failure-resources.json` are pinned by
`failure-manifest.json`. Compiler/test stage total9.023s plus a conservative1s
metadata allowance charges10.023/600 active seconds;589.977 remains in this same
phase, subject to the original review-before-corrected-runtime direction.

Original affected reviewers should assess only the canonical literal delta and
this failed DATA, reusing unchanged production Source votes. Root schedules any
corrective invocation after those affected votes; none ran automatically. Original
usage/cyber failures, all external/continuous/live-window/native/public holds,
full verification and separate native/shared-supply requirements remain intact.
