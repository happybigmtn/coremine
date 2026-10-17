# Owned local mint-v2 result

Existing loader1/native15/Gate4/verifier5 tests passed, retaining two original
diagnostic ignores. Final native image then passed16 tests, including the genuine
old-state continuation for both Token programs and wrong-genesis-PDA atomic refusal.
No production program, IDL, verifier, reward or claim-security source changed.

Old ba87/68f8 Gate-era accounts were created by actual old handlers with an external
synthetic mint signer, preserved byte-for-byte across local program-cache replacement,
and completed the full original proof/admission/collection/duplicate/rent lifecycle.
Pre-Gate a134 account layouts and upgrade procedures are not covered. Durable Kit
checkpoint/recovery was not replayed. No account migration or relabelling occurred.

Both new program ELFs passed the actual upgradeable-loader policy check in an owned
SVM with a preloaded buffer; explicit future v3-only policy refuses. No public upload,
RPC, external system, real wallet/keys/funds, or deployment occurred. Fixtures use only
synthetic ephemeral test signatures and lamports.

Standard objcopy derives Mine372936B/Gate62120B from exact sealed raw compiler output.
The focused creation control measured834B packets,19779/22233CU for Classic/Extensions;
these costs vary with PDA derivation. The supplied-context software predicate still
requires89 verification advances/64 primality witnesses and measured85666313 verifyCU.
All-stage native rows and rent/balance assertions are retained separately; these are
not95/104-tx live timing or scheduler-throughput qualification.10s/14s stays UNQUALIFIED.

Original harness127 and test-only moved-value compilation101 are retained. No
substantial production failure was observed. Independent affected Source/Data reviews
remain required; author-owned green tests do not self-clear P3 or full native/shared/
public acceptance, and the original external worker/window refusal remains held.
