# Mining vectors for chain number 99801

The two vector files of the directory above, built again for a mine on chain number **99801**, the Elysium
test network (`docs/specs/prrp/decentralized-operation.md`, section 10.4, step 7).

The chain number is hashed into every seed, digest, base, work fingerprint and candidate prime
(`docs/specs/prrp/token-and-mining.md`, section 2). A miner or a contract meant for chain 99801 therefore
cannot be checked against the first files, which are for chain number 31337.

| File | Format | What it is |
|---|---|---|
| `vectors.json` | `perp-mining-vectors-v1` | The mining constructions: two epochs with their seeds and digests, the trees, eleven accepted proofs with every intermediate value, nineteen refused inputs |
| `tip-vectors.json` | `prrp-tip-vectors-v1` | The commitment with tip terms for twelve submissions, the padded trees of 1, 2, 3, 5 and 8 commitments, the reward split, the default tip and the break-even count |

The formats are unchanged and are described in `../README.md`; read that file for what each field means.
Both files state the chain number and the contract address they were made for.

## What is the same as the first files and what is not

- **The same inputs:** the artificial contract address `0xa1a2…b3b4`, the test modulus, the two
  starting-block hashes, the tips and payees, and the rule that chooses the recipients.
- **Different wherever 99801 is hashed:** every seed, digest, base, result, work fingerprint, commitment,
  candidate prime, proof value, tree and root.
- **Different recipients in places.** The rule that chooses recipients looks at the proof values, which
  follow the chain number, so it settles on other recipients here than for chain number 31337, and a proof
  "under the root" may be for another leaf.
- **Identical:** the reward rows, the default tips and the break-even counts of `tip-vectors.json`, which
  no chain number enters.
- The field `specification` of `vectors.json` still names the superseded first specification, as in the
  first file: it is part of the format. The specification is `docs/specs/prrp.md` with its annexes.

## Commands

From the repository root; `$PY` is `~/.local/share/papertrade-tooling/venv/bin/python`.

    $PY -B -m coremine.configurations.prrp check --vectors mining-99801     # this directory's vectors.json reproduces
    $PY -B -m coremine.configurations.prrp check --vectors tip-99801     # and its tip-vectors.json
    $PY -B -m coremine.configurations.prrp write --vectors all     # every vector file of the model, these two included
    $PY -B -m unittest discover -s tests -p 'test_perp_chain_vectors.py'        # a second computation, apart from the model
    $PY -B -m unittest discover -s tests -p 'test_perp_miner_chain_99801.py'    # the reference miner against the set

The second test file computes the seeds, bases, fingerprints, candidate primes and commitments from the
layouts of the specification with another implementation of the hash function, and evaluates the proof
equation of every accepted proof with its own arithmetic. The third runs the C miner on every vector that
is a computation; with `PERP_MINER_LONG=1` it also squares 2^30 times for the vector that the model made
with the factors of the test modulus, which takes about twenty minutes on one core.

## What this is not

- **Nothing here was read from Elysium or sent to it.** 99801 is a number put into a hash.
- The modulus is the research prototype's throwaway test modulus, whose factors are public
  (`../test_modulus.json`). A vector made on it checks that two implementations compute the same bytes. It
  says nothing about the real modulus, the setup assumption or the primality bound.
- The contract address is artificial: no mine exists at it on any chain.
- A matching miner is not a deployment and authorizes none.
