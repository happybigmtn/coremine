# PRRP emission and airdrop: description and test vectors

This directory is the second part of the reference model's published vectors. It covers what the halving schedule
and the airdrop added to the PRRP token and its mining contract: the budget of an epoch from its place among seeded
epochs, the era the mine reports, the token's mined ceiling at a given time, the reward of a verified claim, the
two lifetime ceilings, and the airdrop tree with the rounding of entitlements. It restates
`docs/specs/prrp/token-and-mining.md`, sections 1.2, 1.3, 1.4, 3.3, 3.7 and 6, at the level a second builder needs.
Where this file and the specification differ, the specification wins and this file has a bug.

| File | What it is |
|---|---|
| `README.md` | this description |
| `vectors.json` | the vectors, format `prrp-emission-vectors-v1`, written by the reference model |
| `perp_reference/` (repository root) | the reference model: `schedule.py` (eras, budgets, ceiling, reward), `airdrop.py` (leaf, path, tree builder, entitlements), `__main__.py` (command line) |
| `coremine/configurations/prrp/` | PRRP's configuration: its constants (`__init__.py`), `emission_vectors.py` (this vector file) and its command line (`__main__.py`) |
| `tests/test_perp_emission_reference.py` | the checks |

**The first part is unchanged.** Ticket 02 published `docs/specs/perp-mining-vectors/` (description, `vectors.json`
in format `perp-mining-vectors-v1`, and the test modulus) for the mining constructions: seed, base, commitment,
tree of commitments, digest, candidate prime, primality test and proof. Nothing here replaces or edits it; that
file still regenerates byte for byte with the fingerprint its ticket records, and a test checks so. The two files
have separate format names and are versioned separately.

## Status and limits

- **Nobody has reviewed any of this.**
- **Every input is artificial.** The addresses, holdings, sibling hashes and times in `vectors.json` were made up
  for it. The vectors show that two implementations compute the same numbers and bytes. They say nothing about the
  real airdrop list, the snapshot, the launched Papertrade's token or any deployment. This file uses no modulus, so
  it also says nothing about the real modulus or the setup assumption.
- The model is research code for producing and checking vectors. It is not a token and not a mine: it keeps no
  record of who has claimed, of the time or of running totals. Passing its tests authorizes no deployment, signing or
  use of capital.

## Running the model

From the repository root, with the tooling interpreter (`~/.local/share/papertrade-tooling/venv/bin/python`, which
has `pycryptodome` for Keccak-256 and `web3` for the tests):

    python -B -m coremine.configurations.prrp check --vectors emission          # rebuild in memory, compare byte for byte; exit 1 if different
    python -B -m coremine.configurations.prrp write --vectors emission          # rewrite vectors.json
    python -B -m coremine.configurations.prrp write --vectors emission --out F  # write somewhere else
    python -B -m perp_reference check                             # the first file, exactly as before
    python -B -m unittest discover -s tests -p 'test_perp_emission_reference.py'

Each command prints one JSON object. With no `--vectors` the command acts on the first file, as it did before this
part existed.

## Conventions

Every amount is a whole number of base units; one PRRP is 10^18 base units. In `vectors.json` an amount of base
units is a decimal string, because most of them are above 2^53; times, counts, places, eras, `W`, `H` and
positions are JSON numbers. `x >> k` is `x` halved `k` times with the remainder dropped each time, which equals
`floor(x / 2^k)`. `floor(a / b)` is division with the remainder dropped. Times are seconds.

"Hash" is Keccak-256 (the function behind the EVM's `keccak256`), not SHA3-256. `‖` joins byte strings with nothing
between them: no length prefix, no padding, no separator. This is what Solidity's `abi.encodePacked` produces for
the types named below, and the tests rebuild every hash that way.

**Names.** The token is PRRP and the airdrop label begins with those letters. The six mining labels that begin with
the letters PERP keep their bytes: `PERP-seed`, `PERP-base`, `PERP-commit`, `PERP-digest`, `PERP-prime` and
`PERP-mr` are protocol bytes, not a token name, and the first vector file and every miner depend on them exactly as
written. The airdrop label is the only one that begins with PRRP. A builder must not "correct" either spelling to
match the other.

## The constants

| Symbol | Value | Meaning |
|---|---|---|
| `B` | 41,666,666,666,666,666,666,666 base units = `floor(1,000,000 × 10^18 / 24)` | the epoch budget of the first era |
| `W` | 3,600 seconds | the work window |
| `H` | 3,500 seeded epochs (72 in the throwaway rehearsal only) | the era length |
| last era | 76 | the last era whose epochs have a budget |
| mined ceiling | 291,666,666,666,666,666,666,536,000 base units = 291,666,666.666666666666536 PRRP | the lifetime ceiling of `minedTotal` |
| airdrop ceiling | 15,350,877,192,982,456,140,344,000 base units = 15,350,877.192982456140344 PRRP | the lifetime ceiling of `airdroppedTotal` |
| largest supply | 307,017,543,859,649,122,806,880,000 base units = 307,017,543.85964912280688 PRRP | the sum of the two |

The airdrop ceiling is exactly one nineteenth of the mined ceiling and exactly one twentieth of the largest supply.
`B`, `W`, `H` and the earliest start `t0` are constructor values of both contracts, so the model takes them as
arguments; the vectors mostly use the values above, an era of 72, and in two places a made-up `B` of 2^200 (below).

## 1. Era and budget of an epoch

The mine keeps `seededCount`, the number of epochs whose seed has been fixed. When an epoch starts:

    s = seededCount + 1                    the place this epoch takes among seeded epochs if its seed is fixed
    e = floor((s − 1) / H) + 1             its era, counted from 1
    budget = B >> (e − 1)    if e ≤ 76
    budget = 0               if e ≥ 77

The second line of the budget is a rule of its own and not a consequence of the first. With the real `B`, which is
below 2^76, halving 76 times already gives zero. With another `B` it does not, and a shift by 256 or more is not
defined the same way everywhere. The vector `large-budget-era-77-first` uses `B = 2^200` and an era of 72: halving
76 times would leave 2^124, and the budget is zero.

Rows of `budgets` in the file give `B`, `H`, `seeded_before` (the value of `seededCount` at the start), `place`,
`era` and `budget`. They cover the first and last epoch of the first era, the first of the second, eras 3, 4, 5, 75,
76 and 77, an era far beyond the width of `B`, and the same edges for an era of 72. The array `eras` lists all 76
eras for `H = 3,500`: the budget, the most the era can create (`H × budget`) and the running sum, which ends at the
mined ceiling.

| Era | Budget per epoch, base units |
|---|---|
| 1 | 41,666,666,666,666,666,666,666 |
| 2 | 20,833,333,333,333,333,333,333 |
| 3 | 10,416,666,666,666,666,666,666 |
| 4 | 5,208,333,333,333,333,333,333 |
| 5 | 2,604,166,666,666,666,666,666 |
| 75 | 2 |
| 76 | 1 |
| 77 and later | 0 |

## 2. The era the mine reports

    era reported = 1                                   if seededCount = 0
    era reported = floor((seededCount − 1) / H) + 1    otherwise

This is the era of the most recently seeded epoch. It is not the era of the epoch that is about to start. At a
halving the two differ for one step: with `H = 3,500` and `seededCount = 3,500` the mine still reports era 1, while
an epoch started now is stored with the second era's budget. The report becomes 2 when that epoch's seed is fixed.
Rows of `reported_era` give both: `era_reported`, and `next_epoch_era` with `next_epoch_budget` for the real `B`.
The report keeps rising after the seventy-sixth era (77 at `seededCount = 266,001`).

## 3. The mined ceiling at a given time

The token computes this bound itself from `B`, `W`, `H` and `t0`:

    ceiling(t) = 0                                              if t < t0
    k = floor((t − t0) / W)                                     whole work windows elapsed
    whole = floor(k / H),  rest = k mod H
    ceiling(t) = H × (B + (B >> 1) + … + (B >> (whole − 1))) + rest × (B >> whole)     if whole < 76
    ceiling(t) = H × (B + (B >> 1) + … + (B >> 75))                                    if whole ≥ 76

Slot `i`, counted from 1, has budget `B >> floor((i − 1) / H)`, and slots after the seventy-sixth era add nothing.
The sum is made from whole eras plus a remainder: the only loop is over eras, at most 76 turns, never over slots.
The tests compare every vector with a sum made one slot at a time.

Rows of `ceilings` give `B`, `W`, `H`, `t0`, `t`, `whole_windows` (`k`) and `ceiling`. The vectors use an artificial
`t0` of 1,800,000,000. They cover time zero, one second before `t0`, `t0` itself, one second short of the first
window, 24 windows (999,999,999,999,999,999,999,984 base units, the figure the specification gives for 86,400
seconds), one second short of the first halving, 3,499, 3,500 and 3,501 windows, 6,999, 7,000 and 7,001 windows,
265,999, 266,000 and 266,001 windows, a thousand years on, and an era of 72 at 72, 73, 217, 5,472 and 6,000 windows.

| Windows elapsed, `H = 3,500` | Ceiling, base units |
|---|---|
| 3,499 | 145,791,666,666,666,666,666,664,334 |
| 3,500 | 145,833,333,333,333,333,333,331,000 |
| 3,501 | 145,854,166,666,666,666,666,664,333 |
| 7,000 | 218,749,999,999,999,999,999,996,500 |
| 7,001 | 218,760,416,666,666,666,666,663,166 |
| 265,999 | 291,666,666,666,666,666,666,535,999 |
| 266,000 and every later time | 291,666,666,666,666,666,666,536,000 |

With an era of 72 the schedule can create 5,999,999,999,999,999,999,997,312 base units in all.

## 4. The reward of a verified claim

    reward = floor(budget / count)          count ≥ 1 is the epoch's number of verified claims
    uncreated = budget − count × reward     never created, then or later

When the reward is zero the claim is marked collected and the token is not called (`token_called` is false in the
file). An epoch with no verified claim has nothing to collect, and the model refuses the question.

| Vector | Budget | Count | Reward | Uncreated |
|---|---|---|---|---|
| `first-era-1-claim` | 41,666,666,666,666,666,666,666 | 1 | 41,666,666,666,666,666,666,666 | 0 |
| `first-era-10-claims` | 41,666,666,666,666,666,666,666 | 10 | 4,166,666,666,666,666,666,666 | 6 |
| `first-era-1000-claims` | 41,666,666,666,666,666,666,666 | 1,000 | 41,666,666,666,666,666,666 | 666 |
| `first-era-3-claims` | 41,666,666,666,666,666,666,666 | 3 | 13,888,888,888,888,888,888,888 | 2 |
| `second-era-1000-claims` | 20,833,333,333,333,333,333,333 | 1,000 | 20,833,333,333,333,333,333 | 333 |
| `era-67-1000-claims` | 564 | 1,000 | 0 | 564 |
| `era-76-2-claims` | 1 | 2 | 0 | 1 |
| `era-76-1-claim` | 1 | 1 | 1 | 0 |
| `era-77-1-claim` | 0 | 1 | 0 | 0 |

## 5. The airdrop tree

Lengths in brackets are the bytes of the hash input.

    leaf  = hash(0x00 ‖ "PRRP-airdrop" ‖ account ‖ amount)        [1 + 12 + 20 + 32 = 65]
    inner = hash(0x01 ‖ left ‖ right)                              [1 + 32 + 32 = 65]

| Field | Width | Byte order | Solidity type |
|---|---|---|---|
| the prefix | 1 byte: `0x00` for a leaf, `0x01` for an inner node | | `bytes1` |
| the label `"PRRP-airdrop"` | 12 bytes, `0x505252502d61697264726f70` | ASCII, no terminator, no length, as written | `string` |
| the account | 20 bytes | as the address is written | `address` |
| the amount, in base units | 32 bytes, zero bytes in front | most significant byte first | `uint256` |
| a child hash, `left` or `right` | 32 bytes each, left first | as the hash function returns them | `bytes32` |
| a sibling in a path | 32 bytes | as the hash function returns them | `bytes32` |
| the position | a whole number, not hashed | bit `k` (bit 0 is the lowest) belongs to the `k`-th sibling, counted from zero at the leaf | `uint256` |

**Reading a path.** A claim carries the account, the amount, a position and a path: the list of sibling hashes from
the leaf upward. Start with the leaf. For sibling `k`, counted from zero: if bit `k` of the position is zero the node
held is the left one, `node = hash(0x01 ‖ node ‖ sibling)`; otherwise it is the right one,
`node = hash(0x01 ‖ sibling ‖ node)`. The claim's tree check passes when the last node equals the root. A path has
at most 32 siblings, and the position must be below two to the power of the number of siblings, so a root that is
itself one leaf has an empty path and position zero. These are the rules of the tree of commitments in the first
part, with 32 in place of 24 and an account and amount in place of a commitment.

**Why the prefixes matter here.** After its prefix byte a leaf is 12 + 20 + 32 = 64 bytes and an inner node is
32 + 32 = 64 bytes. With one prefix for both, an inner node whose left child happened to be the label followed by an
account would be, byte for byte, that account's leaf for the amount written in the right child. The vector
`leaf-presented-as-inner-node` builds exactly that tree and shows the claim refused; a test shows it would pass with
a shared prefix.

**Building a tree.** The specification does not say how a tree is built over a list; it fixes the leaf, the inner
node and how a path is read. The model's builder is this model's own choice, stated so that ticket 98's tool and a
second implementation can reproduce a root from the same balances:

1. One leaf for each address with an entitlement above zero, in ascending order of address (the 20 bytes compared
   as a number).
2. Each level pairs its nodes from the left. A last node without a partner goes up to the next level unchanged; it is
   not paired with itself and not hashed again.
3. Repeat until one node is left: the root.

A leaf that is carried up at some level has no sibling there, so its path is shorter and its position has one bit
for each sibling it does have. In the tree of seven below the last leaf has two siblings and position 3; the other
six have three siblings and positions 0 to 5. The same root is reached by splitting the ordered leaves at the
largest power of two below their number and hashing the two halves' roots, which is how the tests rebuild it.

## 6. Entitlements

For a list of holders, each with a holding above zero, and a ceiling `C`, with `S` the sum of the holdings:

    rounded down = floor(C × held / S)
    remainder    = (C × held) mod S            the fractional remainder is remainder / S
    left over    = C − sum of every rounded-down share

The base units left over go one each to the holders with the largest remainders; among equal remainders the lower
address comes first. Every entitlement is its rounded-down share or one base unit more, and the entitlements sum to
`C` exactly. All of it is whole-number arithmetic: nothing is rounded twice and no fraction is stored.

The published list has seven artificial holders, listed out of address order, holding 1, 250, 2, 1, 5, 2 and 1
whole tokens of 10^18 units. `C` is the airdrop ceiling. 4 base units are left over. The holders of 250 and of 5
have the two largest remainders and take one each. The three holders of 1 tie for the next place, and the remaining
two units go to the two with the lower addresses; the third, with the highest address of the three, gets none.

## The vectors for the tree

- `trees.one_leaf`: one holder with the whole airdrop ceiling. The root is the leaf,
  `0xde4ee047cd8979cf519702e8815b99137eea27200e0ec3f292e7f349bfb7931c`.
- `trees.seven_leaves`: the seven entitlements above. Levels of 7, 4, 2 and 1 nodes; the last node of the first
  level is carried up. Root `0xa747372f7cf0d21b092bb4c68b0deb962b916fbe051feaba51b17b4f48c9b6c1`. Each leaf is given
  with its 65-byte hash input, its position and its path.

| Claim | Outcome | What it shows |
|---|---|---|
| `one-leaf` | accepted | empty path, position zero |
| `seven-leaves-first` | accepted | three siblings, position 0 |
| `seven-leaves-last` | accepted | the carried-up leaf: two siblings, position 3 |
| `path-of-32-siblings` | accepted | the longest path, position `0xa5000001`; the siblings are arbitrary hashes, since the rule fixes how a path is read and not what stands beside it |
| `leaf-presented-as-inner-node` | refused, `path_does_not_reach_root` | see "Why the prefixes matter here" |
| `wrong-amount` | refused, `path_does_not_reach_root` | a listed account asking for one base unit more |
| `wrong-position` | refused, `path_does_not_reach_root` | the right path read with the lowest position bit flipped |
| `path-of-33-siblings` | refused, `path_too_long` | one sibling more than allowed |
| `position-not-below-two-to-the-path-length` | refused, `position_out_of_range` | position 8 with three siblings |

The reasons are the model's own names, not a contract's refusal codes. The model checks the account and amount
widths first, then the path length, then the position, then each sibling's width, then the root.

## What the model does not decide

- **How the real tree is built.** The builder above is the model's. If the snapshot tool or the manifest uses
  another order of leaves or another rule for an unpaired node, the token is unaffected, because the token only reads
  paths; the root would differ from this model's, and one of the two would have to change.
- **An entitlement of zero base units.** A holder whose share rounds down to nothing and who gets no left-over unit
  is returned by `entitlements` with an amount of zero. The builder refuses a leaf of zero, so such a holder must be
  left out of the tree by whoever builds it. The specification says each entitled address has one leaf and does not
  say whether an entitlement of nothing is one.
- **When the mine reports `emission_ended`.** The specification says the mine reports it after the seventy-sixth
  era; the model gives the era and the budget and leaves the name of that state to the mine.
- **The other checks of a claim.** The time, the mine's era, whether the account has claimed and the running total
  against the ceiling are the token's state and are not modelled.
- **The real list.** Who held what at the snapshot, how staked holdings are attributed and which addresses are
  excluded belong to the snapshot tool and the owner.
