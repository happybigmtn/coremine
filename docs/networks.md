# Networks

Coremine runs on Solana. Each deployment is two programs (the mining program and the Gate) and
any number of **currencies**, each with its own SPL mint. The machine-readable source of these
values is [`solana/deployments/`](../solana/deployments/devnet.json). A test,
`tests/docs-sync.test.ts`, checks that every address on this page matches those files.

## Devnet: r3, CORE (current)

Release `v1.1.0-devnet`. r3 is CORE, the games' coin; its on-chain name and symbol below are
the devnet codes. It has been live since 2026-10-22: the coordinating machine created it with
[`solana/tools/devnet-r3.sh`](../solana/tools/devnet-r3.sh) and moved the fleet to it
(`evidence/solana/devnet-r3-20261022/`).

| What | Address |
| --- | --- |
| Mining program | `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` |
| Gate | `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU` |
| Currency, "Coremine Devnet r3" | `GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT` |
| Mint, CMR3: classic SPL Token, 6 decimals, no freeze authority | `BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes` |
| Mint authority: the Gate's supply PDA | `53rjsS7LMCkb97yFBAGieUsfsaXAwbMDYU62ozsXeN1p` |
| Team wallet, 50% of the supply (devnet r3 test profile (50/50), not the final allocation) | `4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT` |
| Founder and upgrade authority | `F3nmZ6pBEpBagM8cydQJDhMV4SvtmYp4qJrvwbvUiDwJ` |

Parameters:
- the RSA-2048 challenge modulus;
- `T = 20,000,000` squarings;
- a 900 s work window and an 1,800 s proof window;
- an epoch budget of 1,000 CORE, halving every 3,500 epochs;
- a team allocation of 6,999,999.9545 CORE, equal to the mined lifetime. This is the devnet r3
  test profile (50/50), not the final allocation (15% team, 35% investors, 50% public mining;
  see [tokenomics](tokenomics.md)).

The worker's pins for these programs are in
[`solana/deployments/devnet-manifest.json`](../solana/deployments/devnet-manifest.json).

## Devnet: r2 (history)

Release `solana-devnet-r2` and `v1.0.0-devnet`, live from 2026-10-20 until the r3 upgrade. Its
currency still exists, but it is not CORE, and its worker pins
([`devnet-r2-manifest.json`](../solana/deployments/devnet-r2-manifest.json)) stop matching once
the programs are upgraded.

| What | Address |
| --- | --- |
| Currency, "Coremine Devnet Rehearsal" | `DXk9VqY689srKkEAKDje1HkH8JTZVYszLA8qunNXZZoF` |
| Mint, CMDEV: 6 decimals | `81ocvU88sg5DBLCH4GXifTJXtWNxCk7CpzY6Sk8FGuLn` |

It used the same programs, before the r3 upgrade. r2 had no team allocation: all of its supply
was mined.

## Mainnet

**Not deployed.** Nothing in this repository authorizes a mainnet deployment. Before one, the
items in [production gaps](solana-production-gaps.md) must be resolved:
- a modulus decision;
- an external audit;
- final (immutable) programs;
- a multisig team wallet;
- keyed RPC providers;
- monitoring.
