# 11: Make the kit generic with PRRP as one configuration

**What to build:** PRRP-specific chain layers, release approvals, names and comments move out of the kit source into a PRRP configuration, and both EVM and Solana have at least two named configurations, so another project can deploy a coin without PRRP names.

**Blocked by:** 01 (Fix the open low-severity review findings), 10 (Upstream PRRP-only miner changes into Coremine)

**Status:** ready-for-agent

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

