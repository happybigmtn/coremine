# Bounded offline compilation result

Gate and Mine SBPF-v2 library compilation, actual Anchor2.0.0-rc.2 IDL generation
and strict TypeScript compilation passed. Successful stages total98.908s within
the600s bound. No Rust source corrections were needed. Actual generated v2 creation
interfaces make mint writable/non-signer; Gate records its deterministic seeds.
Mine IDL outside creation is structurally identical to the old generated IDL.

Raw linked ELFs are Gate77,928B and Mine413,128B; hashes and ELF headers are retained.
They were not stripped, admitted by a loader, executed or deployed. Generation used
only Anchor's filtered host metadata harness. Revised Rust integration tests and
SBF test fixtures were not run/built as runtime gates.

Prior busy admission and missing time/npm command preconditions remain retained.
Only harness timing/PATH changed; the TypeScript-only tail was resumed rather than
repeating successful builds. All compiler warnings are retained.

Independent source/data reviews, real PDA initialization with both Token programs,
legacy fixed-address/checkpoint compatibility and runtime safeguards remain open.
Compilation does not close STD-NATIVE-GATE-001 or authorize refused worker/window
execution. No wallet, signing, funds, RPC/network, target execution or deployment.
Full native/shared/public acceptance and provider holds remain unchanged.
