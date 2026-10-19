# Focused EVM compile failure and test-only correction

Tested `96a59fed85340ce09039c77dbd6121b68d2b71ac`; exact command in `focused.sh`.
Pinned Forge1.8.3/cae51ad and solc0.8.30/73712a01, unchanged Cancun/optimizer200/
noIR settings, fixtures/dependencies and all tracked Source hashes are retained.
Canonical heavy0 command returned exit1 in0.343s. Solidity errors1080/9574 at
PrrpMineModexpScratch.t.sol:88 say ternary `hex"02"` resolved to string memory,
incompatible with the bytes-memory other branch. No test, precompile operation,
proof, gas comparison or native journey ran; this establishes no production
helper failure or saving. Source stayed fixed throughout the command.

Minimal correction `a6a6f1adcdf7c5cf1bae3e257d8843492f6516d5` replaces the ternary
with assignment into a declared `bytes memory` variable. Same exponents,
operands and assertions; production helper unchanged. Test SHA256
`9ec52348f059145cb59c70a8c41e75a552c1f688e9c9893b2aa092d4247cefe9`.
Corrected compilation/runtime is UNRUN, awaiting original affected reviews and
Root scheduling. No automatic retry. Phase charged1.343/300s including1s
conservative metadata allowance;298.657s remains, not an unrelated allocation.

Next dependency is that correction's original Standards/funds review, then an
eligible corrected focused compile/test. Only after focused behavior can pass
should existing full proof/64-round/adversarial/consent/collection/many-item/
composite and PRRP/Copper native comparisons proceed. These are not replaced by
the helper oracle. Retained old receipts are partial and generated artifacts stale.

Exact existing demo omission: `coremine/local_demo.py:61` discards the receipt
returned by `scripts/perp_miner_local_chain.py:200–202` `LocalChain.advance`.
Minimal later capture change is to append those returned receipts, with cycle/
epoch context, to the existing output beside deployment/commit/proof/collect.
The existing `LocalChain.transaction` reader can provide exact calldata for each
recorded receipt; no new cost framework is needed. Keep deployment/runtime size,
failure/restart and shared setup attribution separate. That preparation is
deferred for the PRRP repair queue; no demo source was edited or run here.

Original failures, all specific provider/native/live/public holds and full
native/shared-supply criteria remain unchanged. Root alone owns remotes.
