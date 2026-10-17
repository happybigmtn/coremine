# Finite aggregate client corrected local gate

Source f8a460782b97981b6e6edf4769918e27e987a1f6, production/runtime
d132bdb, baseline PRIVATE4d1afb9. New Source/DATA acceptance is pending both
original independent reviewers. No publication or full-native acceptance is
asserted here.

The original owner draft was preserved at d5ac83a after its terminal usage-limit
response; no original owner retry, alternate model/provider or substitute was
launched. Root made ordinary candidate integration corrections off Main. All
program sources, IDLs, toolchain/locks, six physical program binaries and72 C/
Python source inputs match their retained reviewed identities. The full493-method
Python suite is reused by those exact72 inputs, not rerun or claimed anew.

## Actual failures and corrections

- Missing aggregate option RED: original genuine client journey failed; preserved
  in missing-aggregate-red logs. Original first strict failure is also retained.
- Original eight aggregate cases:6PASS/2FAIL,12.224s,exit101. Both failed paid-PDA
  leaves cases actually sent110 transactions and journaled106 actions. Their
  original snapshots contain exactly one close-prework. Receipt creation at tx4
  and2032000-lamport refund at tx110 match real sends. The test expected105 actions
  because it omitted worker cleanup; direct-PDA fixtures perform that closure
  externally. Commit a376bdf counts and separately asserts exactly that action;
  Rust's existing110-send expectation remains unchanged.
- Both original reviews found public mutable aggregate bytes could alter the root
  under a fixed checkpoint binding. At ef47343 a public-option mutation in actual
  local IPC setup committed a different root; fetching the independent expected
  root failed (1.549s,exit101). Commit d132bdb uses an independently copied private
  plan for the journal binding and every root/path operation. The original
  mutation control remains active for both root and leaves journeys.

## Corrected terminal outcome

- Strict TypeScript check:exit0,0.387s.
- All TypeScript tests:29PASS,exit0 (see original meta for wrapper time).
- Composed actual SVM native client gate:16PASS/0FAIL/0ignored,exit0,23.386s.
  Eight existing direct journeys plus eight aggregate journeys pass across both
  token programs. Actual lost replies/SIGKILL and recovery phases remain enabled.
  The paid-PDA leaves cases now reach closed-restart and expired-new-worker.
- The16 journeys contain1716 actual successful sends:874 aggregate and842 direct.
  All1716 payer and writable-account rent equations reconcile, total8620000
  lamports in fees. Exact per-journey CU/packet/account measurements and raw
  receipts are in resources.json and compressed original stdout. Largest signed
  packet in this composed fixture is836 bytes; maximum observed transaction
  compute is1242774 CU. These include setup/closures and are not throughput rates.
- Token supply, mined/gate counters, recipient/payee balances and single completed
  actions remain asserted in the actual client/program path. No assertion was
  weakened to bypass a duplicate mint, refund or submission.

The existing finite aggregate phase charged57.835 active stage seconds of900;
all retained terminal stages, including failures, are in stages.json. Prior
root/leaf377.931-charge phase remains separate/frozen. Programs and C were not
rebuilt. This gate uses actual pinned Anchor-v2 generated instructions and local
SVM execution, not external RPC, public signing or deployment.

This worker self-publishes one local work item with supplied other hashes/path.
External aggregator delivery/fallback, isolated batch success/failure, v1 execution,
automatic multi-epoch work, live14-second windows, public deployment, conserved
shared supply and PRRP pin/removal remain unfinished requirements. Local immediate
finalization is not live timing evidence. Specific provider holds and original
Core continuous/externalRPC/live-window refusal remain intact.
