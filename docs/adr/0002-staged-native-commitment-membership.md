---
status: accepted
date: 2026-10-17
---
# Preserve full-depth native commitment membership with staged transport

Native mining must retain the ordered 0–24-sibling membership domain of
[token-and-mining sections3.5–3.6](../specs/prrp/token-and-mining.md). An actual
signed candidate consisting of paid admission plus all24siblings measured1,403B
(829B data), above the1,232B legacy/v0 transaction limit. That baseline is a serialization
measurement, not a generated/accepted program ABI. The current finite Kit client uses v0; this is a legacy-compatible transport choice, not a universal Solana size limit. [Official Solana documentation](https://solana.com/docs/core/transactions/versioned-transactions) describes v1 messages with a4,096B limit; their actual pinned client/runtime/feature support remains a separate qualification. Shortening the path would
change the required domain. Lookup-table assumptions and trusted membership
signatures are not accepted substitutes.

Root accepted this transport design under the explicit native Coremine scope (canonical decision commit `4e776f4`); this is design-only acceptance, with affected Source/DATA qualification still required. Use an additive `NativeRootPath`: canonical Mine-owned staged membership,
bound to actual fully verified native proof/recipient, currency/genesis/Mine,
epoch/transcript, registered root, exact tagged tip/payee, uploader/refund payer,
position, declared full path length and path hash. Ordered writes carry at most8
siblings with an exact expected cursor. Finalization verifies every supplied
sibling, the full immutable path hash and its position-derived root. Admission
then combines this evidence with the unchanged full proof and recipient authority,
sharing the original claim/count registry. It never records the leaf as a direct
commitment. No trusted Boolean or signer replaces a program check.

Actual generated-ABI owned-local transactions measured653B to initialize and up
to765B for an8-sibling write (up to26,051CU). Roots retain full24-level reach.
The accepted native `recordLeaves` limit is16: a complete power-of-two row, with
an actual maximum-sized signed prefix+record packet of1,015B and at most18,778CU
in the initial fixture. This is an explicit compiled native limit permitted by
section3.5, not a claim that17leaves cannot serialize. Larger aggregations remain
representable by `recordRoot`; raising the published-list limit requires new
packet/compute qualification. Published leaves preserve ordering, duplicates and
literal zero padding and emit their complete event on every successful call.

New root/path accounts have separate discriminators/seeds; old layouts and wires
remain exact. A root is digest kind1; direct commitments remain kind0. Same-kind
idempotence preserves digest/refund state. Root/path close returns only immutable
original rent, after the proof window. Late recreation cannot reopen recording,
work, admission or duplicate claims. Permissionless uploads cannot grant tip
consent: self/real Ed25519 and genuine PDA handoff remain independently required.

Alternatives are rejected: reducing depth loses required miners; implying root
membership by creating direct records breaks kind separation; offchain approval
weakens verification. Staging adds transactions, state rent and finalized recovery
dependencies. Existing live10s/14s windows remain unqualified.

First local controls establish the missing-handler RED, ordered published and
24-depth full-proof claims under both Token programs, key/real Ed25519/genuine
PDA authority and conserved collection. Remaining affected negative/regression
controls and independent Source/DATA reviews are still required at this proposal
commit. This design acceptance is not full native/shared/public qualification or
permission to resume held external/continuous/live/RPC/window activities.
