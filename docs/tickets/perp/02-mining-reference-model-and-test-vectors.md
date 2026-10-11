# 02: Reference model and published test vectors for every mining construction

> Changed by the revised design (owner statement 28; `docs/specs/prrp/decentralized-operation.md`, section 14): a commitment now wraps the work fingerprint with a relay tip and a payee, so `perp_reference/mining.py`, `perp_reference/vectors.py` and the vectors under `docs/specs/perp-mining-vectors/` gain that encoding and the padded tree. Follow-up: ticket 182.

> Note added on 2026-10-10 with the update for PRRP: the specification now halves the epoch budget by era and adds an airdrop tree. What this ticket published stays as it is; ticket 95 adds the era, ceiling, reward and airdrop vectors beside it.

**What to build:** A reviewer or a second builder gets a written, byte-level description of each construction the mining contract computes, and a file of test vectors produced by a small reference model: the seed, the base and its nine blocks, the commitment, the tree with its leaf and inner-node prefixes and its position rule, the commitment digest, the candidate prime with its forced bits, the two-hash test values of the primality test, and complete valid proofs for short delay computations on the test modulus. The research prototype in the core-time mining research directory is research scaffolding and is read for reference, not extended.

**Blocked by:** None (can start immediately)

**Status:** done

**Test seam:** A Python reference model run from the command line, checked against the research prototype's own model where the construction is unchanged.

## Acceptance criteria

- [x] Running the model regenerates the vector file byte for byte.
- [x] The vectors include: a tree in which ordering each pair by position and ordering it by size give different roots; a single-leaf root with an empty path; a primality test value whose 512-bit number exceeds 2^256; an honest proof value of one for a very short computation; a proof value above half the modulus replaced by its canonical form.
- [x] The model refuses the inputs the prototype study records as its first breaks: a result and proof of zero, and a proof for a shorter computation presented for a longer one.
- [x] The written description states every field width and byte order used in a hash, and says that the primality bound is arithmetic no cryptographer has reviewed.

**Spec sections:** `docs/specs/perp-exchange.md` (version 2): Implementation Decisions 2 (Hash and encodings; the base of a delay computation; Commitment and the tree; Proof steps 1 to 10; the primality check's security budget); user stories 121 and 125; Testing Decisions (what makes a good test here).

**Out of scope:** Any contract. Any claim about the real modulus. Combining many proofs into one shared proof value.

**Stops at:** The model uses the test modulus with known factors only as a shortcut for producing vectors; nothing it produces is described as validating the setup assumption. Local chains and read-only calls only, unless this ticket says otherwise above. No transaction is sent on the HyperEVM test network (chain 998) and no real private key is loaded without the owner's own instruction; nothing here touches HyperEVM mainnet (chain 999). Existing contracts, tests, profiles and recorded results stay unchanged. Completing this ticket records implemented behaviour; it is not readiness to deploy and authorizes no signing or use of capital.

## Evidence (2026-10-10, branch `ticket/perp-02`)

What was built: the reference model `perp_reference/` (`mining.py`, `shortcut.py`, `vectors.py`, `__main__.py`), the written description `docs/specs/perp-mining-vectors/README.md`, the vector file `docs/specs/perp-mining-vectors/vectors.json` (format `perp-mining-vectors-v1`, 207,089 bytes, sha256 `9400c4cbd5c57c1fbac830c92fb625f25e17cf48b49b31b1a427da2f891fdadc`), a copy of the prototype's test modulus beside it (sha256 `0f8b512c…826e024`, the same as the prototype's fixture), and `tests/test_perp_mining_reference.py`. No existing file other than this ticket was changed. Commands are run from the repository root with `PY=~/.local/share/papertrade-tooling/venv/bin/python`.

| Criterion | Command | Result |
|---|---|---|
| 1. Regenerates byte for byte | `$PY -B -m perp_reference check` | `"matches": true`, exit 0; tests `test_running_the_model_regenerates_the_file_byte_for_byte` and `test_check_command_passes_on_the_published_file_and_fails_on_a_changed_one` |
| 2. The five named vectors | `$PY -B -m unittest discover -s tests -p 'test_perp_mining_reference.py'` | `Ran 55 tests … OK`; `test_tree_ordered_by_position_and_by_size_give_different_roots`, `test_single_leaf_root_has_an_empty_path`, `test_primality_vectors_use_a_512_bit_number_that_exceeds_2_to_256`, `test_proof_value_is_one_for_a_very_short_computation`, `test_proof_value_above_half_the_modulus_is_published_in_canonical_form` |
| 3. Refuses the prototype's first breaks | same run | `test_checker_refuses_a_result_and_proof_of_zero`, `test_checker_refuses_a_proof_for_a_shorter_computation_presented_for_a_longer_one`, `test_model_refuses_every_listed_input_for_the_listed_reason` (19 refused inputs in the file) |
| 4. Widths, byte orders, unreviewed bound | same run | `DescriptionTests` (4 tests) read `README.md` for the width and byte order of every field kind, the length of every hash input and the two statements that no cryptographer has reviewed the bound |

How the expected values are independent of the model: every hash is rebuilt in the tests with web3's packed encoder from Solidity types; evaluation, the proof value, the final equation and which candidates are prime are compared with the research prototype's `prover/vdf.py`. Twelve one-line changes to `mining.py` (hint byte order, the 512-bit number cut to 256 bits, the position bit, zero allowed for the result or the proof, eight blocks, `T` left out of the prime, no canonical form, one forced low bit, swapped tree prefixes, repeats extending the digest, kinds sharing one set) each made the suite fail.

Limits of this evidence: the model, the second encoder check and the description have one author; no independent implementation has reproduced the file. The vectors use the test modulus, whose factors are public, and validate nothing about the real modulus, the setup assumption or the primality bound, which remains arithmetic no cryptographer has reviewed. The byte order of the two-byte hint is not stated in the specification; the description fixes most significant byte first and the vector `hint-above-255` pins it.

## Evidence (2026-10-10, merge into `integration/papertrade-agent`)

Merge commit `de93ede` (branch `ticket/perp-02` at `2f3b79a` into `205bdbf`, no conflicts). The merge adds nine files and changes only this ticket. Re-run by the merger on the merged tree, from the repository root:

- `$PY -B -m perp_reference check`: `"bytes": 207089, "sha256": "9400c4cb…891fdadc", "matches": true`, exit 0.
- `$PY -B -m unittest discover -s tests -p 'test_perp_mining_reference.py' -v`: `Ran 55 tests in 3.448s`, `OK`.
- `$PY -B -m unittest discover -s tests -p 'test_perp_*.py'`: `Ran 79 tests in 4.795s`, `OK`.
- Read directly from `vectors.json`: the two four-leaf roots differ; the single-leaf proof has `"path": []` and position 0; all 84 listed primality rounds have `U` above 2^256; `proof-value-one` has `T` 100 and `pi` 1; `proof-above-half` has `raw` above half and `pi = N − raw`; `zero-result-and-proof` is refused with `result_out_of_range` and the six `shorter-for-longer-*` inputs with `candidate_not_prime` or `equation_not_satisfied`.
- The three copies of the test modulus have the same sha256 (`0f8b512c…826e024`). The model imports only the standard library and pycryptodome's Keccak; nothing in it opens a network connection or loads a key.
