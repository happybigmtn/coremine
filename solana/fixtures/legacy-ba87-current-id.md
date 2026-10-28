# Legacy ba87 fixtures and program identity

`programs/solana/tests/native_lifecycle.rs` checks that a currency created by the
v1 ("ba87", commit `ba87dc0a7a941d4aad0fe440489c2e64e4a8af38`) creation handler,
with its externally signed mint, keeps its stored state when the current v2
programs are loaded and then completes the full mining, admission, collection and
rent lifecycle. `solana/scripts/build-legacy-ba87.sh` builds both fixtures it uses.

## Why there are two fixtures

ba87dc0 declares its own program IDs: `declare_id!` is
`FrYq6RzQi1LmwNbM8HNUR7Hk8qPrDU1Napvexj6nSmES` in the Mine and
`3ZvESShPULHcJSWHaMPv4GKzH2zebR6AEWKwDShmPfFs` in the Gate. The Gate also binds its
currency to the Mine through `MINING_PROGRAM_ID`, with `owner=` and
`seeds::program=`. The repository's IDs have since become
`268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` and
`B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU` (`solana/tools/program-ids.ts`).

The continuation test was qualified while both sets of programs had the same IDs
(`evidence/solana/mint-pda-local-validation/`), so loading v2 replaced the programs
at the same addresses. After the IDs changed, the test still installed the
historical ELFs at the current IDs. Anchor's entrypoint refuses to run a program at
an ID it does not declare. The first legacy creation therefore failed with
`InstructionError(1, IncorrectProgramId)` after 29 CU, before any v2 load. The
diagnostic run on 62a917c10031531d1e150c1f847c68b028ca566d recorded this, with log
sha256 `9f799d1ea5bee8ab9be8929edcfb2bba3b48038a54f30afc1c0410a77f94780a`. The
refusal is correct: the fixture, not the program, was inconsistent.

| | `target/legacy-ba87/` (historical) | `target/legacy-ba87-current-id/` (identity-normalized) |
|---|---|---|
| Bytes | The exact ba87dc0 build and IDL, pinned by `legacy-ba87.SHA256SUMS` (unchanged) | ba87dc0's source with only the literals in `legacy-ba87-current-id.substitutions` replaced, built with the same toolchain |
| Declared Mine / Gate IDs | `FrYq6…` / `3ZvES…` | `268W6…` / `B1kRq…` (the current IDs) |
| Runs at | ba87's IDs only | the current IDs only |
| Used for | The v1 ABI (the `create_currency` discriminator); historical creation at its own IDs; refusal at every other ID | Legacy creation at the current IDs, then v2 replacement at the same IDs and the full lifecycle |

The identity-normalized fixture is ba87's creation and stored-state code compiled at
the current program addresses. It is not the historical ELF bytes. Those are
retained unchanged and still run, at their own IDs. It is also not a migration
between program addresses. State created at ba87's IDs belongs to the programs at
those IDs, and the current programs refuse it. No account is copied, relabelled,
fabricated or rewritten. The v2 load is a local program-cache replacement at
unchanged IDs. It is not a qualification of an upgrade authority or a public upgrade
procedure. Production program IDs, sources, IDLs and deployment manifests are
unchanged.

## Exact substitutions

`legacy-ba87-current-id.substitutions` lists three literals: the Mine `declare_id!`,
the Gate `declare_id!`, and the Gate's `MINING_PROGRAM_ID`. The `declare_id!`
literals are the ones recorded for ba87dc0. `MINING_PROGRAM_ID` follows from ba87's
Gate binding its currency through `owner=MINING_PROGRAM_ID` and
`seeds::program=MINING_PROGRAM_ID`; `tools/program-ids.ts` lists the same places for
the current tree. Before it builds anything, the script refuses unless:

- the rows' current literals are this tree's two `declare_id!`s, and their ba87
  literals are ba87dc0's two `declare_id!`s;
- the historical build reproduces `legacy-ba87.SHA256SUMS`, which also attests the
  toolchain;
- in a fresh, clean worktree of ba87dc0, the ba87 literals occur under
  `solana/programs/` exactly on the listed lines of the listed files, and the
  current literals not at all;
- after `sed` replaces them, only the listed files changed, no ba87 literal remains
  under `solana/programs/`, and reversing the substitutions yields ba87dc0's bytes.

The two ELFs are built only from `solana/programs/{solana,token-gate}`, the
registry and ba87's `Cargo.lock`. Occurrences elsewhere (IDLs, `Anchor.toml`, test
programs, client tests) are not build inputs. They stay unchanged and are listed in
`historical-occurrences`.

## Tests

- `legacy_ba87_elfs_execute_only_at_the_program_ids_they_declare` checks that
  the retained IDL carries ba87's Mine ID, and that the normalized ELFs differ from
  both the historical and the current ELFs. It then installs the ELFs in six ways.
  At the current IDs: both historical (the diagnosed case), historical Gate with
  normalized Mine, and both normalized. At ba87's IDs: both normalized, normalized
  Gate with historical Mine, and both historical. Each mismatched pairing is
  refused with `InstructionError(1, IncorrectProgramId)`, and the mismatched
  program's own refusal is logged (directly, or inside the Mine's Gate CPI). It
  creates no currency, supply or mint, and costs only the fee. The two matched
  pairings create the currency.
- `legacy_ba87_historical_creation_matches_identity_normalized_creation` runs
  for Token and Token-2022. The historical ELFs at ba87's IDs and the normalized
  ELFs at the current IDs create the same legacy currency, with the same founder,
  mint key and parameters. Owners are each bank's own programs; lamports and lengths
  are equal. Every currency, supply and mint byte is identical except the
  identity-derived supply/currency address, the canonical bump (checked against
  each bank's own derivation) and the mint authority (each bank's supply PDA). In
  the historical bank, the current programs installed at the current IDs then
  refuse `start_epoch` on ba87's currency and leave it unchanged.
- `legacy_gate_stored_mint_continues_full_lifecycle_after_v2_program_load` keeps
  every original lifecycle and economic assertion. It now creates the legacy
  currency with the normalized ELFs, checks the state bytes are unchanged across
  the v2 load at the same IDs, then completes the lifecycle.

## Operator recipe

```sh
# Pinned toolchain: cargo-build-sbf 4.4.0, platform-tools v1.57; host rust per ba87's rust-toolchain.toml.
solana/scripts/build-legacy-ba87.sh
(cd solana/target/legacy-ba87 && sha256sum --check --strict ../../fixtures/legacy-ba87.SHA256SUMS)
(cd solana/target/legacy-ba87-current-id && sha256sum --check --strict SHA256SUMS)
cat solana/target/legacy-ba87-current-id/PROVENANCE
cat solana/target/legacy-ba87-current-id/identity.diff    # expected: the three listed lines, nothing else
cmp solana/target/legacy-ba87-current-id/substitutions solana/fixtures/legacy-ba87-current-id.substitutions
git status --porcelain                                      # the build leaves the source tree unchanged
# Current programs and tests, from solana/ (as in the script header):
cd solana
for m in programs/token-gate programs/solana test-programs/advance-proxy test-programs/faulty-mine; do
  cargo build-sbf --arch v2 --manifest-path $m/Cargo.toml --sbf-out-dir target/deploy
done
cargo test -p solana --test native_lifecycle legacy_ -- --nocapture
cargo test -p solana --test native_lifecycle
```

A second run of the script should produce the same `SHA256SUMS`.

## Pinning

The reviewed identity-normalized hashes are committed in
`legacy-ba87-current-id.SHA256SUMS`. The build script and the native runtime loader both refuse any
normalized ELF that does not match that pin, and native test output records the actual normalized
and current-artifact SHA-256 values. `legacy-ba87.SHA256SUMS` stays byte-identical as the pin for
the historical bytes. These normalized ABI tests are not real cross-address migration.
