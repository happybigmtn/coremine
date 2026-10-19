# EVM modexp focused validation: partial PASS, required affected gate FAIL

Baseline5faedae; testedSourcea6a6f1a, production96a59fe unchanged after itsSource
review. Original96 failed compilation (ternary test typing),0.343s/exit1. The
reviewed test-only correction preserves that failure and all operands/assertions.

Corrective01 runs actual pinnedForge1.8.3/cae51ad and solc0.8.30/73712a01 offline,
Cancun/optimizer200/noIR. Five focused tests PASS/0FAIL/0SKIP,8.998s wrapper.
They exercise realprecompile copy equivalence, independent outputs,288-byte
retained allocation and zero-slot/input integrity, plus successful empty/short/
long mocked returns refusing. This establishes scoped helper behavior only.

The exact existing affected selector runs20 suites:126PASS/1FAIL/0SKIP,5.22s
tests/24.187s wrapper. Full64-round published-proof/primality/adversarial/consent,
collection/conservation and many/composed-entry controls are present; short-work
composition fixtures retain their original parameters. The gate is FAILED.

Failure is the existing too-little-item-gas sweep. Rawtrace shows its third
proveItem emitClaimVerified and thenOutOfGas; the outer entry emitsProofSkipped
for that recipient and returnsStop. VM.getRecordedLogs returns BOTH the reverted
inner log and outer log. ManyItems.sol235 rejects found!=1 before later final
claim/count assertions. This identifies a concrete debug-log observation seam,
not evidence that both logs persist in a transactionreceipt. The unreached final
state checks and independent-item criterion are not self-cleared. No assertion,
searchbound, gasconstant or production code was changed to manufacture a PASS.
Originalaffected review must determine the minimal honest fixture control,
including what persistent receipt/state evidence is still needed.

All tracked Source maps before/after each command match. Exact scripts/tool/
settings/fixture hashes and original failed output are retained in manifest.json.
No new replay/probe followed this failure. Metadata charges35.528/300seconds:
33.528actual stages plus2conservative metadata seconds;264.472remains unused.

No lifecyclegas saving is claimed. Required PRRP/Copper native comparisons,
matched fullproof/composed lifecycle costs, deployment/init/runtime/calldata
changes and break-even remainunrun. The originaldemo omitsadvance receipts:
local_demo.py61 discards LocalChain.advance's returnedreceipt (localchain.py
200-202). Minimal laterSource capture is to append thoseexisting receipts with
cycle/epoch context; existingtransaction reader suppliescalldata. No new cost
framework or nativeexecution isneeded for that Source preparation, which was
deferred while this gate remainsfailed.

Frozen cleanup958/private5fa and all originalusage/cyber/provider/native/live/
public holds remain intact. RealAnchor-v2/nativeEVM/sharedsupply scope isnot
reduced. Root owns Main/remotes. No public/RPC/signing/funds/nativeC/SBF/fullPython
or exhausted PRRP experiment ran. Original affected Source+DATA reviews remain
mandatory before integration/publication; the current result is not eligible.
