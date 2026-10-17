# PDA authorization before native work

The accepted [design](adr/0001-native-pda-prework-authorization.md) adapts the
reference miner's section4 Keys rule for actual program-controlled recipients.
Key recipients still supply a locally verified exact-terms message signature.

`authorize_native_pda_work` accepts a genuine off-curve recipient Signer through
its controller's runtime `invoke_signed`, following canonical same-currency
advancement. A seeded epoch, `Clock < commitDeadline`, and `0 < tip <= epochBudget`
are mandatory. The canonical immutable `NativePdaWorkConsent` binds currency,
epoch address/number/seed, recipient, complete authorization digest (genesis,
Mine, deployment, epoch, positive tip and tagged optional payee), controller,
proof deadline and original refund payer. It grants no proof/admission/mint/count
permission. The existing exact post-proof handoff and complete verifier remain.

A finite client selects `paidTip.pdaAuthorization` with the actual controller and
its admission adapter. It uses `pda-paid-tip-v1.json`, kind
`native-pda-paid-tip-v1`, binding canonical receipt identity and all journey terms.
Before computation or proof preparation it rereads receipt/epoch/configuration
finalized, checks all immutable bindings, and persists their monotonic context
fence. Missing/provisional/wrong terms refuse before computation, transaction
signing or broadcast. Legacy/direct/key checkpoints retain their own formats.

Open routing resolves to the recipient PDA; fees/rent are sponsored separately.
When admission requires automatic advancement, the client may finalize an
independently valid standalone Advance before rebuilding the exact handoff.
Finalized journaling, uncertain-submit recovery and fenced reads remain required.
Actual ATA creation and paid collection use the existing atomic bundle.

The receipt cannot be changed or closed through its proof deadline. After strict
expiry, permissionless `close_native_pda_work` refunds only its fixed payer; its
original initialization window is already closed, preventing recreation.
Finalized admitted/collected claims resume without fresh work authorization.
A journal with its own proof transcript can recover rent; a fresh observation
without that transcript can collect with `recoverRent: false`.

Owned-local tests retain the original old-hook missing-proof RED. Receipt and
finite both-token client controls exercise real handlers, full proof/restart,
uncertain submission, expiry/refund, actual balances and packets. A 272-byte
receipt costs 2,032,000 lamports of rent in the pinned bank; its measured synthetic
initialization is distinct from zero-send invalid preflight controls. These local
measurements establish no live throughput/window feasibility. Independent
affected Source/DATA reviews remain pending at this authoring phase.

Full native batches/combined families, shared supply, public deployment and
original external/continuous/live/RPC/window/provider holds remain open.
