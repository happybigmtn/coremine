# Opt-in direct cleanup: verified local fee reduction

`NativeClientOptions.cleanupMode = "atomic-direct-v1"` combines the three eligible
post-collection direct zero-tip closures into one transaction. The default remains
`independent`; partial closure and an unsigned simulation refusal use that route.
Signed pending or finalized failed transactions retain the existing journal rules.
Each bundled closure keeps its own immediately adjacent epoch check and original
refund recipient. Mining work, verification, rewards and supply rules are unchanged.

Both original independent Source reviews, the one-line test-fixture correction
reviews, and final DATA reviews clear the bounded result at tested source
`d6482af6cf33fbc2d39e2ed741f76c93864fbcfc`, evidence seal
`9585d5aac5235f39ccdfb3076f05bfc214fc8f4c`. The source proposal document records
the earlier unrun phase; [the terminal outcome](outcome.md) supersedes that runtime
status. Strict TypeScript checking and four owned-local SVM cases pass. The earlier
four failed cases and their partial costs remain under `original192/`.

For both Classic and Token Extensions, a completed atomic fixture uses102 successful
sends and510,000 fee lamports, versus104/520,000 for independent fallback, including
the same three setup sends. Cleanup fees fall from15,000 to5,000 lamports, with the
same15,199,360 rent refund. The atomic packet is531 bytes and consumes19,691 CU.
Recovery after a committed response is lost, SIGKILL/restart, fallback after unsigned
refusal, partial cleanup restart, final supply/counters and closure checks pass.
Four wrong-refund probes genuinely refuse and roll back in bank clones; their20,000
fee lamports are separate from successful-bank costs.

This is measured local successful-claim cost. Live fees/inclusion, full operational
epoch costs, persistent byte and separately logged signature counts remain unmeasured.
Current fallback cleanup28,222 CU includes a different warp/epoch seed-fix opportunity;
it does not support an unqualified whole-CU saving against historical20,291 CU.
Peak refundable capital is unchanged. Atomicity does not implement general independent
batch-item failure isolation. Paid/root/PDA cleanup, shared supply, live14-second
qualification, full native/public deployment and PRRP pin adoption remain open.

[Manifest](manifest.json), [resource accounting](resources.json), and the two original
[Standards](reviews/standards/final-data-review.md) and
[funds/crypto](reviews/spec/final-data-review.md) receipts retain exact limits.
No real keys, funds, external RPC, public operation or original provider hold is
released by this private publication. Root is the sole remote writer.
