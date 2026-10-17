# Native mint initialization v2 — unvalidated source proposal

This proposal addresses STD-NATIVE-GATE-001 from sealed source
`ba87dc0a7a941d4aad0fe440489c2e64e4a8af38`, using evidence descendant
`68f8a21344f8cdd3b9743ff6c5edb8e87bb8cfc4` as its branch baseline.
It is local text/source authorship only. No formatter, generator, compiler, tests,
target invocation, network, credentials, signing or deployment was run. Existing
provider refusals and held123/238/SERVER/211 remain unchanged. This proposal does
not resume continuous miner/client/window implementation or execution.

## Proposed initialization contract

- New creation ABI: Mine `create_currency_v2` calls Gate `initialize_supply_v2`.
  The old creation entry points are not offered by this proposed source version.
  Versioning is explicit in instruction names and the mint seed prefix; no flag
  silently permits arbitrary caller-chosen mint addresses.
- The Gate derives the mint PDA from `native-mint-v2`, canonical currency address
  and the complete immutable 32-byte genesis identity, under its fixed program ID.
  The Mine supplies `parameters.genesis`, which it stores in the same currency.
  This binds the configured deployment domain; it does not assert that creation
  consults an actual chain-genesis sysvar or qualifies that configured identity.
- The mint account is owned by the selected Token program. Its mint authority is
  the existing Gate supply PDA. Gate derivation does not change the actual Token
  program owner or make the Mine the mint authority.
- Mine passes a writable unchecked mint account; the fixed typed Gate CPI applies
  the complete PDA and mint initialization constraints. The Mine then performs
  its existing typed post-CPI validation. Creation callers derive the address;
  they supply no mint keypair/signature.
- Supply state already stores the fixed mint address and its own authority bump.
  The Token program's Mint layout and both custom account layouts are unchanged.
  The new mint's initialization bump is handled by the proposed Anchor `init`
  constraint; no custom field is inserted into the Token program's Mint layout.
  This detail remains subject to actual code-generation and Standards review.

All verifier, reward division/dust, emission bounds, claim authority and operational
mint/collection constraints remain outside this change. No trusted signer replaces
proof verification. The retained Gate caller binding to the canonical Mine currency
PDA remains required.

## Concrete legacy policy

This is a proposed breaking **creation** ABI, not a migration. Old creation callers
and old generated IDL cannot create through v2. The earlier sealed source and
retained failures remain available by commit; no exception to the PDA rule is
claimed on the basis of the earlier constructor convention.

For existing Gate-era accounts from `ba87dc0`, the proposal leaves NativeCurrency,
NativeSupply, `mint_mined`, collection and checkpoint sources unchanged. Operations
still check the mint address stored in those records; they do not demand that a
previously recorded mint retroactively become the new PDA. This is a static
compatibility intent, not validated upgrade compatibility. No account or pending
wire is rewritten. New currencies obtain their own immutable mint address and
their own normal checkpoint binding. The pre-Gate `a134f499` account layout is not
silently upgraded to Gate-era state by this proposal.
Pending v1 creation wires are not converted into v2 wires; the incompatible
creation ABI must be handled as an explicit release/version decision before use.

The operational Kit client and exact-wire/finality/read-fence recovery code are
untouched. Only the creation phase in its existing SVM test source calls the new
creation API, derives the PDA, and stops supplying an extra mint signer. Existing
Rust creation fixture source does the same. Existing test-only alternate-program
call sites receive mechanical initialization ABI changes; no new attack/control
case or alternative proof path is added. The pre-existing reset assertion checks
that its deterministic mint bytes remain unchanged rather than looking for an
unrelated fresh mint keypair address. None of these revised tests was executed.

## Required generated changes and untested assumptions

Generated JSON/TypeScript IDL and every ELF are deliberately untouched. Their
current creation entry/signature metadata describes the baseline, not v2. The
creation test's new typed builder cannot be validated against that stale IDL.
Actual generation must produce the new instruction discriminators and a writable
non-signer mint account, while preserving existing account layouts, operational
instruction schemas and error codes. Do not patch generated files to simulate it.

Compilation is untested, including the pinned Anchor `2.0.0-rc.2` combination of
`init`, mint/token-interface constraints and PDA seeds; generated CPI module names;
and typed handle forwarding through the Mine. Gate-owned derivation, Token-program
account ownership, bump handling, resource/packet costs and legacy-state behavior
require affected review and eligible actual validation before use. Earlier
constructor/104-transaction results are not evidence for this changed source.

## Exact changed paths

- `solana/programs/solana/src/lib.rs`
- `solana/programs/solana/src/instructions/native.rs`
- `solana/programs/token-gate/src/lib.rs`
- `solana/programs/token-gate/src/instructions.rs`
- `solana/client/mint-v2.ts`
- `solana/tests/native_client_svm.ts`
- `solana/programs/solana/tests/native_lifecycle.rs`
- `solana/programs/solana/tests/token_gate.rs`
- `solana/test-programs/faulty-mine/src/lib.rs`
- `docs/native-mint-pda-source-proposal.md`
- `README.md`
- `CHANGELOG.md`

## Deferred validation — commands are not executed or newly authorized

When separately eligible, preserve exact source identities and use canonical
test-slot allocation for heavy commands. Required checks include actual formatting,
separate leaf SBF builds for both programs and affected fixtures, actual IDL
generation, strict TypeScript checks and the original lifecycle/recovery suites:

```
cargo +1.97.1 fmt --manifest-path solana/Cargo.toml --all -- --check
cargo build-sbf --arch v2 --manifest-path solana/programs/token-gate/Cargo.toml --sbf-out-dir solana/target/deploy
cargo build-sbf --arch v2 --manifest-path solana/programs/solana/Cargo.toml --sbf-out-dir solana/target/deploy
cargo build-sbf --arch v2 --manifest-path solana/test-programs/faulty-mine/Cargo.toml --sbf-out-dir solana/target/deploy
cargo build-sbf --arch v2 --manifest-path solana/test-programs/advance-proxy/Cargo.toml --sbf-out-dir solana/target/deploy
```

Then actual `anchor idl build -p solana --out idl/coremine.json --out-ts
idl/coremine.ts -- --lib` from `solana/`, with the established generated-comment
path normalization, followed by `npm --prefix solana run check` and the original
Node suite. The original Rust gate is `cargo +1.97.1 test --manifest-path
solana/Cargo.toml -p solana --test native_lifecycle --test token_gate --test
loader_acceptance --test verifier_cost --test native_client -- --nocapture`.
These commands require their existing dependencies; none were prepared/executed
here. Independent affected Standards and funds reviews remain required.

Acceptance must establish deterministic per-domain mint derivation, no external
mint signature, actual initialization/collection with both Token programs, preserved
legacy fixed-address/checkpoint binding and original financial/proof safeguards.
Full native, live-window, shared-supply, identity/immutability, public deployment and
PRRP migration requirements remain open; this source proposal clears none of them.
