# 16: Run the r3 upgrade on devnet and move the fleet's miners to it

**What to build:** Put release `v1.1.0-devnet` live on Solana devnet with `solana/tools/devnet-r3.sh`: upgrade the mining program and the Gate in place, create the r3 CORE currency (50% team allocation, 50% mined), claim the team allocation and write the worker manifest. Then move the fleet's ten `coremine` workers (miner-01..10) from r2 to r3 and check that each one mines and collects an r3 epoch.

**Blocked by:** none (release `v1.1.0-devnet` tagged 2026-10-22)

**Status:** done on branch `ops/devnet-r3-20261022` (not merged; see the last box)

**Size:** M

**Authority:** on 2026-10-22 the owner asked whether to move the miners to r3 now or after EDGE's first devnet bet, and answered "you choose". The coordinator chose now. Devnet-only operations with the devnet deployer were authorized on 2026-10-20. Nothing here touches mainnet or real funds.

**Naming:** the token is **CORE**; Coremine is the repo, the engine and the programs (owner, 2026-10-22). The r3 currency was created from the pinned profile `solana/configs/devnet-r3.json`, so its on-chain name is "Coremine Devnet r3" and its symbol is `CMR3`. These are in the currency account and cannot be renamed; any later rename needs a new currency or token metadata, which r3 does not have yet. Nothing in this run set a name or symbol beyond what the profile pins.

- [x] Dry run (`devnet-r3.sh --dry-run all`) against devnet is clean, with both builds equal to the release pins
- [x] Local rehearsal (`--rehearse <dir> all`, then `stop`) passes end to end
- [x] The fleet's r2 workers are inventoried read-only, then stopped (only `coremine-worker.service`)
- [x] `devnet-r3.sh all` on devnet: Gate extended and upgraded, mining program upgraded, currency created, team allocation claimed, manifest admitted
- [x] On chain: programs hold the release builds, the r3 accounts exist, mint supply equals the single team leaf, no open buffers
- [x] Every node runs the v1.1.0-devnet worker on the r3 currency with a new state root (`state-r3`) and the new manifest
- [x] Every node commits, proves and collects an r3 epoch, and its reward is on chain
- [ ] `solana/deployments/devnet-manifest.json` is on `main` (the quickstart says the coordinator commits it there; this branch carries it, see Notes)

## Dry run (2026-10-22 13:35Z, tree 3259630 = `v1.1.0-devnet`)

- **Builds:** `cargo build-sbf --arch v2` (cargo-build-sbf 4.4.0, platform-tools v1.57, rustc 1.95.0) gave exactly the release hashes: mining `4d52ac1b…95ef51` (667,648 bytes), Gate `a2a1e24a…f99d89f` (127,424 bytes).
- **Deployer:** `F3nmZ6pB…UiDwJ`, 27,357,936,080 lamports (27.36 SOL). It is the upgrade authority of both programs and the profile's founder.
- **Plan:** extend the Gate's ProgramData by 10,240 bytes (the build needs 160 more; the loader's minimum is 10,240), upgrade the Gate, upgrade the mining program (its 682,456-byte code space holds the smaller build), create the currency, claim the team allocation, write the manifest.
- **Allocation:** one Merkle leaf (position 0, empty path) paying 6,999,999,954,500 base units (6,999,999.9545 CORE) to the team wallet `4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT`. Mined lifetime is the same amount; total ceiling 13,999,999,909,000 (13,999,999.909 CORE). The recomputed profile is byte-identical to `configs/devnet-r3.json`.
- **r2:** the programs are upgraded in place (same IDs), and no account layout changes (only instruction handlers changed). The r2 currency `DXk9…ZZoF` and mint `81oc…FGuLn` stay on chain as history. The r2 workers' manifest pins the old code hash, so they refuse after the upgrade: r2 is abandoned, not migrated.
- Full output: `evidence/solana/devnet-r3-20261022/dryrun-output.txt`; rehearsal: `rehearsal-output.txt`.

## Devnet run (13:48:30Z to 13:49:41Z)

| Step | Signature |
| --- | --- |
| Gate `extendProgram` +10,240 bytes (slot 513,904,566) | `2M9UeqffgNy2kYLWe8VvAqhj2hz1Yx2aK9L3nPGoFWhR4QreYUxwrT6wuw96DqUnWvbaCaDcsPvf2dE9ELtXwNGx` |
| Gate upgrade (slot 513,904,673) | `5KkECeEL8X6yimQjB7B7mRL46TD9ft1cbmqaiyhDJzZNFnJvDrFR6WahKCf9p99TbJUweZgn6UAzCN3RNoa1GHu9` |
| Mining program upgrade (slot 513,904,795) | `4Wm1gXS8uh58w8gLdwNCmmdAqYDFWkXwA34xQZbFV5frWrd87WP186yBL9MRPbNEBfWkyPzXEUDPhmyuxTVA2AjC` |
| `create_currency` (slot 513,904,805) | `3qckTZc3PNQcCFhhTbKJc1ps6ygvdNTKtKdwRwBhVPJaDC6s1dNjhVRuvs6W77ExJM8Rnr8FKETXjG5xQeLLffNs` |
| Team allocation claim (slot 513,904,854) | `2SHBFNSSngyFhYm4ziu8En6HQmRLgDjsSdGkhVmUEghCdVEwfyBVsqdWUrn73wJws4g39sWaPbgkqQeKrv98ziEu` |
| Manifest admitted | slot 513,904,857 (read-only) |

The extend runs with its output discarded, so `record.jsonl` lacks its signature; it was read back from the chain. The deployer signed 793 transactions in the window (buffer writes included), none failed.

| What | Address |
| --- | --- |
| Mining program | `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` (ProgramData `4PVePNTJ…UHwF`, code space 682,456) |
| Gate | `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU` (ProgramData `BAvqsJzc…RcQY`, code space now 137,504) |
| r3 CORE currency (on-chain name "Coremine Devnet r3", symbol CMR3) | `GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT` |
| r3 CORE mint (classic SPL Token, 6 decimals, no freeze authority) | `BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes` |
| Mint authority (Gate supply PDA) | `53rjsS7LMCkb97yFBAGieUsfsaXAwbMDYU62ozsXeN1p` |
| Airdrop (allocation) account / team claim receipt | `EA6efXqfxg5WMdrwUcRzEGpqr3zqNk6VzZxpXyxMWD8p` / `4p8zcujXZ5qQ6sjQpcMLiMETQTRJtRktihfUqAcBJHxx` |
| Team wallet / its token account | `4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT` / `27CRZ5N4ZZSJ5WrPhRHSaajp3EY5NJwmMf24Xcrz9uCz` |

After the run (`chain-after.txt`): mint supply 6,999,999,954,500 = the team token account's balance; both upgrade authorities are still the deployer; no open buffers. The deployer went from 27,357,936,080 to 27,291,583,760 lamports: 66,352,320 spent (Gate extend rent 52,019,200, upgrade fees 3,960,000, currency, claim and the team's token account).

## The fleet

Before (13:3xZ, `inventory-before-raw.txt`, `status-r2-before/`): all ten nodes ran `coremine-worker.service` (enabled, active since 2026-10-20 23:12 CEST), code `6373948` (`solana-devnet-r2`), currency `DXk9…ZZoF`, state root `state-r2`, and were mining r2: each had collected 158 to 162 epochs, latest 218/219, with journeys open on 219 and 220. Payer balances were 0.148 to 0.236 SOL.

Stop (13:46:58Z, right after epoch 219 collected): `systemctl stop coremine-worker` on each node, graceful, exit 0, no miner process left. Each worker left its r2 journeys for epochs 220 and 221 open (two nodes also 219), and these will never collect: their commitment and proof rent stays locked and the r2 rewards for those epochs are forfeit. That is about 0.015 to 0.03 devnet SOL per node. `status-r2-stopped/` names them, with five in-flight signatures.

Move (13:50Z miner-01 as the canary, 13:52Z the other nine; `migrate.sh`, `migrate/`):
1. `install-worker-host.sh` with a bundle of `release/v1.1.0-devnet` (3259630) and the new manifest. The keys and the state roots are kept.
2. `worker.json`: `currency` set to the r3 currency and `stateRoot` to `state-r3`. Everything else is kept, including each node's CM-00 recipient. A backup is at `worker.json.pre-r3`.
3. `systemctl start coremine-worker`.

Every worker passed admission and committed to r3 epoch 1 (`9yNk97zzfZDpdZwgfEJLUVhuDmUjBTm43sPMwBeEjFsw`).

**r3 epoch 1 (`9yNk97zz…EjFsw`), collected on all ten by 14:39Z** (`r3-after.txt`, `status-r3-after/`):
- Each node has `status` running, currency `GCmh…H2xT`, state root `state-r3`, one epoch collected.
- Each node's recipient holds 100,000,000 base units (100 CORE = 1,000 / 10) on chain.
- The mint supply is 7,000,999.9545 CORE: the team's 6,999,999.9545 plus the 1,000 mined.
- Epochs 2 and 3 were already committed and proving on every node.
- Payer balances after: 0.112 SOL (miner-09) to 0.204 SOL. The worker's refusal floor is 0.032.

| Node | Before (r2) | After (r3) |
| --- | --- | --- |
| miner-01 … miner-10 | `coremine-worker.service` active, `6373948`, r2 `DXk9…ZZoF`, `state-r2`, 158–162 epochs collected | `coremine-worker.service` active, `3259630` (v1.1.0-devnet), r3 `GCmh…H2xT`, `state-r3`, epoch 1 collected (100 CORE each) |

The deployer's balance was unchanged by the move: 27,291,583,760 lamports. No node was funded.

## Notes

- Ops files that hold keys (upgrade-buffer keypairs, now empty) stay in the coordinator's private directory, never in git. The evidence names keys by path only.
- `docs/quickstart-devnet.md` says the coordinator commits `solana/deployments/devnet-manifest.json` to `main`, and `docs-sync.test.ts` then drops the "Is r3 live yet?" requirement. This branch carries the manifest. Merging it to `main` (and dropping that note from the quickstart and the site) is left to whoever integrates Coremine `main`.
- 2026-10-22: a security review rated `migrate.sh` HIGH. Root did the `worker.json` backup, rewrite, chown and rename inside the coremine-writable `/home/coremine/worker`, so a planted symlink could have made root overwrite or chown any file. `migrate-hardened.sh` replaces it for any future run: the steps run as `coremine`, and root first refuses symlinks. `migrate.sh` stays unedited as the record of what ran, and all ten nodes (miner-01..10) ran it. A re-check (`migrate-recheck.txt`) found every `worker.json`, `.pre-r3` and `deployment.json` to be a regular coremine-owned 0600 file with one link, no symlinks and no stray `.new`, and only `currency` and `stateRoot` changed.
- Residual, in the repo's `solana/tools/install-worker-host.sh` (not changed here): as root it still `install`s `deployment.json` into `/home/coremine/worker`, and on a first install it writes and chowns `worker.json` there. The same hardening applies to it.
- The CLI's `solana program extend` output is discarded by `devnet-r3.sh`, so its signature is not in `record.jsonl`. A follow-up could record it.
