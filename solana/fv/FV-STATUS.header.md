# FV-STATUS: Kani proofs for the Coremine claim-gas change

Branch `crypto/claim-gas-kani-20261027`, based on `crypto/claim-gas-20261027` @ `fc02629`.
Ordered by G via rsociety 2026-10-27 11:11 AM ET. **Mainnet gate; does not block the devnet upgrade.**
Nothing in this directory is built into the program or its `.so`. The crate is standalone
(`solana/fv`, no dependencies, not a workspace member) and does not touch the devnet deploy branch.

## How to run

```sh
# off r only (r is control plane): a non-mining miner, niced. Used: miner-06.
cargo install --locked kani-verifier && cargo kani setup      # user-owned dir, Kani 0.68.0 / CBMC 6.11.0
cd solana/fv && python3 check-drift.py                        # models still mirror production?
./run-kani.sh 900 3                                           # every harness, 900 s timeout each, 3 in parallel, nice 19
cargo test --test vesting_differential -- --nocapture         # Bend differential, r3 rule (71/77)
cargo test --features mainnet-vesting --test vesting_differential -- --nocapture   # vesting rule (77/77)
```

## Method and trust base (read this before trusting a green row)

Kani is a bounded model checker over Rust, so the program's Anchor and `crypto-bigint` code is not
compiled into the proofs. Each proof runs on a **model** in `src/*_model.rs`, `src/vesting.rs`, written
to mirror one production function (`// MIRRORS file::fn`). `check-drift.py` hashes the normalised
production source of every mirrored item into `PROD-HASHES.txt` and fails when one changes, so a stale
model cannot silently stay green. What is abstracted:

* **Big integers.** `U2048`/`U256` Montgomery arithmetic is out of scope (crypto-bigint's correctness is
  assumed). The interleaved chain is proved on **exponent vectors**: an element `(a, b)` stands for
  `pi^a * g^b`, multiplication adds, squaring doubles. `(a, b) -> pi^a g^b mod N` is a monoid
  homomorphism for every modulus, so the result holds **for all N** without the solver reasoning about
  multiplication or division (a symbolic-modulus numeric version did not finish: a 7-bit symbolic N
  timed out at 250 s on a 4-multiplication identity). Small concrete-modulus numeric harnesses
  (N = 9, 15) are kept as a cross-check of the model itself.
* **Miller-Rabin and `2^T mod l`** are an oracle; only their round ranges and call order are checked.
* **PDA derivation** is an injective packing of (currency, recipient, helper, bump): assumes no SHA-256
  PDA collisions between different seed tuples. Off-curve failure only rejects more, so it is ignored.
* **Helper accounts in the rejection proofs hold ARBITRARY field values** (stronger than reality, where
  only `register_helper` writes them).
* `consumed_handoff` (PDA tips) and the Ed25519 precompile check are booleans; PDA-recipient handoff
  correctness is not covered.
* The 256-bit production width is not representable in the solver for the arithmetic proofs. The
  arithmetic is proved at 8, 32, 64 and (inductive step) 128 exponent bits; the production **phase
  machine** is proved with the exact production constants (64 rounds, 3 per step, 256 bits, 8 per
  step, work at most 256, STEPS = 56).
* A per-position loop of 256 iterations is replaced, in the production-constant harnesses only, by an
  endpoint check justified by `bit_index_fails_exactly_at_or_past_the_width` (monotone). The loop is
  exercised in the exponent-vector and small-modulus harnesses.
