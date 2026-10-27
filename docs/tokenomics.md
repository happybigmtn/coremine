# Tokenomics: final allocation 15% team, 35% investors, 50% public mining

## Final allocation (mainnet): 15% team, 35% investors, 50% public mining

G decided the final Coremine allocation on 2026-10-27 (12:42 PM ET):

| Share | Of total supply | How it is issued |
| --- | --- | --- |
| Team | 15% | Vests in proportion to public emission; **not** minted at creation |
| Investors | 35% | Vests in proportion to public emission; **not** minted at creation |
| Public mining | 50% | The halving mining schedule |

When X% of the public 50% has been mined, X% of the team share and X% of the investor share
are vested. There is no cliff and no linear time schedule.

Recipients and the mainnet deployment are reserved for G. The programs do not
hardcode percentages: the split comes from the currency profile (the airdrop ceiling against the
mined lifetime). No mainnet profile with this split exists yet; see
[production gaps §10](solana-production-gaps.md).

Everything below describes the **devnet r3 test profile (50/50), not the final allocation**.

This page explains where every CORE comes from, using the numbers of CORE on devnet: the
currency **r3** (on-chain symbol `CMR3`, 6 decimals), created with the Coremine programs. Every figure can be recomputed from
[`solana/configs/devnet-r3.json`](../solana/configs/devnet-r3.json) and the program code linked
below.

## The short version (devnet r3 test profile, 50/50)

- The total supply can never exceed **13,999,999.909 CORE**.
- Half of it, **6,999,999.9545 CORE**, is the **team allocation**. It is minted once, right after
  the currency is created, to the team wallet `4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT`.
- The other half, also **6,999,999.9545 CORE**, is **mined by the public**: 1,000 CORE per epoch
  at first, halving every 3,500 epochs.
- Nobody can mint anything else, as long as the programs are not upgraded (see the end of this
  page). The only mint authority is a program address of the Gate, and the Gate mints only these
  two ways.

![The total supply: the team allocation is minted at creation; the mined half arrives epoch by
epoch and halves every era](diagrams/supply-split.svg)

## Where CORE comes from

### 1. The team allocation, once

A currency is created with an **airdrop ceiling**: an amount reserved, at creation, for
a fixed list of recipients. The list is committed to as a Merkle root, so the chain stores 32
bytes, not the list. For r3 the list has exactly one entry: the team wallet, for the whole
ceiling. With one entry, the root is simply the hash of that entry
([`leaf_v3`](../solana/programs/token-gate/src/airdrop.rs)).

The claim:
- mints the whole ceiling to the team wallet's token account;
- leaves a permanent receipt, so it can happen only once;
- never expires (since v1.1.0).

The tests in
[`team_allocation.rs`](../solana/programs/solana/tests/team_allocation.rs) check four things: that
a wrong amount is refused, that the exact ceiling is minted once, that a second claim is refused,
and that mining afterwards adds only its own schedule.

### 2. Mining, epoch by epoch

Time is cut into **epochs**. In each epoch, everyone who proves a fixed amount of sequential
work shares that epoch's **budget** equally (see [How it works](walkthrough.md)). Each epoch has
two windows:
- the work window, 900 seconds on devnet;
- the proof window, 1,800 seconds.

The budget follows a halving schedule ([`emission.rs`](../solana/programs/solana/src/emission.rs)):

```
budget(era) = 1,000,000,000 base units >> era      (1,000 CORE in era 0)
era         = epochs seeded so far / 3,500
```

The `>>` is an integer halving, so the budget reaches zero in era 30: 10⁹ is less than 2³⁰.
Adding up every era gives the mined lifetime:

```
mined lifetime = 3,500 × Σ (1,000,000,000 >> era), era = 0 … 75
               = 3,500 × 1,999,999,987
               = 6,999,999,954,500 base units  =  6,999,999.9545 CORE
```

**Equal split.** If seven miners prove an epoch in era 0, each receives
`1,000,000,000 / 7 = 142,857,142` base units, and the remainder of 6 base units is never minted.
Rounding always goes down, so the supply never overshoots.

## How fast the mined half arrives (devnet r3 test profile)

An epoch cannot be shorter than its windows, and epochs start only when someone starts them. So
these are the earliest dates; a quiet network is slower.

| After | Mined so far | Team's share of all CORE in existence | At the earliest |
| --- | --- | --- | --- |
| creation | 0 | 100% | day 0 |
| era 0 (3,500 epochs) | 3,500,000 | 66.67% | about 36 days |
| era 1 | 5,250,000 | 57.14% | about 73 days |
| era 2 | 6,125,000 | 53.33% | about 109 days |
| era 4 | 6,781,250 | 50.79% | about 182 days |
| era 9 | 6,993,164.0625 | 50.02% | about 1 year |
| era 29 (the last that pays) | 6,999,999.9545 | 50.00% | about 3 years |

On devnet r3 the team's share approaches one half but never falls below it, unless the team
spends or gives away CORE. This table is the devnet r3 test profile (50/50), not the final
allocation: on mainnet the team's 15% vests with mining rather than existing at creation.

## The ceilings that hold all this

Three independent limits stand between the programs and over-issued CORE.

1. **The Mine's schedule.** The mining program pays an epoch at most its budget, and the total
   mined at most the mined lifetime (`Schedule::mined_ceiling` in
   [`emission.rs`](../solana/programs/solana/src/emission.rs)).
2. **The Gate's own ceilings.** The Gate is the separate program that holds the mint authority,
   and it recomputes the limits itself:
   - the mined lifetime;
   - a clock ceiling: no more than the budgets of the windows elapsed since the currency was
     created;
   - the airdrop ceiling.

   Since v1.1.0 the clock ceiling is anchored at creation. Before, a currency with
   `earliestStart: 0` gave the Gate no time limit at all. The code is `mined_ceiling` in
   [`instructions.rs`](../solana/programs/token-gate/src/instructions.rs), and the test is
   `gate_clock_ceiling_is_anchored_at_creation_when_the_earliest_start_is_past` in
   [`token_gate.rs`](../solana/programs/solana/tests/token_gate.rs).
3. **Conservation checks.** After every mint, both programs check that the mint's supply and
   the recipient's balance grew by exactly the amount minted.

Together they mean the supply can never exceed `mined lifetime + airdrop ceiling` =
13,999,999,909,000 base units.

## What this asks you to trust

- **The team (devnet r3).** Whoever holds the devnet team wallet's key holds half of all CORE that will ever exist,
  and more than half of the CORE in existence at every moment, unless they spend. They can sell,
  lend or give them away at will. This is the opposite of a "no premine" coin, and anyone offered
  CORE should be told.
  - On devnet, the coordinating machine holds the key.
  - **For mainnet, the team wallet should be a multisig:** named signers, a threshold no single
    person meets, and keys on separate hardware. There should also be a published vesting and
    spending policy ([production gaps §10](solana-production-gaps.md)).
  - On mainnet the team share is 15% and vests in proportion to public emission, as does the
    investors' 35%.
- **The upgrade authority.** Until the programs are made final, whoever holds the upgrade
  authority can change them, including how they mint.
- **The modulus.** Mining is fair only if nobody knows the factors of the RSA-2048 number the work
  is done in. See the README's trust warning.
