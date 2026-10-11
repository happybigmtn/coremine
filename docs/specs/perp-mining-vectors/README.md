# PERP mining: byte-level description and test vectors

This directory describes, byte by byte, every value the PERP mining contract computes, and publishes test vectors
for each of them. It restates `docs/specs/prrp/token-and-mining.md`, sections 2 and 3, and
`docs/specs/prrp/decentralized-operation.md`, sections 3.1 and 6.4, at the level a second builder needs. Where this
file and the specification differ, the specification wins and this file has a bug.

**The commitment changed after the first vectors were published.** A miner now records
`c = hash("PRRP-tip" ‖ w ‖ tip ‖ payee)`, where `w` is the hash that used to be the commitment itself (section 5).
`vectors.json` was made before that and its bytes are unchanged: what it calls a commitment is the work fingerprint
`w`, and its records, trees and proofs are of work fingerprints. `tip-vectors.json` holds the vectors for `c` and
for everything that came with it. "What the vector files hold", below, says exactly which parts of the first file
still describe the mine.

| File | What it is |
|---|---|
| `README.md` | this description |
| `vectors.json` | the first vectors, format `perp-mining-vectors-v1`, written by the reference model; byte for byte as first published (207,089 bytes, sha256 `9400c4cb…891fdadc`) |
| `tip-vectors.json` | the vectors for the commitment with tip terms, the proof check with a tip and a payee, the padded tree, the reward split, the default tip and the break-even count; format `prrp-tip-vectors-v1` |
| `test_modulus.json` | the throwaway test modulus and its two factors, copied unchanged from the research prototype (`docs/research/perp-expansion/core-time-mining/raw/prototype/fixtures/test_modulus.json`) |
| `perp_reference/` (repository root) | the reference model: `mining.py` (the constructions), `schedule.py` (budgets, the reward and its split, the default tip, the break-even count), `shortcut.py` (proofs from the factors), `vectors.py` (the first vector file), `tip_vectors.py` (the second), `__main__.py` (command line) |
| `tests/test_perp_mining_reference.py`, `tests/test_perp_tip_reference.py` | the checks |

## Status and limits

- **Nobody has reviewed any of this.** The field widths were proposed in the specification and reviewed by nobody.
  The bound on the primality test (below) is arithmetic that no cryptographer has reviewed.
- **The vectors use a test modulus whose factors are public.** They show that two implementations compute the same
  bytes. They validate nothing about the real modulus, about the setup assumption (that nobody knows the factors of
  the real modulus), or about the primality bound. One vector, `long-by-factors`, was made with the factors and says
  so; making it that way is exactly the shortcut the setup assumption says nobody has for the real modulus.
- The model is research code for producing and checking vectors. It is not a miner and not a contract, it does not
  run in constant time, and passing its tests authorizes no deployment, signing or use of capital.
- The research prototype (`docs/research/perp-expansion/core-time-mining/raw/prototype/`) is read for reference and
  not extended. Its hashes differ from the ones here (another domain value, eight blocks, no seed, no contract
  address, a 256-bit nonce, fixed test bases). What is unchanged, and is checked against it, is the arithmetic:
  canonical form, repeated squaring, the proof value, the final equation, and its fixed-base primality test as a
  second opinion on which candidates are prime.

## Running the model

From the repository root, with the tooling interpreter (`~/.local/share/papertrade-tooling/venv/bin/python`, which
has `pycryptodome` for Keccak-256 and `web3` for the tests):

    python -B -m perp_reference check          # rebuild in memory, compare with vectors.json byte for byte; exit 1 if different
    python -B -m perp_reference write          # rewrite vectors.json
    python -B -m perp_reference write --out F  # write somewhere else
    python -B -m unittest discover -s tests -p 'test_perp_mining_reference.py'

With no choice these act on `vectors.json`. `--vectors tip` selects `tip-vectors.json`, and `--vectors all` acts on
every vector file the model publishes (these two, the emission vectors of `docs/specs/prrp-emission-vectors/` and
the settlement vectors under `contracts/perp/test/fixtures/`):

    python -B -m perp_reference check --vectors tip
    python -B -m perp_reference write --vectors all            # one command regenerates every vector file
    python -B -m perp_reference write --vectors all --out DIR  # the same files under DIR, at their repository paths
    python -B -m perp_reference check --vectors all
    python -B -m unittest discover -s tests -p 'test_perp_tip_reference.py'

Each command prints one JSON object. The build has no clock and no randomness, so a second run gives the same
bytes; all files together take a few seconds.

## Conventions

"Hash" is Keccak-256 (the function behind the EVM's `keccak256`; the hash of the empty string is
`c5d246…85a470`), not SHA3-256. `‖` joins byte strings with nothing between them: no length prefix, no padding, no
separator. This is what Solidity's `abi.encodePacked` produces for the types in the last column, and the tests
rebuild every hash that way.

| Field | Width | Byte order | Solidity type |
|---|---|---|---|
| a label, such as `"PERP-seed"` | its ASCII bytes, no terminator, no length | as written | `string` |
| a whole number: chain number, epoch number `n`, `T`, a round counter `i`, a candidate prime `ℓ`, a block index, a tip in PRRP base units | 32 bytes | most significant byte first | `uint256` |
| the hint `j` | 2 bytes | most significant byte first | `uint16` |
| an address: the mining contract, a recipient `r`, a payee | 20 bytes | as the address is written | `address` |
| a hash: a seed, a digest, a block hash, a work fingerprint, a commitment, a root, a tree node, the modulus identifier | 32 bytes | as produced | `bytes32` |
| a value modulo `N`: `g`, `y`, `π`, `N` itself | exactly 256 bytes, zero bytes in front if needed | most significant byte first | `bytes` of length 256 |
| a one-byte field: record kind, tree prefix, last field of a primality hash | 1 byte, `0x00` or `0x01` | | `uint8` or `bytes1` |

The specification gives the hint's width and not its byte order. This description fixes most significant byte
first, like every other number; the vector `hint-above-255` (hint 276, bytes `0x01 0x14`) pins it.

`N` is the modulus, an odd 2,048-bit number (the model requires `2^2047 ≤ N < 2^2048`). `half` is `(N − 1) / 2`.
`x` and `N − x` are the same element; the **canonical form** of `x` is the smaller of `x mod N` and
`N − (x mod N)`, so a canonical value is at most `half`. The **modulus identifier** is `hash(N)` with `N` as its
256 bytes.

`chain` is the chain number and `mine` the mining contract's address. Both files were made for chain 31337 and a
made-up contract address `0xa1a2…b3b4`, with made-up block hashes: `vectors.json` states the two in the `mine` of
every proof, `tip-vectors.json` at its top level (`chain_id`, `contract`). A vector set for another chain number is
another file.

There are seven labels: `PERP-seed`, `PERP-base`, `PERP-commit`, `PERP-digest`, `PERP-prime`, `PERP-mr` and
`PRRP-tip`. They are protocol bytes, not a token name. `B` is the epoch budget of the first era in base units,
41,666,666,666,666,666,666,666 (one PRRP is `10^18` base units); it enters no hash and is the largest tip a proof
may carry.

## The constructions

Lengths in brackets are the bytes of the hash input.

### 1. Digest of an epoch

    initial digest(n) = hash("PERP-digest" ‖ chain ‖ mine ‖ n)                    [11 + 32 + 20 + 32 = 95]
    digest            = hash(digest ‖ kind ‖ value)                               [32 + 1 + 32 = 65]

`kind` is `0x00` for a direct commitment and `0x01` for a root; `value` is the 32-byte commitment or root. A record
is its epoch, kind and value together. Recording one that is already recorded under the same kind succeeds and
leaves the digest as it was. The same value under the other kind is a different record and extends the digest.
Vectors: `epochs[0].records` shows a first record, a root, a repeat (`digest_changed` false) and the first value
again under the other kind.

### 2. Seed

    seed(n) = hash("PERP-seed" ‖ chain ‖ mine ‖ n ‖ prevSeed ‖ prevDigest ‖ hash of the starting block of epoch n)
                                                            [9 + 32 + 20 + 32 + 32 + 32 + 32 = 189]

`prevSeed` and `prevDigest` are the seed and the frozen digest of the most recent earlier epoch that has a seed.
Before any epoch has a seed, `prevSeed` is 32 zero bytes and `prevDigest` is the initial digest with epoch number
0. A block hash of 32 zero bytes is refused. Vectors: `epochs[0]` (first seed) and `epochs[1]` (chained), each with
its `seed_hash_input`.

### 3. Base of a delay computation

    h        = hash("PERP-base" ‖ chain ‖ mine ‖ modulus identifier ‖ n ‖ seed(n) ‖ T ‖ r)
                                                            [9 + 32 + 20 + 32 + 32 + 32 + 32 + 20 = 209]
    block i  = hash(h ‖ i)   for i = 0 … 8, i as 32 bytes                         [32 + 32 = 64]
    wide     = block 0 ‖ block 1 ‖ … ‖ block 8, the 288 bytes read as one number, most significant byte first
    g        = canonical form of ((wide mod N)² mod N)

`g` equal to 0 or 1 is refused. No part of `g` comes from the caller. Vectors: `accepted[*].base` gives
`hash_input`, `h`, the nine `blocks`, `wide` (288 bytes), `reduced`, `squared` and `g`.

### 4. Result

`y` is `g` squared `T` times modulo `N`, in canonical form. Vectors: `accepted[*].result.y`.

### 5. Work fingerprint and commitment

    w = hash("PERP-commit" ‖ chain ‖ mine ‖ n ‖ r ‖ y)                             [11 + 32 + 20 + 32 + 20 + 256 = 371]
    c = hash("PRRP-tip" ‖ w ‖ tip ‖ payee)                                         [8 + 32 + 32 + 20 = 92]

`y` is its 256 canonical bytes. `w` is the **work fingerprint**; `c` is the **commitment**, the value a miner
records directly or as a leaf. `tip` is the relay tip in PRRP base units, 32 bytes, and `payee` the address that
receives it, 20 bytes. Every commitment has this form:

| The miner offers | `tip` | `payee` |
|---|---|---|
| nothing | 0 | the zero address |
| a tip to a named address | above zero | that address |
| a tip to whoever submits the proof | above zero | the zero address |

The fingerprint's bytes are those of the commitment as it was first published, so the vectors for `PERP-commit`
stay valid as vectors of `w`. What `vectors.json` calls a commitment is the work fingerprint: its
`accepted[*].commitment.hash_input` is the 371-byte input of `w` and its `accepted[*].commitment.c` is `w`. The
field names stay because the bytes of that file stay.

Any tip that fits 32 bytes gives a commitment, and anyone may record it; a proof with a tip above `B` is refused
(section 10), so such a commitment is never proven. A miner gives `c` to a relayer or an aggregator and never `w`,
`y` or the proof value before the commitment deadline: whoever holds `w` can record a second commitment over it
with other terms.

Vectors: `tip-vectors.json`, `proofs[*].fingerprint` (`hash_input`, `w`) and `proofs[*].commitment` (`hash_input`,
`c`) with `tip` and `payee`. Five of them wrap one fingerprint, the `c` of `sequential-direct` in `vectors.json`:
`no-tip`, `tip-with-payee`, `tip-for-whoever-submits`, `tip-of-B` and `tip-of-B-plus-1`.

### 6. Tree, position and path

    leaf       = hash(0x00 ‖ c)                                                    [1 + 32 = 33]
    inner node = hash(0x01 ‖ left ‖ right)                                         [1 + 32 + 32 = 65]

A proof under a root carries the leaf's **position**, a whole number, and its **path**, the sibling hashes from the
leaf upward. Start with the leaf. At level `k`, counting from zero at the leaf, with sibling `s`: if bit `k` of the
position is zero the held node is the left one, `node = hash(0x01 ‖ node ‖ s)`; otherwise it is the right one,
`node = hash(0x01 ‖ s ‖ node)`. The result must equal the recorded root. A path has 0 to 24 siblings and the
position must be below 2 to the power of the path's length, so a root that is one leaf has an empty path and
position zero.

The contract fixes how a path is read, not how a tree is built. Vectors, all over the same four commitments:

- `trees.built_by_position`: pairs joined in the order given; positions are 0, 1, 2, 3.
- `trees.built_by_size`: each pair joined smaller hash first. The root is different (`roots_differ`), and the
  positions are 1, 0, 2, 3: the position describes where the builder put the node, not the leaf's index.
- `trees.single_leaf`: a root that is one leaf, with `"path": []` and position 0.
- `accepted` holds complete proofs under each of the three roots.

These four values are work fingerprints (section 5). A tree does not care what its 32-byte leaves mean, so the
vectors stand as vectors of the tree and of the reading of a path.

How an aggregator fills a tree whose leaf count is not a power of two is its own business; the model's builder
for an aggregator's tree takes powers of two only.

**The padded tree of `recordLeaves`.** When a list of commitments is recorded in one call the contract builds the
tree itself, so here the construction is fixed:

    leaf i  = hash(0x00 ‖ commitments[i])            for i = 0 … count − 1
    row     = leaf 0, …, leaf count − 1, then 32 zero bytes as a node, repeated up to the next power of two
    level   = hash(0x01 ‖ left ‖ right) for neighbours left to right, until one node is left: the root

The position of commitment `i` is `i`, and its path has as many siblings as the tree has levels above the leaves.
A list holds from 1 to 2^24 commitments; a list of one has its leaf as the root and an empty path. The root is
recorded as any root is. The zero node is used as it is and is never the hash of a leaf, so it cannot be presented
as one: a path read from a padded place starts from `hash(0x00 ‖ c)` for whatever `c` is supplied, which is not 32
zero bytes, and reaches another root.

Vectors: `tip-vectors.json`, `leaves`, for lists of 1, 2, 3, 5 and 8 commitments (the first so many of the same
eight): `count`, `width` (the padded row), `commitments`, every level, the `root`, and for each commitment its
`index`, `position` and `path`. `padding` lists each padded place of the lists of 3 and 5 with the path to it and
the root a commitment of 32 zero bytes reaches from there, which is not the tree's. The refused proof
`at-the-padded-position` goes through the whole check.

### 7. Candidate prime

    ℓ = hash("PERP-prime" ‖ chain ‖ mine ‖ modulus identifier ‖ n ‖ seed(n) ‖ T ‖ r ‖ g ‖ y ‖ j)
                                        [10 + 32 + 20 + 32 + 32 + 32 + 32 + 20 + 256 + 256 + 2 = 724]

read as a 256-bit number, most significant byte first, and then with three bits forced to one: the top bit (value
`2^255`) and the two lowest bits (values 2 and 1). So `2^255 < ℓ < 2^256` and `ℓ mod 4 = 3`. `g` and `y` are 256
bytes each, `j` is 2 bytes. Vectors: `accepted[*].prime` gives `hint`, `hash_input`, `hash` (before the bits are
forced) and `candidate` (after).

### 8. Primality test

`R` rounds numbered 0 to `R − 1`. Because `ℓ mod 4 = 3`, `ℓ − 1 = 2d` with `d = (ℓ − 1) / 2` odd. For round `i`:

    U          = hash("PERP-mr" ‖ ℓ ‖ i ‖ 0x00) ‖ hash("PERP-mr" ‖ ℓ ‖ i ‖ 0x01)      [each 7 + 32 + 32 + 1 = 72]
                 the 64 bytes read as one 512-bit number, most significant byte first, never cut to 256 bits
    test value = 2 + (U mod (ℓ − 3))                      which lies in 2 … ℓ − 2
    the round passes when (test value)^d mod ℓ is 1 or ℓ − 1

`ℓ` and `i` are 32 bytes each. The hash whose last byte is `0x00` supplies the high 256 bits. The candidate is
accepted only if every round passes. Vectors: `accepted[0].primality.rounds` lists all 64 rounds of one prime
(`hash_last_byte_00`, `hash_last_byte_01`, `U`, `test_value`, and the power, which is 1 or `ℓ − 1`); the other
cases list rounds 0 and 63. Every listed `U` exceeds `2^256`, and in each of them cutting `U` to its low 256 bits
would give another test value.

**The bound is unreviewed arithmetic.** The specification withdrew the claim that a composite passes with
probability at most `4^(−R)` per attempt. What it states instead: if the hash behaves as a random function, the
chance that any composite is accepted in `Q` attempts is at most `min(1, Q × (1/4 + δ)^R)`, where, with `M = 2^512`,
`m = ℓ − 3` and `r = M mod m`, `δ = r × (m − r) / (m × M) ≤ m / (4 × M) < 2^(−258)`, and `Q` counts every candidate
an attacker can try (every hint, every recipient, every other input it can vary). With `R = 64` one attempt
succeeds with probability about `2^(−128)`, and `2^64` attempts use up about 64 of those 128 bits. This is arithmetic
by the specification's adversarial reviewer and interviewer. **No cryptographer has reviewed it**, nobody
constructed a composite that passes, and `R = 64` is provisional until the outside cryptographic review decides it.
The model's agreement with the prototype's fixed-base test on a few hundred candidates is a check that the two
programs agree, not evidence for the bound.

### 9. Proof value

The honest proof value is `g^⌊2^T / ℓ⌋ mod N`. If it is above `half`, the miner submits `N` minus it. When
`2^T < ℓ` the exponent is zero and the honest value is one; this happens only with very short computations
(`T ≤ 255`). Vectors: `accepted[*].proof` gives `raw` (before the canonical form) and `pi` (what is submitted);
`proof-above-half` has `raw` above `half` and `pi = N − raw`; `proof-value-one` has `T = 100` and `pi = 1`.

### 10. The check (proof steps 2 to 9)

The caller submits, for epoch `n` and recipient `r`: `y` and `π` as bytes, the hint `j`, the `tip` and the `payee`
of the commitment, and for a commitment under a root the root, the position and the path. In this order, refusing
on the first failure:

| Step | Check | Model's refusal name |
|---|---|---|
| 2 | `tip ≤ B` | `tip_above_maximum` |
| 2 | `y` is exactly 256 bytes | `result_length` |
| 2 | `π` is exactly 256 bytes | `proof_length` |
| 2 | `1 < y ≤ half` | `result_out_of_range` |
| 2 | `1 ≤ π ≤ half` | `proof_out_of_range` |
| 3 | compute `w` from `n`, `r` and `y`, and `c` from `w`, `tip` and `payee` | |
| 3 | direct: `c` is recorded as a direct commitment of epoch `n` | `commitment_not_recorded` |
| 3 | aggregated: the root is recorded as a root of epoch `n` | `root_not_recorded` |
| 3 | aggregated: path of at most 24, position below `2^length`, and the path leads from `c` to the root | `path_too_long`, `position_out_of_range`, `path_does_not_reach_root` |
| 4 | compute `g` (refused if 0 or 1) | `base_zero_or_one` |
| 5 | compute `ℓ` from the whole statement and `j`, `0 ≤ j ≤ 65535` | `hint_out_of_range` |
| 6 | `ℓ` passes `R` rounds | `candidate_not_prime` |
| 7 | `q = 2^T mod ℓ` | |
| 8 | `a = π^ℓ mod N`, `b = g^q mod N` | |
| 9 | `z = a × b mod N`; accept only if `z = y` or `z = N − y` | `equation_not_satisfied` |

The refusal names are the model's own; the contract's refusal codes are for the contract tickets to set. Step 1
(the proof window, one verified claim per recipient) and step 10 (the stored claim with its tip and the address to
pay, the count, the event) are contract state and are not modelled, and neither are windows, void epochs or
batches. The address to pay depends on who sends the proof and is not modelled either: it is `payee` when that is
not the zero address, otherwise the sender when the tip is above zero, otherwise the zero address. In the contract steps 7
and 8 use the built-in modular-exponentiation operation, and each call of step 8 must succeed and return exactly
256 bytes; the model uses Python's whole-number arithmetic. Vectors: `accepted[*].check` gives `q` (32 bytes),
`a`, `b` and `z` (256 bytes each) and which of `y` and `N − y` the last equals (both occur).

The tip and the payee enter step 3 and nothing after it: `g`, `ℓ` and the final equation do not depend on them. A
proof resubmitted with other terms therefore fails at step 3 and nowhere else, because no commitment with those
terms is on record. Vectors: `tip-vectors.json`, `proofs`, each with what was recorded, the membership and
`accepted`. The proofs of `vectors.json` were checked when step 3 looked for `w` itself; the model keeps that check
under the name `check_proof_before_tip_terms` so that the file is still built and replayed, and no mine performs
it.

### 11. The reward and its split at collection

    R            = floor(budget(n) / count(n))
    paid         = min(tip, R)
    to recipient = R − paid
    to payee     = paid

`budget(n)` is the stored budget of the epoch and `count(n)` its number of verified claims, at least one. The two
amounts sum to `R` exactly; each is created only when above zero. A tip above the reward gives the whole reward to
the address to pay and nothing to the recipient. When the division gives zero nothing is created. Vectors:
`tip-vectors.json`, `rewards`, with `budget`, `count`, `tip`, `reward`, `to_recipient` and `to_payee`: a tip below
the reward, equal to it, one below it and above it, no tip, 1, 3, 7, 1,000 and 2,500 claims, the second era and a
reward of zero. Budgets, eras and the uncreated remainder are in `docs/specs/prrp-emission-vectors/`.

### 12. The two figures a client shows with a tip

    default largest tip = floor(budget(n) / (2 × max(1,000, m)))
    break-even count    = floor(budget(n) / (tip + 1)) + 1          for a tip above zero

`m` is the largest count of verified claims in any of the last 24 final epochs, zero when there is none. The one
division is made on base units and rounds down. The break-even count is the smallest count of verified claims at
which the recipient receives nothing; a tip of zero has no break-even count. Neither figure is computed by a
contract. Vectors: `tip-vectors.json`, `default_tips` (no history, a largest count of 999, 1,000, 1,001 and 5,000,
the second era, and the seventy-sixth era, whose budget is one base unit and whose default tip is zero) and
`break_even` (the count for each of those tips and for tips of one base unit, of the whole reward at 1,000 claims
and of `B`; `count` is `null` for a tip of zero). Each row gives the recipient's share at the count, which is zero,
and at one claim fewer, which is above zero. The row for a tip of `B` has a count of 1 and `null` in place of the
second figure: there is no smaller count of verified claims.

## What the vector files hold

### `vectors.json`, as first published

It was written when the recorded value was the work fingerprint. Its bytes are unchanged and the first vector
command still rebuilds them. Read today:

| Part | What it is now |
|---|---|
| `epochs` (seeds, digests, the rules for records) | unchanged rules; the recorded values of epoch 2 are work fingerprints and roots over them, standing in for commitments |
| `accepted[*].base`, `result`, `prime`, `primality`, `proof`, `check` | unchanged: none of them depends on the tip terms |
| `accepted[*].commitment` | the work fingerprint `w` and its 371-byte input |
| `trees`, `accepted[*].membership` | the tree and the reading of a path, over work fingerprints |
| `accepted`, `refused` as verdicts | the verdicts of the check when step 3 looked for `w`. A mine that expects `c` looks for another value at step 3, so these are not verdicts of the mine as it now is; `tip-vectors.json` has those |

Top level: `format`, `warning`, `modulus` (`N`, `modulus_identifier`, `half`), `epochs`, `trees`,
`accepted` and `refused`. Every `0x` string is bytes at the width given above. `T` is a decimal string because one
vector's `T` is near `2^255`. Chain number, `R`, epoch, hint, position and round are JSON numbers.

Accepted (each is a complete valid proof, with `mine`, `epoch`, `seed`, `recipient` and every intermediate value):

| Name | T | What it shows |
|---|---|---|
| `sequential-direct` | 1000 | squarings done one by one, direct commitment, all 64 rounds listed |
| `proof-above-half` | 1000 | honest proof value above `half`, replaced by its canonical form |
| `under-root-by-position-leaf-*`, `under-root-by-size-leaf-*` | 1000 | the same proofs under the two differently built roots |
| `under-single-leaf-root` | 1000 | empty path, position zero |
| `proof-value-one` | 100 | honest proof value of one |
| `hint-above-255` | 1000 | a hint that needs both bytes |
| `long-by-factors` | 2^30 | made with the factors of the test modulus, not by squaring |
| `short-300` | 300 | the proof the shorter-for-longer refusals reuse |

Refused (each lists `recorded`, what the forger was allowed to record first, and the model's reason):

| Name | What it sends | Reason |
|---|---|---|
| `zero-result-and-proof` | `y = 0`, `π = 0`: the prototype's first break, `0 = 0^ℓ × g^q` with no work | `result_out_of_range` |
| `zero-proof` | an honest `y` with `π = 0` | `proof_out_of_range` |
| `result-one` | `y = 1`, `π = 1` | `result_out_of_range` |
| `result-not-canonical`, `proof-not-canonical` | `N − y`; the raw proof value above `half` | `result_out_of_range`, `proof_out_of_range` |
| `result-255-bytes`, `proof-257-bytes` | wrong lengths | `result_length`, `proof_length` |
| `commitment-not-recorded`, `root-recorded-as-direct`, `wrong-position` | membership failures | `commitment_not_recorded`, `root_not_recorded`, `path_does_not_reach_root` |
| `composite-hint`, `another-prime` | an honest proof with another hint | `candidate_not_prime`, `equation_not_satisfied` |
| `another-recipient` | an honest result and proof for a recipient that did not compute them | `equation_not_satisfied` |
| `shorter-for-longer-*` | the valid proof for `T = 300` where the mine's `T` is 301, 600 or `300 + ℓ − 1` | `candidate_not_prime` with the short proof's hint, `equation_not_satisfied` with a hint that passes |

The prototype's second break was that its entry point took the length of the computation from the caller, so a
claim after one squaring was accepted. Here `T` is a fixed value of the mine and is hashed into both the base and
the prime. `T = 300 + ℓ − 1` is the published attack's choice: it gives the same power of two modulo the short
proof's prime, and it would pass a check whose prime did not depend on `T`.

### `tip-vectors.json`

Top level: `format`, `warning`, `chain_id`, `contract`, `mine` (`chain_id`, `contract`, `T`, `R`, `B`),
`modulus_identifier`, `epoch`, `seed`, `first_file` (the name, format and sha256 of `vectors.json`, from which the
chain, the contract, the seed and the first proof are taken), `proofs`, `leaves`, `rewards`, `default_tips` and
`break_even`. `T`, `B` and every amount of PRRP are decimal strings of base units; a break-even count is a decimal
string or `null`.

Each entry of `proofs` is one submission: `recipient`, `y`, `pi`, `hint`, `tip`, `payee`, the `fingerprint`, the
`commitment`, what was `recorded` first, the `membership` and `accepted`, with `refused` giving the model's reason.

| Name | What it sends | Verdict |
|---|---|---|
| `no-tip` | a tip of zero and the zero address | accepted |
| `tip-with-payee` | 20 PRRP for a named payee | accepted |
| `tip-for-whoever-submits` | 20 PRRP with the zero address | accepted |
| `tip-of-B` | the largest tip | accepted |
| `tip-of-B-plus-1` | one base unit more, its commitment recorded | `tip_above_maximum` |
| `under-leaves-root-of-*` | commitments 2 of 3, 4 of 5 and 7 of 8 under the roots of `leaves` | accepted |
| `another-payee`, `another-tip` | the proof of `tip-with-payee` with other terms | `commitment_not_recorded` |
| `fingerprint-recorded-without-terms` | `w` recorded as if it were the commitment, as a miner built before the tip terms would | `commitment_not_recorded` |
| `at-the-padded-position` | commitment 2 of 3 presented at position 3 | `path_does_not_reach_root` |

## Points a reviewer should look at first

1. The hint's byte order is fixed here, not in the specification (see Conventions).
2. A work fingerprint is computed only for a canonical `y` in range; the model refuses to compute one otherwise,
   so the fingerprint of zero in `zero-result-and-proof` is written out by hand in the builder.
3. The model accepts any passing hint, not only the smallest; a miner may submit whichever it finds first.
4. Nothing here bounds `T` or `R` beyond 32 bytes; the approved configuration does that in the contract.
5. Every value above was produced by one program and checked against a second encoder (`abi.encodePacked` through
   web3) and the prototype's arithmetic. Both checks were written by the same author as the model. An independent
   implementation reproducing `vectors.json` and `tip-vectors.json` is the check that has not been done.
6. The specification puts `tip ≤ B` first in step 2 and the model tests it before the lengths; the order among the
   checks of one step changes only which refusal a doubly wrong submission gets.
7. The break-even count of a tip of `B` is 1, so "one claim fewer" does not exist for it; the vector carries `null`
   there and says why.
8. `tip-vectors.json` takes its chain number, contract address, seed and first proof from `vectors.json`. A vector
   set for another chain number needs both builders to take the chain and the contract as inputs, which they do
   not yet.
