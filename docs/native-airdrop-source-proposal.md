# Native airdrop v3 — design and local validation

## Current bounded status

The original source proposal began at `5dcc806e2ec4f149d0238b71d124dd77ccf1ae7d`.
Actual cached Anchor 2.0.0-rc.2/SBPF-v2 generation and compilation now pass at
`e920424` / evidence `a0c41e2`, with both original affected Source/generation/DATA
axes scoped CLEAR. The [offline compiler packet](../evidence/solana/airdrop-v3-offline-build/outcome.md)
retains initial failures and actual generated interfaces.

Owned-local validation at test Source `1dee114` / evidence `f66ed93` passes loader 1,
airdrop handlers 10, client 4, native Kit 2, lifecycle 17, Gate 4 and verifier 5,
with two original diagnostic ignores and strict TypeScript PASS. Its
[local runtime packet](../evidence/solana/airdrop-v3-local-validation/outcome.md)
records both-token depth-32/PDA/program/System/self/sponsored controls, actual
signed packets/compute/rent and retained missing-Python fixture failures.
At the `f66ed93` runtime seal, independent affected review of that local-runtime
packet had not yet completed. This sentence records that authoring boundary; later
publication requires the original reviewers' actual sealed dispositions.
These local results do not establish live windows, public deployment, shared supply
or full native acceptance. Original external/continuous worker/window refusal and
123/238/SERVER/211 holds remain; Root owns Main and all remotes.

The following design and correction sections retain the original authoring history.
Their source-only/no-execution statements describe those historical phases;
current compilation and runtime status is the bounded result above.

## Required semantics and native representation

The reference is `contracts/perp/src/core/CoreToken.sol::claimAirdrop`, its
`_airdropRootFrom` and `_mineReportsFirstEra`, and specification sections1.4/3.3
in `docs/specs/prrp/token-and-mining.md`.

| Requirement | Proposed source |
| --- | --- |
| Immutable constructor root/reserve | Atomic new-currency `create_currency_v3` creates the existing v2 currency/supply/mint, then a new Gate `NativeAirdropV3` PDA. Root has no setter or close instruction. |
| Opens at earliest start; closes on the first seeded epoch of era2 | The Mine readonly forwarder checks time and `seeded_count <= era_length`; Gate independently checks earliest start. No elapsed-time substitute closes the airdrop. |
| Anyone may relay; pay exactly the listed recipient | Payer signs and pays ATA/receipt rent. The leaf binds recipient; The atomic client transaction creates/checks the recipient ATA first; Gate validates its exact address/owner. Recipient need not sign. |
| One claim per recipient | Permanent Gate receipt PDA binds airdrop and recipient, independent of position. No receipt-close or reset entry exists. |
| Ordered Merkle positions and explicit readable path | Prefix00 leaf, prefix01 parent; each position bit chooses left/right. Maximum32 siblings and no position bits beyond the supplied path. Zero root never bypasses readable-path checks. |
| Zero amount | A valid zero entitlement consumes the recipient's receipt, as the EVM method does; it does not increase minted totals. |
| Independent lifetime mining/airdrop totals, burn cannot reopen | Existing `NativeSupply.mined_total` remains unchanged; new `airdropped_total` increases only in Gate claims and never decreases. Burn/ATA closure leaves receipt/counters intact. |
| Explicit native units | Checked u64 minor units, deployment decimals0..19 and no implicit18→6 conversion. Initialization already bounds mined lifetime plus reserve within u64. |

The leaf is Keccak256 of fixed-width fields:
`00 || "Coremine-Solana-airdrop-v3" || genesis32 || MineProgram32 || GateProgram32
|| currency32 || mint32 || recipient32 || amountBE8 || decimals1`.
The native domain intentionally differs from EVM's20-byte/uint256 leaf. Configured
genesis is immutable deployment identity, not an asserted network observation or
shared global supply. Parent hashes use `01 || left32 || right32`.

## Initialization and compatibility

`create_currency_v2`, `initialize_supply_v2`, existing operational instructions,
`CurrencyParameters`, `NativeCurrency`, `NativeSupply`, existing error numbers,
mining proof/reward logic and checkpoint code are preserved. New Gate errors append
after the existing variants. New accounts have distinct names/discriminators and
versioned PDA seeds. No current account is enlarged or reinterpreted.

`create_currency_v3` composes the actual existing create-v2 handler by fixed typed
self-CPI, then initializes the separate Gate root/configuration by authenticated
currency-PDA CPI. The full transaction must roll back if either stage fails. This
required actual v2 CPI/borrow/depth validation in the original source phase;
the later bounded compiler/handler results are linked above.
The mint still uses the admitted `native-mint-v2` derivation and Token-program owner,
with the original Gate supply PDA as authority.

There is no attach-root method for existing currencies. Every exposed Mine path to
`initialize_airdrop_v3` first initializes a fresh currency through create-v2, which
must refuse an existing currency. Old v2 accounts retain their operations and fixed
mint; unspent v2 reserves are not silently reassigned. Pending v2 wires/checkpoints
are not migrated or relabelled. Pre-Gate a134 layouts and public upgrade authority
remain outside this proposal.

The claim forwarder reads canonical Mine currency state and signs only for its PDA;
Gate independently validates that signer against the existing canonical Gate supply,
Merkle proof, mint/recipient and reserve. It does not use a trusted offchain signer.
Like the EVM Token claim's readonly `currentEra()` query, it does not advance or
mutate Mine epoch state. The original independent Spec source review cleared this token-issuance mapping
without changing epoch progression; staged finalization uses the same readonly
decision. The original affected Source axes subsequently cleared; review of the then-latest
local-runtime results remained a separate requirement at the `f66ed93` seal.

## Conservation and permanent storage

Claim checks `airdrop_after <= reserve`, checked
`mined_total + airdrop_after <= mined_lifetime + reserve`, and exact token supply/
recipient-balance increases after checked mint CPI. Before minting, token supply
must be no greater than lifetime recorded issuance. Existing mined minting still
bounds its independent counter; together the two counters bound total issuance,
including after burns. With the ordered ATA-create/claim transaction bundle, ATA initialization and claim
counter/receipt writes all roll back if proof, limits or Token CPI refuses. A raw
claim requires an already-initialized ATA. Both Token programs use interfaces.

Airdrop has no immutable time expiry before era2 is actually seeded. Receipt rent
therefore remains locked forever to retain duplicate prevention. The configuration
also remains allocated. The source tests burn/close the recipient ATA and attempt
a duplicate claim: ATA recreation cannot erase or reopen the permanent receipt.
No new rent-recovery feature is proposed for these accounts.

## Source tests and client

`native_airdrop.rs` authors real handler-based creation, permissionless both-token
claims, wrong time/root/amount/position/recipient/deployment domains, duplicates,
zero entitlement, oversubscribed reserve after burns, ATA closure, immutable-root
reset refusal, unsupported decimals, combined-ceiling overflow and genuine seeded-
era closure cases. It creates custom state only through instructions; simulated
Clock/SlotHashes are foreign runtime fixtures. No such test has run.

The existing full RSA2048/64-witness mining lifecycle gains an additional v3 setup
case and a subsequent airdrop assertion, retaining the original mining/claim/rent
assertions before claiming. It checks mined4 plus airdrop3 equals supply7 while
keeping the mining counter4. Existing legacy/v2 branches remain in source.

`airdrop-v3.ts` implements exact native leaves, ordered proofs, checked explicit
units/PDA derivation and an actual Anchor builder for the future generated
`claimNativeAirdrop` instruction. The sealed generated type does not yet contain
that method; actual generation is required, not a hand-written generated ABI.
The client test source checks domain separation, ordered-path readability and
representable units. No client code signs, submits or starts a worker in this task.

## Open acceptance and deferred commands

Generated IDL/TypeScript IDL, Cargo.lock and every ELF remain untouched. The Gate
adds an exact dependency on already-used `solana-keccak-hasher3.1.0`; actual lockfile
resolution/generation must precede a future locked build. New account alignment,
generated CPI identifiers/typed handles, self-CPI executable/borrow behavior and
future builder types are uncompiled assumptions. Required independent affected
Standards and funds/Spec reviews remain, followed only when eligible by actual
lock/IDL generation, separate leaf SBF builds, strict all-helper TypeScript checks,
real loader admission and the authored/new plus original lifecycle/recovery suites.

The initial one-shot proposal could not transport the full32 siblings: the original
review calculated1084B of instruction data and at least1313B even with an optimistic
v0 lookup arrangement. The affected source adds staged transport without reducing
depth: begin an immutable proof account, append at most8 ordered siblings per call
with a checked expected offset, then finalize against the same root/recipient/amount.
One-shot small paths remain available. Actual packet and compute/rent measurements
are still unrun; source authorship alone does not close the review finding.

## Affected source correction after independent reviews

Baseline for corrections is `638c5404`. Installed Anchor2.0.0-rc.2's derive marks
`unsafe(dup)` writable and opts only that slot out of its mutable-alias mask. The first
source correction opted wallet slots in consistently and forwarded a matching
mutable handle. The later arbitrary-recipient correction below removes these
recipient slots entirely and restores ordinary payer alias protections. A valid
self-paid claim remains authored for both Token programs. Over-cap tests assert
actual expected `AboveCeiling`6003 so an alias error cannot masquerade as a cap check.
New Gate account declarations move into `state.rs` without changing the names/fields
of either earlier airdrop type. Original v2 account definitions remain intact.

The new `NativeAirdropProofV3` stores authority, airdrop, currency, mint, genesis,
root, recipient, amount, position, depth, transcript, rolling node and processed
cursor. Its PDA includes the fixed Gate, airdrop, authority and full context digest.
The digest includes the full bound leaf, configured root, position and depth.
Begin is idempotent for exactly the same binding and never resets progress. An
append authenticates the buffer authority and context, requires the expected cursor,
and hashes1..8 siblings in order. It cannot skip/replay an offset or exceed depth32.
Changed sibling contents can create only an invalid accumulated root; finalization
must refuse it. There is no trusted signer or accepted offchain verification flag.

Finalization reads the stored claim fields, rechecks current Mine seeded era and
Gate time, completeness, full root, permanent recipient receipt, independent caps
and exact token deltas atomically. It shares the same checked issuance helper as
the one-shot path. Uploading before earliest start or finishing after era2 cannot
bypass final eligibility. Existing mining rewards/proof semantics are untouched.

Only the buffer authority can close its progress account and recover its rent,
including while partial or after invalid input. Recreating the buffer creates no
claim eligibility: the separate permanent receipt survives every allowed buffer/
ATA closure. A successful claimant can rebuild the full proof but cannot mint again.
Receipts/configuration retain their permanent-rent limitation; no new close/reset
path is added for them.

The client authors finite begin/append/finalize/close builders and validates an
observed cursor against the immutable plan and ordered-prefix hash before selecting
the next chunk. It does not run a worker or weaken finalized journaling/read fences.
New source tests exercise both-token depth32 completion with packet assertions,
interrupted/idempotent resume, missing/reordered/altered chunks, bad bindings,
current time/era, checked overflow/caps, authority refusal, buffer close/recreation
and duplicate receipts. These were UNRUN source in that authoring phase. The original source reports/failures
remain retained; required same-role affected reviews and actual future generation,
compilation and handler execution still determine acceptance.

No command is executed here. Future validation includes the genuine
`cargo test -p solana --test native_airdrop --test native_lifecycle --test native_client`
and the original loader/verifier tests, with canonical slots and retained failures;
these commands are deferred rather than newly authorized by this document.
Full native/airdrop/live-window/shared-supply/public acceptance remains open.

## Arbitrary native recipient correction (historical source-only phase)

Original affected Spec review `SPEC-NATIVE-AIRDROP-002` identified that a writable
beneficiary alias conflicts with typed mutable state and executable write demotion.
The fresh continuation from `ae5fb0b` removes the beneficiary account role from both
Mine and Gate claim contexts. The full32-byte recipient remains the exact leaf,
proof, receipt and Token-account-owner identity. Gate validates the destination's
canonical ATA address under the chosen Token program plus its actual token owner.
All ordinary typed mutable-account protections remain; no broad unsafe duplicate
exception is used. The payer returns to an ordinary mutable signer slot.

The client now offers finite atomic instruction bundles:
`buildNativeAirdropClaimInstructionsV3` and
`buildFinalizeAirdropProofInstructionsV3`. Each prepends the actual cached standard
`getCreateAssociatedTokenIdempotentInstruction`, then the claim/finalization. The
ATA owner is readonly and never signs. A recipient equal to the Mine executable
therefore stays readonly; a recipient equal to the mutable airdrop PDA appears only
in its existing typed claim slot, not a second beneficiary slot. Its account data
is not borrowed by the ATA program while the later claim handler is executing.
The standard ATA instruction uses the beneficiary public key, without an on-curve
wallet restriction. The finite raw claim builders remain available for existing
ATAs; they no longer initialize an ATA within the Gate CPI. Callers must keep the
ordered bundle in one transaction using their actual finalized journal/fences.
Splitting it would change the all-or-nothing ATA-rent behavior and is not the
proposed claim API. No transaction is signed, submitted or executed in this task.

No new initialization version is needed: existing currency/supply/airdrop/proof/
receipt layouts, all immutable identities, Merkle labels, root/counters, era rules,
proof depth and authority/closure rules are unchanged. This is an account-schema
correction to the unpublished v3 claim source, requiring actual future generated
IDL. Previous unpublished v3 wires are not migrated/relabelled. Published v2 state
and entrypoints remain untouched.

Native addresses are full32-byte program/account identities, including the valid
System program identity whose bytes are zero. The airdrop no longer applies an
EVM-style null-address exclusion to that real native program. Membership still
requires the same exact immutable leaf/root and all caps; it does not grant an
unlisted address anything. Mining proof/client recipient policy is not changed.
This explicit native adaptation is part of the required arbitrary-recipient
review, not a claim that EVM zero-address semantics are identical.

Distinguishing handler test SOURCE covers both Token programs and both one-shot/
staged paths for the airdrop PDA, currency/supply/mint PDAs, invoked Mine, Gate,
Token/AssociatedToken/System programs, self-paid and sponsored wallets. It asserts
exact token owner/mint/balance and receipt identity, program readonly status,
permanent duplicate refusal, and wrong-destination atomic rollback. Existing cap,
overflow, era, depth32, close/recreate and mining/airdrop assertions remain. The
client source inspects the actual standard ATA builder's readonly-owner metadata.
Rust fixtures build the same public ATA CreateIdempotent layout from the pinned
interface source, then send the atomic pair in the owned test bank. At that authoring boundary, no new test or prior v3 test had run. Subsequent
v3 results are linked in Current bounded status; original v2 evidence alone does
not validate v3.

Pinned local sources inspected: Anchor2rc2 derive/readonly handle rules,
anchor-spl2rc2 TokenAccount owner accessor and ATA CPI helper, the cached Kit Token
ATA generator, the actual ATA program's create processor, and lock-selected
solana-message program writable demotion. Actual generation/compilation, handler
execution, packet/compute/rent measurements and original affected source reviews
remain required; the author supplies no independent source or executable clearance.
