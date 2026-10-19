# Finite direct cleanup validation

Tested Source `d6482af6cf33fbc2d39e2ed741f76c93864fbcfc` follows the original
Source-only candidate `192eef7`; its sole correction restores the canonical
Instructions sysvar literal in the rollback test. Production remains the exact
independently inspected client candidate. No program, IDL, lock, C or journal
implementation changed. Both original Source/correction votes are retained;
the final affected DATA votes remain required before publication.

The original TypeScript gate passed, followed by a real0PASS/4FAIL runtime result
because the fixture's shortened address decoded to27 rather than32 bytes.
It failed before rollback or cleanup. Those four incomplete101-send banks and
their2,020,000 fees, checkpoints and preimages remain separately retained.

The separately scheduled corrective invocation passed strict TypeScript and all
four selected actual owned-SVM cases:4PASS/0FAIL/0ignored,8.42s tests/8.852s wrapper.
Both Token programs retain full RSA2048/64 primality rounds, the same1,000
squarings/public test modulus, real admission/collection and final token supply5,
count1 and collectedCount1. The atomic and fallback cases pass actual lost
committed-response/SIGKILL recovery, finalized journal reconciliation and closed
restart. Existing signatures, proof withholding and read fences are unchanged.

| Local completed fixture | Successful sends | Fees, lamports | Cleanup sends | Cleanup fees | Cleanup refund |
| --- | ---: | ---: | ---: | ---: | ---: |
| Classic atomic |102|510,000|1|5,000|15,199,360|
| Extensions atomic |102|510,000|1|5,000|15,199,360|
| Classic independent fallback |104|520,000|3|15,000|15,199,360|
| Extensions independent fallback |104|520,000|3|15,000|15,199,360|

All figures include the same three shared setup sends/15,000 setup fees and their
8,178,800-lamport allocation. Four completed banks contain412 successful sends,
2,060,000 fees and412 passing payer/rent equations. The atomic transaction is531
signed bytes/19,691CU/eight instructions, including compute controls and three
adjacent epoch checks. Its fixed refund recipients recover the same three
accounts'12,232,640 +1,503,680 +1,463,040 lamports. This is a measured10,000
local-base-fee reduction for the successful opt-in fixture, pending independent
DATA acceptance, not a live quote or guaranteed saving after arbitrary failures.

Four actual wrong-refund transactions executed in genuine forks of the collected
banks. Each refused at instruction5/Custom2012, consumed10,687CU with a563-byte
packet and5,000 fee lamports. Every nonpayer account's data/owner/rent was restored;
the payer debit was fee-only. Those20,000 fork-control fees are distinct from
successful-bank fees. The fallback tests reuse that real refusal at the client
simulation seam, then recover through the original independently journaled
closures, including a crash after their first committed closure. They do not
claim that the correct program bundle is intrinsically invalid.

The current fallback's cleanup sum is **28,222CU**. An initial parent message
incorrectly said29,222; the message remains historical and this corrects it.
The fallback includes an additional epoch seed-fix opportunity after a later
fixture warp. Retained prechange direct Classic cleanup totals20,291CU. These
timing/state differences prevent an unqualified complete-CU improvement claim;
the fee/refund/send measurements above remain exact. Complete fixture compute
is85,952,464–86,718,239CU; recipient/domain/prime hints vary across banks, while
the required work and verifier rules stay fixed.

Peak net allocation at successful-send boundaries is unchanged:28,930,600
lamports Classic and28,956,000 Extensions. Remaining currency/epoch/token-account
allocation is13,731,240 and13,756,640 respectively. These are rent deposits,
not consumed fees or peak-capital savings. Transient within-transaction peaks
and persistent allocated byte counts are not separately measured. Exact
transaction signature counts are not separately logged; source-bound one-payer
signing and the local5,000 fee schedule support the direct-wire interpretation.

This is a complete one-claim **local fixture**, not a complete deployed epoch or
operational lifetime cost: epoch-account cleanup/ongoing shared setup, live
priority/RPC prices and live inclusion remain unmeasured. Synthetic immediate
finality and the10/14-second fixture do not qualify live deadlines. Atomic cleanup
does not satisfy section3.8 independent batch-item failure isolation. Default
independent cleanup remains unchanged; paid/root/PDA cleanup is outside this
opt-in scope. Native/shared-supply/public acceptance remains open.

All tracked inputs match before/after both runs; seven admitted ELF/IDL/lock
records match, and72 C/Python/build inputs retain the prior493-method identity
(491PASS/two explicit skips). No new C suite, SBF build, syscall probe, broader
suite, outside network/RPC, live worker/window, real keys/funds or remote action
ran. Original usage/cyber failures and specific123/238/SERVER/211 holds remain.
Exact commands, versions, raw outputs, hashes and original failed checkpoints
are indexed by `manifest.json` and `resources.json`.

Actual compiler/runtime stages consumed18.327s. Two conservative1s metadata
allowances charge20.327 of this phase's600 active seconds. The remaining579.673
seconds are not a new task allocation; no further invocation is planned.
