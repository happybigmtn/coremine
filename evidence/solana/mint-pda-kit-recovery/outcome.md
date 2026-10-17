# Finite owned-local Kit recovery

Both unchanged tests passed: Classic Token and Token Extensions, seven phases each
(setup/commit, upload, uncertain committed response, verification resume, collection,
closed restart, expired new worker). Actual terminal2PASS/7.10s; offline compile+
execution10.010s within600s.208 emitted transaction rows group into exactly104 per
synthetic payer, each index1..104 once. No source/IDL/fixture correction was needed.

The existing IPC adapter transfers Kit wire payloads over stdin/stdout to the owned
SVM; no network server/listener is created. Each bank loses one response after real
SVM commitment and kills the child; restart finishes without duplicate effect.
Expired-new-worker leaves supply5, epoch count/collectedCount1 and the recipient's
balance5. Each original101-action checkpoint contains commit/begin/admit/collect/
closures once and89 advances. The stale-read fence refuses another signed upload.

Actual generated v2 creation uses deterministic mint derivation. Stored Gate/currency/
mint and recipient/epoch bindings, exact-wire journal and finalized fences remain
unchanged. These tests cover the finite v2 journey; they do not migrate old creation
wires or qualify pre-Gate a134 accounts/public upgrades. Simulated finality, warped
Clock and local elapsed time do not establish live10s/14s windows or network latency.

Only disposable synthetic fixture keys/signatures and SVM lamports are used. The
unchanged C miner is built as a finite fixture; no continuous/external worker runs.
No outside systems/RPC/listener, real credentials/wallets/keys/funds, network or
public deployment. Independent affected Source/Data reviews and full native/shared/
public acceptance remain open. Original refusal and provider holds remain unchanged.
