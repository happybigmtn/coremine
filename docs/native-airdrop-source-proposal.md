# Native airdrop v3 — source-only proposal

Baseline: `5dcc806e2ec4f149d0238b71d124dd77ccf1ae7d`. This isolated branch
contains local source authorship only. No formatter, compiler, IDL generator,
tests, program/SVM execution, signing, network/RPC, real keys/funds or deployment
has run for this proposal. Prior owned-local v2 results do not validate it.
Original external/continuous worker/window refusal and held123/238/SERVER/211
remain in force. Root owns Main and all remotes.

## Required semantics and native representation

The reference is `contracts/perp/src/core/CoreToken.sol::claimAirdrop`, its
`_airdropRootFrom` and `_mineReportsFirstEra`, and specification sections1.4/3.3
in `docs/specs/prrp/token-and-mining.md`.

| Requirement | Proposed source |
| --- | --- |
| Immutable constructor root/reserve | Atomic new-currency `create_currency_v3` creates the existing v2 currency/supply/mint, then a new Gate `NativeAirdropV3` PDA. Root has no setter or close instruction. |
| Opens at earliest start; closes on the first seeded epoch of era2 | The Mine readonly forwarder checks time and `seeded_count <= era_length`; Gate independently checks earliest start. No elapsed-time substitute closes the airdrop. |
| Anyone may relay; pay exactly the listed recipient | Payer signs and pays ATA/receipt rent. The leaf binds recipient; Gate creates/checks that recipient's selected-token-program ATA. Recipient need not sign. |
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
requires actual v2 CPI/borrow/depth validation; no compile success is claimed.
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
mutate Mine epoch state. This new entry must be mapped explicitly in the required
Spec review; this authorship is not a waiver of the original advancement criterion.

## Conservation and permanent storage

Claim checks `airdrop_after <= reserve`, checked
`mined_total + airdrop_after <= mined_lifetime + reserve`, and exact token supply/
recipient-balance increases after checked mint CPI. Before minting, token supply
must be no greater than lifetime recorded issuance. Existing mined minting still
bounds its independent counter; together the two counters bound total issuance,
including after burns. Claim counter/receipt writes and ATA initialization roll
back if proof, limits or Token CPI refuses. Both Token programs use interfaces.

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

The logical32-sibling proof maximum matches EVM, but a single native transaction
with a long path and all claim accounts can exceed1232 bytes. This source proposal
does not claim full-depth transport feasibility. Exact packet/account/CU measurement
and, if required, a bounded staged-proof design preserving the same immutable leaf,
ordered path and one-claim registry are an explicit remaining native acceptance
item; no smaller proof policy or fake completion is substituted.

No command is executed here. Future validation includes the genuine
`cargo test -p solana --test native_airdrop --test native_lifecycle --test native_client`
and the original loader/verifier tests, with canonical slots and retained failures;
these commands are deferred rather than newly authorized by this document.
Full native/airdrop/live-window/shared-supply/public acceptance remains open.
