# Native root and published-leaf commitments

Native root records use a distinct `NativeRoot` account and digest kind1. Direct
records retain their existing account namespace and kind0. Root recording is
permissionless only in a seeded epoch's work window; same-kind duplicates retain
the digest and original refund payer. `record_native_leaves` computes the ordered
zero-padded root of1–16commitments, verifies its supplied PDA root, and emits
`NativeLeavesRecorded` on every successful call, including repeated lists or a
previously bare-recorded root. Duplicates in the list are preserved.

The ordered membership domain remains0–24siblings with position below2^depth.
Actual fully verified work initializes immutable `NativeRootPath` state, then
exact-cursor writes carry up to8siblings each. The complete path hash and computed
root must agree before ready state. The buffer binds the actual proof transcript,
full native domain, root, recipient, tip/tagged route, position and refund payer.
A failed chunk cannot mark a path ready. Root/path cleanup occurs only once the
proof window is over, refunds its original payer and cannot reopen eligibility.

`admit_native_root_proof`, `admit_native_root_tip` and the genuine PDA root
handoff use the existing full proof predicate and shared recipient claim/count.
Paid key/Ed25519 consent and PDA logical routing remain mandatory. Root membership
does not create a direct commitment or a second claim. Existing collection and
supply-gate checks remain the authority for actual reward conservation.

See [the accepted transport design](adr/0002-staged-native-commitment-membership.md)
for measured packet/cost rationale. Initial local both-token tests complete eight
full proofs (zero gift, key self, actual detached Ed25519 and actual controller PDA),
including depth24, padded published leaves, duplicate events and real collection.
The helpers in `solana/client/root-v1.ts` expose tree, PDA/binding and ordered-write
builders. The program slice's final bounded Source/DATA reviews are recorded in
its evidence packet. The additive [finite aggregate worker](native-aggregate-client.md)
now composes these handlers, with its own affected review required. No full native, shared-supply, live-window
or public acceptance follows from these bounded local controls.
