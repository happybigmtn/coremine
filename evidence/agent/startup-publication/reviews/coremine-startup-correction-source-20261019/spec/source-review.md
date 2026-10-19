**CLEAR_AFFECTED_STARTUP_BOUNDARIES** for source `85e5e1d0c9d40cf0baf030016d9dfe998cc9f4e9` against evidence base `4360c1f4985f3247941ec8b47066788b4171f96a` (original source `b79b2b6`). Evidence: `52cf344a76536518d3245869ccba57e2f6a7d880`. **DATA_NOT_RUN**.

Both original P2 findings close in Source:

- **SPEC-COREMINE-STARTUP-001:** the supplied-data boundary requires actual nonempty strings for modulus/root before legacy parsing. Null, numeric, boolean, array and object values cannot reach `.removeprefix`. Malformed strings retain the existing redacted `ValueError` refusal path; no broad exception suppression was added.
- **SPEC-COREMINE-STARTUP-002:** configuration validation requires an exact JSON object before copying. File-loaded lists of pairs and other non-object JSON remain rejected. Valid object normalization and financial/domain validation retain their existing behavior.

The two added Python control definitions cover malformed field shapes/hex, direct and file-load shape rejection, valid canonical values/fingerprints, immutability, redaction and pending/not-ready results. They are **unrun**, as are the existing new startup tests and TypeScript compilation. Original static findings are not recast as executed failures.

All six packet records and three changed Git postimages match their hashes. The old load wrapper, legacy validation math, other configuration functions and13 existing Python methods retain their AST. Five original worker/transaction/checkpoint/Core dependencies remain byte-exact. TypeScript changes only the empty array declaration to `Array<string>`; native startup test bytes are unchanged.

Ticket254 requires “safe deployment/RPC/signer/funds/fee-cap validation before work or transaction submission.” This correction supports only supplied-data validation: readiness remains false and runtime admission pending. The original b79 adverse receipt and unaffected assessment are preserved.

No target execution occurred. Actual admission, durable worker, epoch/status/recovery, native/shared-supply acceptance, and all provider/continuous/live/public holds remain. A later offline validation plan or Root local phase needs separate eligibility; this receipt grants no runtime or publication authority.
