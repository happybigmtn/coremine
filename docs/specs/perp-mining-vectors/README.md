# PERP mining: byte-level description and test vectors

This directory describes, byte by byte, every value the PERP mining contract computes, and publishes test vectors
for each of them. It restates `docs/specs/perp-exchange.md` (version 2), Implementation Decisions 2, at the level a
second builder needs. Where this file and the specification differ, the specification wins and this file has a bug.

| File | What it is |
|---|---|
| `README.md` | this description |
| `vectors.json` | the vectors, format `perp-mining-vectors-v1`, written by the reference model |
| `test_modulus.json` | the throwaway test modulus and its two factors, copied unchanged from the research prototype (`docs/research/perp-expansion/core-time-mining/raw/prototype/fixtures/test_modulus.json`) |
| `perp_reference/` (repository root) | the reference model: `mining.py` (the constructions), `shortcut.py` (proofs from the factors), `vectors.py` (the vector file), `__main__.py` (command line) |
| `tests/test_perp_mining_reference.py` | the checks |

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

Each command prints one JSON object. The build has no clock and no randomness and takes under a second.

## Conventions

"Hash" is Keccak-256 (the function behind the EVM's `keccak256`; the hash of the empty string is
`c5d246…85a470`), not SHA3-256. `‖` joins byte strings with nothing between them: no length prefix, no padding, no
separator. This is what Solidity's `abi.encodePacked` produces for the types in the last column, and the tests
rebuild every hash that way.

| Field | Width | Byte order | Solidity type |
|---|---|---|---|
| a label, such as `"PERP-seed"` | its ASCII bytes, no terminator, no length | as written | `string` |
| a whole number: chain number, epoch number `n`, `T`, a round counter `i`, a candidate prime `ℓ`, a block index | 32 bytes | most significant byte first | `uint256` |
| the hint `j` | 2 bytes | most significant byte first | `uint16` |
| an address: the mining contract, a recipient `r` | 20 bytes | as the address is written | `address` |
| a hash: a seed, a digest, a block hash, a commitment, a root, a tree node, the modulus identifier | 32 bytes | as produced | `bytes32` |
| a value modulo `N`: `g`, `y`, `π`, `N` itself | exactly 256 bytes, zero bytes in front if needed | most significant byte first | `bytes` of length 256 |
| a one-byte field: record kind, tree prefix, last field of a primality hash | 1 byte, `0x00` or `0x01` | | `uint8` or `bytes1` |

The specification gives the hint's width and not its byte order. This description fixes most significant byte
first, like every other number; the vector `hint-above-255` (hint 276, bytes `0x01 0x14`) pins it.

`N` is the modulus, an odd 2,048-bit number (the model requires `2^2047 ≤ N < 2^2048`). `half` is `(N − 1) / 2`.
`x` and `N − x` are the same element; the **canonical form** of `x` is the smaller of `x mod N` and
`N − (x mod N)`, so a canonical value is at most `half`. The **modulus identifier** is `hash(N)` with `N` as its
256 bytes.

`chain` is the chain number and `mine` the mining contract's address. The vectors use chain 31337, a made-up
contract address `0xa1a2…b3b4` and made-up block hashes.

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

### 5. Commitment

    c = hash("PERP-commit" ‖ chain ‖ mine ‖ n ‖ r ‖ y)                             [11 + 32 + 20 + 32 + 20 + 256 = 371]

`y` is its 256 canonical bytes. Vectors: `accepted[*].commitment`.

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

How an aggregator fills a tree whose leaf count is not a power of two is its own business; the model's builder
takes powers of two only.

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

The caller submits, for epoch `n` and recipient `r`: `y` and `π` as bytes, the hint `j`, and for an aggregated
commitment the root, the position and the path. In this order, refusing on the first failure:

| Step | Check | Model's refusal name |
|---|---|---|
| 2 | `y` is exactly 256 bytes | `result_length` |
| 2 | `π` is exactly 256 bytes | `proof_length` |
| 2 | `1 < y ≤ half` | `result_out_of_range` |
| 2 | `1 ≤ π ≤ half` | `proof_out_of_range` |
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
(the proof window, one verified claim per recipient) and step 10 (the mark, the count, the event) are contract
state and are not modelled, and neither are windows, void epochs, batches or collection. In the contract steps 7
and 8 use the built-in modular-exponentiation operation, and each call of step 8 must succeed and return exactly
256 bytes; the model uses Python's whole-number arithmetic. Vectors: `accepted[*].check` gives `q` (32 bytes),
`a`, `b` and `z` (256 bytes each) and which of `y` and `N − y` the last equals (both occur).

## What the vector file holds

`vectors.json` top level: `format`, `warning`, `modulus` (`N`, `modulus_identifier`, `half`), `epochs`, `trees`,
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

## Points a reviewer should look at first

1. The hint's byte order is fixed here, not in the specification (see Conventions).
2. A commitment is computed only for a canonical `y` in range; the model refuses to compute one otherwise, so the
   commitment to zero in `zero-result-and-proof` is written out by hand in the builder.
3. The model accepts any passing hint, not only the smallest; a miner may submit whichever it finds first.
4. Nothing here bounds `T` or `R` beyond 32 bytes; the approved configuration does that in the contract.
5. Every value above was produced by one program and checked against a second encoder (`abi.encodePacked` through
   web3) and the prototype's arithmetic. Both checks were written by the same author as the model. An independent
   implementation reproducing `vectors.json` is the check that has not been done.
