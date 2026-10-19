# 11: Make the kit generic with PRRP as one configuration

**What to build:** PRRP-specific chain layers, release approvals, names and comments move out of the kit source into a PRRP configuration, and both EVM and Solana have at least two named configurations, so another project can deploy a coin without PRRP names.

**Blocked by:** 01 (Fix the open low-severity review findings), 10 (Upstream PRRP-only miner changes into Coremine)

**Status:** done

**Size:** M

- [x] Kit sources contain no PRRP-specific names outside the PRRP configuration
- [x] Two named configurations build and pass tests on each chain family
- [x] PRRP-configured artifacts are byte-identical to before (or the differences are explained)

## Implementation notes (ticket/am-11)

- **Boundary.** Kit sources are `contracts/perp/src/`, `contracts/perp/chains/`, `coremine/` (except
  `coremine/configurations/prrp/`), `perp_miner/`, `perp_reference/`, `perp_services/` and the Solana program,
  client and tools; `tests/test_coremine_generic_kit.py` fails on any "prrp" there, and on chain numbers 998/99801
  outside Solana. Allowed exact strings: the protocol hash labels `PRRP-tip`, `PRRP-mine-tip`, `PRRP-airdrop`
  (published vectors and every deployed mine depend on them), the chain settings schema identifier
  `prrp-chain-settings/1`, and citations of `docs/specs/prrp/` and `docs/specs/prrp-emission-vectors/`.
  Tests, fixtures, `scripts/` and `contracts/perp/foundry.toml` (whose profiles are PRRP's builds) are not scanned.
- **PRRP configuration.** `contracts/perp/configurations/prrp/` (adapters, HyperEVM/Elysium chain layers, release
  approvals, exchange constants in `PrrpChainRules`), `coremine/configurations/prrp/` (constants and published-vector
  builders, `python -B -m coremine.configurations.prrp`), `configurations/prrp-local.json`,
  `solana/configs/prrp-local.json`, and PRRP's 998 entry in `configurations/checked-chains.json`.
- **Byte identity.** Against main 6e2a0f7, `scripts/coremine_configured_artifacts.py` shows identical executable
  code (CBOR metadata off) for PrrpMine/PrrpToken under the default, hyperevm-rehearsal and elysium profiles and for
  CoreMine/CoreToken plus unsigned creation data and ABI of prrp-local and copper-local (26 of 26 entries). With
  metadata on, the 22 code entries differ only in the trailer that hashes moved/edited sources. The generic EVM
  layer writes `ChainConfiguration.CHAIN_ID == chainNumber` (constant first) to keep the generated comparison's
  opcode order. All published vector files check byte for byte. The release miner build
  (`perp_miner/build_artifacts.py --no-checks`) gives identical linux-x86_64, linux-aarch64, macos-arm64 and OCI
  image bytes; the manifest's format and image reference are renamed (`coremine-miner-artifacts-1`,
  `coremine/miner:<version>`). The local `make` miner binary is identical.


**Resolution (2026-10-19):** The kit is generic: PRRP's chain layers, release approvals, names and vectors moved into a PRRP configuration (`configurations/prrp/`, `coremine.configurations.prrp`), with a second `copper` configuration for both EVM and Solana. Merged as 45a410f (merge of ticket/am-11 at a1c3994; merged tree identical to the branch tree). On main: tests.test_coremine_generic_kit 3 OK, forge 361 passed/2 skipped, elysium profile 5 passed, Python discover suite, published vectors, proof and airdrop list checks, Solana npm check/test and native_worker cargo tests passed (see merge report).

**Follow-ups:**
- Ticket 12: PRRP's pin must use the new paths: chain-layer/ChainLayer.sol in place of prrp-chain/PrrpChainLayer.sol, ChainRules or PrrpChainRules in place of the old PrrpChainRules, configurations/prrp/PrrpMine.sol in place of src/mining/PrrpMine.sol, coremine.configurations.prrp.{tip,emission,tip_consent,chain}_vectors, and the release dirs under configurations/prrp/chains/. Its exchange contracts use PrrpChainRules' exchange constants.
- tests/test_coremine_native.py CounterfactualNativeCosts (opt-in matched-cost fixture) is out of date. Its HELPER sha of CoreMine.sol has not matched main since ticket 01, and its single-generator design compiles the BASE commit against a PrrpChainLayer.sol from the candidate's generator, which no longer exists. Re-pin or retire it before rerunning.
- docs/specs/perp-mining-vectors/README.md is sha-pinned by test_perp_emission_reference, so it still shows `python -m perp_reference check --vectors tip|all`. The tip, emission and 99801 vectors now come from `python -m coremine.configurations.prrp`. Decide whether to re-pin that README after updating it.
- scripts/perp_miner_local_chain.py (PRRP-scene harness: build_contracts deploys PrrpMine) is imported by coremine.local_demo for LocalChain and build_miner. Consider splitting the generic local-chain helpers into the kit.
- The foundry.toml profiles elysium-test-values and checklist-standin point at test directories that do not exist (already noted in ticket 01); their remap keys were renamed only.
- Existing ~/.cache/prrp-miner-build inputs are not found under the new default ~/.cache/coremine-miner-build. Move them there, or pass --cache / COREMINE_MINER_BUILD_CACHE.
- Flaky ticket-04 test, unchanged by this branch: solana/tests/miner-exit.test.ts 'an aborted miner run ends its whole process group and releases the journey lease' failed one run out of four ('Missing expected exception: process ... is gone' at line 98) under CPU load.
- The protocol labels PRRP-tip, PRRP-mine-tip and PRRP-airdrop and the schema id prrp-chain-settings/1 stay in the kit as protocol bytes. Renaming them for other projects would mean a new protocol version and new vectors, which needs an owner decision.
- Context: the review covered c2bd82e (merge-base)..a1c3994 on ticket/am-11. No Agent tool was available, so the Standards and Spec axes were run in sequence in this one session, not as parallel sub-agents. The worktree has no CONTRIBUTING, AGENTS or coding-standards document, so the Standards axis used only the smell baseline plus GLOSSARY and the ADRs, and found no stale terms in either. Rerun here: tests.test_coremine_generic_kit, test_perp_sending_chains, test_perp_tip_reference and test_perp_emission_reference passed (133 tests OK). `python -m perp_reference check --vectors all` matched. `python -m coremine.configurations.prrp check --vectors all` matched all 5 files. The forge, cargo, npm and artifact-identity results were taken from the orchestrator's report and not rerun.
- Spec criterion 1 (no PRRP names in kit sources) is met and checked by tests/test_coremine_generic_kit.py, which scans only .sol/.py/.c/.h/.rs/.ts/Makefile. PRRP still appears in kit docs and data: perp_miner/README.md:126 and :970-971 ('20.833333333333333333 PRRP'), perp_services/chains/README.md:10 and :20, and perp_services/chains/elysium-testnet.json:31 (provenance text 'No PRRP contract is deployed'). Each describes the PRRP configuration or its provenance, so this is acceptable, but the scan does not enforce it for docs or JSON.
- Spec criterion 2 (two configurations per chain family) is met. EVM has configurations/prrp-local.json and copper-local.json built over the new generic contracts/perp/chains/evm/ChainLayer.sol. Solana has solana/configs/prrp-local.json and copper-local.json, the deployment.test.ts named-profile test and native_client.rs native_worker_named_{prrp,copper}_profile. One caveat: the Foundry default profile in contracts/perp/foundry.toml still maps `chain-layer/` to PRRP's HyperEVM layer, so the plain `forge build/test --root contracts/perp` in the kit README builds PRRP's configuration. This is documented in foundry.toml and the ticket notes; a later ticket may want a neutral default.
- Spec criterion 3 (byte identity) is met with the differences explained. Executable code is identical in 26 of 26 no-metadata entries. With metadata, code differs only in the CBOR trailer. The miner manifest identifiers are renamed: format coremine-miner-artifacts-1, image coremine/miner. Downstream impact: anything that pins with-metadata bytecode hashes or the old `prrp/miner` image reference (PRRP ticket 12 adoption) must re-pin. The recorded docs/research/perp-expansion/miner-artifacts/manifest.json still says prrp-miner-artifacts-1 and prrp/miner:0.2.0, which is correct as a historical record.
