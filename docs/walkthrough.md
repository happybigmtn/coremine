# A walkthrough of the Coremine repository

This is a guided tour of the whole repository for a reader who is new to the code. It starts
from first principles and builds up one idea at a time. Each part says why the idea is needed,
works a small example with real numbers, points to the files and functions that implement it,
and ends with **What could go wrong** and the tests that guard against it.

Every number in the worked examples was computed while writing this document (Appendix A shows
how to redo the arithmetic). File and function names were checked against `main` at `4dc4155`.

## Contents

0. [The map: what lives where](#0-the-map-what-lives-where)
1. [The problem: a coin paid for with time](#1-the-problem-a-coin-paid-for-with-time)
2. [Repeated squaring in an RSA group](#2-repeated-squaring-in-an-rsa-group)
3. [Wesolowski proofs: checking the work without redoing it](#3-wesolowski-proofs-checking-the-work-without-redoing-it)
4. [Binding the work to a recipient and an epoch](#4-binding-the-work-to-a-recipient-and-an-epoch)
5. [Epochs, seeds and commit-reveal](#5-epochs-seeds-and-commit-reveal)
6. [Emission: halving eras and the equal split](#6-emission-halving-eras-and-the-equal-split)
7. [The Gate and its two ceilings](#7-the-gate-and-its-two-ceilings)
8. [The Solana mining program and its multi-transaction verifier](#8-the-solana-mining-program-and-its-multi-transaction-verifier)
9. [The native miner in C](#9-the-native-miner-in-c)
10. [The TypeScript client and the worker](#10-the-typescript-client-and-the-worker)
11. [The game kit](#11-the-game-kit)
12. [The EVM side: CoreMine and CoreToken](#12-the-evm-side-coremine-and-coretoken)
13. [The Python services](#13-the-python-services)
14. [Tips, roots and program recipients](#14-tips-roots-and-program-recipients)
15. [The r3 coin: release v1.1.0-devnet](#15-the-r3-coin-release-v110-devnet)
16. [Trust, and what stands between devnet and mainnet](#16-trust-and-what-stands-between-devnet-and-mainnet)
- [Appendix A: redo the arithmetic](#appendix-a-redo-the-arithmetic)
- [Appendix B: where to read next](#appendix-b-where-to-read-next)

---

## 0. The map: what lives where

Coremine is a kit for launching a coin whose supply is created only by *sequential work*. The
same coin design runs on two chain families: EVM and Solana. Each deployment is its own
currency with its own supply. The casino games' coin, **CORE**, is one such currency (r3 on
devnet, Part 15).

| Directory | What it is | Language |
| --- | --- | --- |
| `solana/programs/solana/` | The **Mine**: the Solana mining program (epochs, commitments, the proof verifier, claims, collection) | Rust, Anchor 2.0.0-rc.2 |
| `solana/programs/token-gate/` | The **Gate**: the program that owns the mint authority and enforces supply ceilings | Rust |
| `solana/client/` | The TypeScript client, the mining worker (`worker.ts`) and the game kit (`game-kit.ts`) | TypeScript, Solana Kit |
| `solana/tests/`, `solana/programs/solana/tests/` | TypeScript tests, and Rust tests that run the real programs in LiteSVM | |
| `solana/configs/`, `solana/deployments/` | Currency profiles (for example `devnet-rehearsal.json`) and the published devnet addresses and worker pins | JSON |
| `solana/tools/` | Deployment, rehearsal, smoke-test, reconcile and coin-check scripts | TS, shell |
| `perp_miner/src/miner.c` | The **native miner**: the sequential squaring and the proof builder | C with GMP |
| `perp_miner/*.py` | The EVM mining worker (`keep_mining.py`) and its helpers | Python |
| `contracts/perp/src/core/` | The EVM contracts `CoreMine.sol` and `CoreToken.sol` | Solidity 0.8.30 |
| `coremine/` | Python: build an EVM coin, run a local demo, publish vectors, and an independent Solana proof maker | Python |
| `perp_reference/` | A plain-Python reference model of every mining construction | Python |
| `perp_services/` | Chain settings, endpoint comparison, the transaction sender and the aggregator | Python |
| `tests/` | The Python test suite | Python |
| `docs/` | Design notes, reviews, ADRs, release notes | Markdown |

Short paths below are relative: `instructions/native.rs`, `verifier.rs`, `lifecycle.rs` and
`emission.rs` live in `solana/programs/solana/src/`, and `token-gate/src/…` lives in
`solana/programs/`.

The words used below come from `GLOSSARY.md` and the code: a **currency** is one deployed coin;
an **epoch** is one round of mining; a **recipient** is who gets an epoch's reward; a
**claim** is one recipient's verified proof in one epoch.

---

## 1. The problem: a coin paid for with time

**The goal.** Create a coin whose new supply goes to people who did some costly work, without
any company deciding who gets what.

**Why not hashing, as in Bitcoin?** Hash-based proof of work is a lottery. Every hash is an
independent ticket, so a miner with a thousand machines wins a thousand times as often, and a
small miner sees huge variance in payouts. The work can be split across as many machines as
you like.

**Sequential work** is different: it is a computation where each step needs the result of the
previous one. A thousand machines cannot do one chain of steps faster than one machine can,
because step 2 cannot start before step 1 is finished. The time a chain takes is set by how
fast one core can do one step.

Coremine's idea, in one sentence (`README.md`): each epoch has a public seed; a miner squares a
number derived from that seed `T` times modulo a 2048-bit RSA modulus, records a commitment
before a deadline, then proves the result on chain; after the proof deadline every verified
claim gets an **equal share** of the epoch's budget. There is no race to be first and no
lottery.

Three questions follow, and the next parts answer them in order:

1. What computation is sequential and still cheap to *check*? (Parts 2 and 3.)
2. How do we stop people from copying each other's work, or doing it early? (Parts 4 and 5.)
3. How much coin is created, and who enforces the limit? (Parts 6 and 7.)

### What could go wrong

- **Sequential does not mean one claim per person.** Someone with `k` cores can run `k` chains
  for `k` recipients. A core faster than the target speed can run several chains one after
  another inside one window. The independent review (`docs/reviews/2026-10-21-independent-review.md`
  §5(c)) is blunt: rewards scale with the number of parallel squaring pipelines. Coremine is
  "throughput proof of work, quantised in units of T", not one person, one vote.
- **Tests:** this is an economic property, not a bug, so no test can guard it. The parameters
  that shape it (`T` and the windows) are fixed per currency and recorded in
  `solana/configs/*.json` and `configurations/*.json`.

---

## 2. Repeated squaring in an RSA group

### The idea

Take a big number `N` that is the product of two secret primes, `N = p · q`. Take a starting
number `g`. Square it, reduce modulo `N`, and repeat `T` times:

```
x0 = g,  x1 = g² mod N,  x2 = x1² mod N,  ...,  xT = g^(2^T) mod N = y
```

Nobody knows a faster way to get `y` than doing the `T` squarings one after another, **unless
they know `p` and `q`**. That is the Rivest–Shamir–Wagner time-lock puzzle (1996).

### A worked example: N = 11 · 23 = 253

Let `g = 4` and `T = 10`. Squaring step by step, modulo 253:

| step | value |
| ---: | ---: |
| x0 | 4 |
| x1 | 16 |
| x2 | 256 mod 253 = 3 |
| x3 | 9 |
| x4 | 81 |
| x5 | 6561 mod 253 = 236 |
| x6 | 36 |
| x7 | 31 |
| x8 | 202 |
| x9 | 71 |
| x10 | **234** |

So `y = 4^(2^10) mod 253 = 234`. Ten steps, each needing the one before.

### Why the factors are a trapdoor

Someone who knows `11` and `23` knows that every number coprime to 253 returns to itself after
`λ = lcm(10, 22) = 110` multiplications (the group's exponent). So they can shrink the
exponent first: `2^10 mod 110 = 34`, and `4^34 mod 253 = 234`. Same answer, with a short
exponent instead of `T` squarings. With `T = 20,000,000` the honest miner does twenty million
squarings; the factor-holder does a few thousand multiplications.

This is not a hypothetical: `perp_reference/shortcut.py` (`prove`) does exactly this with the
test modulus, whose factors are public, so that test vectors can carry valid proofs for long
computations quickly.

### The real modulus

Every value modulo `N` is 2048 bits (256 bytes). The devnet profile
`solana/configs/devnet-rehearsal.json` uses the **RSA-2048 challenge number** (`0xc7970cee…`),
whose factors RSA Security says it destroyed in 2001. The local profiles (`copper-local`,
`prrp-local`) use a test modulus with public factors. `docs/solana-production-gaps.md` §1
compares the options (challenge number, multi-party ceremony, class groups, RSA UFOs).

### Where it lives

- The native miner's squaring loop: `perp_miner/src/miner.c`, `compute` calls `square_many`,
  which uses Montgomery multiplication (`bn_mul_mont`) on fixed 32-limb values.
- The reference model: `perp_reference/mining.py`, `evaluate`.
- The independent Python proof maker for Solana: `coremine/solana_reference.py`, `prove` (a
  plain loop `y = y * y % domain.modulus`).

### What could go wrong

- **Someone knows the factors.** They can compute every epoch's result instantly and take every
  reward, and a deployed currency's modulus can never be changed. This is the top trust
  warning in `README.md`.
- **Quantum computers.** Shor's algorithm factors RSA. Gidney (2025) estimates 2048-bit RSA in
  under a week with under a million noisy qubits (production gaps §1).
- **The arithmetic is wrong.** Guarded by `tests/test_perp_miner_arithmetic.py`, which checks
  the C miner's arithmetic path and edge cases such as
  `test_a_length_that_is_not_a_multiple_of_the_spacing`, and by
  `tests/test_coremine_solana_miner.py::test_native_c_proof_matches_independent_python_and_reuses_checkpoint`,
  which compares the C miner with the independent Python model. The Foundry test
  `contracts/perp/test/TestModulus.t.sol` pins the test modulus.

---

## 3. Wesolowski proofs: checking the work without redoing it

### The problem

The chain must check `y = g^(2^T) mod N` without doing `T` squarings itself. Wesolowski's
proof (2018) makes the check cost two exponentiations with short exponents.

### The idea, step by step

1. Pick a prime `ℓ` that the prover cannot choose freely (more on this below).
2. Divide `2^T` by `ℓ`: `2^T = q · ℓ + r`, with `r = 2^T mod ℓ`.
3. The prover sends `π = g^q mod N`.
4. The verifier computes `r = 2^T mod ℓ` (cheap: it is arithmetic modulo a small number) and checks

```
π^ℓ · g^r  =  g^(qℓ + r)  =  g^(2^T)  =  y   (mod N)
```

The verifier never touches `q`, which has about `T` bits.

### A worked example, continuing N = 253, g = 4, T = 10

Take `ℓ = 7` (a prime with `ℓ ≡ 3 mod 4`, like the ones Coremine uses).

- `2^10 = 1024 = 146 · 7 + 2`, so `q = 146` and `r = 2`.
- The prover sends `π = 4^146 mod 253 = 202`.
- The verifier computes `π^7 mod 253 = 236`, and `g^r = 4^2 = 16`.
- `236 · 16 = 3776 = 14 · 253 + 234`, so `π^ℓ · g^r mod 253 = 234 = y`. Accepted.

(It is a coincidence of this toy group that 202 also appears as `x8` in the table above:
`146 ≡ 256 mod 110`. In a real 2048-bit group nobody can see such relations.)

**A cheater.** Suppose someone claims `y' = 235`. With the same `π` the check gives 234, not
235, so it fails. To pass, they would need `π'` with `π'^7 = 235 · 16⁻¹ mod 253`. Taking a
7th root modulo `N` needs the group order: with the factors you get `7⁻¹ mod 110 = 63` and
`π' = 157^63 mod 253 = 60`, and indeed `60^7 · 16 mod 253 = 235`. Without the factors, taking
such roots is as hard as breaking RSA. That is why the forged proof is out of reach.

**A real-sized residual.** With the devnet's `T = 20,000,000` and the toy `ℓ = 7`,
`r = 2^20,000,000 mod 7 = 4`. The verifier gets `r` with a short loop, while `q` would have
about twenty million bits.

### Choosing ℓ: Fiat–Shamir and the hint

If the prover could pick `ℓ` after seeing everything, they could cheat. So `ℓ` is a **hash of
the whole statement**: the domain, the modulus id, the epoch, the seed, `T`, the recipient,
`g`, `y`, and a 16-bit **hint**. The hash is forced to 256 bits with the top bit set and the
two lowest bits set (`ℓ ≡ 3 mod 4`).

A random hash is rarely prime. About one in `2 / ln(2^256) ≈ 1/89` of such numbers is prime,
so the prover tries hints 0, 1, 2, … until the candidate passes. The chance that none of the
65,536 hints works is about `(1 − 1/89)^65536 ≈ 10^-322`. The chain does not search: it only
tests the candidate the prover's hint points to.

### Testing primality on chain

Because `ℓ ≡ 3 mod 4`, one Miller–Rabin round is one check: pick a witness `a` and test
`a^((ℓ−1)/2) mod ℓ ∈ {1, ℓ−1}`. With `ℓ = 7`: `2^3 mod 7 = 1` and `3^3 mod 7 = 6 = ℓ−1`,
both pass. With the composite 15: `2^7 mod 15 = 8` fails at once. But `14^7 mod 15 = 14`
passes: some witnesses lie about composites. So Coremine runs **64 rounds** with witnesses
derived by hashing (`"PERP-mr"`, the candidate and the round number) so that the prover
cannot choose them. `perp_reference/fixed_values.py` exists to show what goes wrong with
*fixed* witnesses, as an earlier research prototype used: a composite can be built to pass them
all (the fixture `contracts/perp/test/fixtures/prrp_adversarial_composite.json` and the test
`contracts/perp/test/mining/PrrpMineAdversarialComposite.t.sol` use one).

### The ± fold

Every value is stored in **canonical form**: if `v > N/2` it is replaced by `N − v`. In the toy
group, `y = 234 > 126`, so the canonical result is `253 − 234 = 19`. The verifier accepts
`π^ℓ · g^r ≡ ±y`. Folding removes the sign ambiguity of `−1` (whose square is 1) so that every
claim has one encoding.

### Where it lives

- Solana verifier: `solana/programs/solana/src/verifier.rs`. `check_operands` (range checks
  `1 < g, y ≤ N/2`, `0 < π ≤ N/2`), `primality_slice` (the hashed witnesses), `advance` (the
  phases: primality, residual `r = 2^T mod ℓ`, `π^ℓ`, `g^r`, the final `±y` comparison in
  `phase::CHECK`).
- Solana candidate derivation: `validate_native_binding` in
  `solana/programs/solana/src/instructions/native.rs` recomputes `g` and `ℓ` from the
  currency, epoch, seed and recipient with the label `Coremine-solana-prime-v1`.
- EVM: `CoreMine._checkProof`, `_candidatePrime`, `_requirePrime` and `_testValue` in
  `contracts/perp/src/core/CoreMine.sol`. It uses the EVM's built-in modular exponentiation
  (precompile `0x05`) so the whole check fits in one transaction.
- Prover: `candidate_prime`, `passes_primality`, `find_hint`, `build_proof` and `proof_holds`
  in `perp_miner/src/miner.c`; `find_hint` and `quotient_power` in `perp_reference/mining.py`.

### What could go wrong

- **A composite ℓ passes.** Then the quotient is no longer unique and a forgery may exist.
  Guarded by 64 hashed rounds, and tested by
  `solana/programs/solana/tests/verifier_cost.rs::bounded_full_predicate_invalid_proofs_domains_primes_and_resume`
  (a candidate divisible by 3 is refused by the primality phase; a mutated quotient that
  passes all 64 rounds is refused by the final equation with custom error 6004,
  `InvalidProof`).
- **Operand tricks** (`g = 1`, `y = 0`, values above `N/2`). Refused by `check_operands`; the
  EVM equivalents are `ResultOutOfRange`, `ProofValueOutOfRange` and `BaseZeroOrOne`.
- **Mismatch between prover and verifier encodings.** Guarded by the published vectors in
  `docs/specs/perp-mining-vectors/` (checked by `python -B -m perp_reference check`), by
  `tests/test_perp_mining_reference.py`, and by the Foundry suite
  `contracts/perp/test/mining/PrrpMineProof.t.sol`
  (`testAValidProofUnderADirectCommitmentIsVerifiedOnce`).

---

## 4. Binding the work to a recipient and an epoch

### Why

If everyone squared the same `g`, one miner could compute `y` once and every other identity
could reuse it. So the starting value is made unique to **one recipient in one epoch of one
currency**.

### How

On Solana, every hash starts with a *tag*: a versioned label, then the genesis identity, the
Mine's program ID and the currency address (`tagged` in `native.rs`). The pieces are:

1. **Base** `g`: `h = tagged("Coremine-solana-base-v1", modulus id, epoch number, seed, T,
   recipient)`. Then nine Keccak blocks `hash(h ‖ i)` for `i = 0..8` make a 288-byte number,
   reduced modulo `N`, **squared**, and folded to `≤ N/2` (`verifier::base_from_hash`). No part of
   `g` comes from the prover.
2. **Work fingerprint** `w = tagged("Coremine-solana-work-v1", epoch number, recipient, y)`
   (`verified_work` in `native.rs`).
3. **Commitment** `c = keccak(w ‖ word(0) ‖ 32 zero bytes)` for an untipped claim
   (`root_work_commitment` in `instructions/roots.rs`); with a tip it is `tip_commitment`.

The recipient is in `g`. So a proof for Alice says nothing about Bob: Bob's base is a different
number, and his chain must be squared from scratch. Copying a proof is impossible.

The miner computes the same values. `put_tag` in `perp_miner/src/miner.c` maps the EVM labels
(`PERP-base`, `PERP-commit`, `PERP-prime`) to the native ones when it runs in Solana mode, so
one C program serves both chain families. Identities on Solana are 32 bytes; on EVM they are
20-byte addresses, and they are never padded or truncated into each other
(`docs/native-solana.md`, "Units and immutable configuration").

### What could go wrong

- **A field is left out of a hash**, so two different statements share one base or one prime.
  Guarded by
  `solana/programs/solana/tests/native_lifecycle.rs::native_configured_domain_and_equation_mutations_cannot_register_claims`
  (mutating the genesis, currency, recipient, modulus or `T` in an uploaded proof is refused)
  and by `tests/test_coremine_solana_miner.py::test_native_domain_fields_partition_saved_values`.
- **Copying a proof to another payer.** Anyone may pay for verifying a proof, but the claim
  account is keyed by `(epoch, recipient)`, so a second verification cannot count twice. The
  native lifecycle tests check that "a second payer completes the same valid mathematical
  proof but cannot increment the original recipient's claim count again"
  (`docs/native-solana.md`). On EVM: `PrrpMineProof.t.sol::testALateCopyOfAProofIsRefusedAfterOneStorageRead`.

---

## 5. Epochs, seeds and commit-reveal

### Why an unpredictable seed

If the seed of epoch 7 were known a week ahead, a miner could start squaring early and
squeeze many chains into the window. So the seed is fixed only **after** the epoch starts,
from a block hash nobody could know in advance.

On Solana, `start_epoch` records the current slot. A later instruction, `fix_seed`, reads the
hash of that starting slot from the `SlotHashes` sysvar (`instructions/epoch_hash.rs`,
`starting_hash`) and sets

```
seed = tagged("Coremine-solana-seed-v1", epoch number, previous seed, previous digest, block hash)
```

The **digest** is a running hash of everything recorded in an epoch: each commitment extends it
(`epoch.digest = keccak(digest ‖ 0 ‖ value)` in `record_commitment`). Chaining the previous
seed and digest into the next seed means that the next seed also depends on all the
commitments made before.

If the starting slot's hash falls out of `SlotHashes` before anyone fixes the seed, the epoch is
**void**: it is replaced, and it does not count towards the era (`native_lifecycle.rs` tests
`native_epoch_early_void_uses_actual_retained_history_and_preserves_emission_place` and
`native_epoch_large_slot_gap_without_retention_expiry_cannot_void_early`).

### Why commit-reveal

The proof on Solana needs about a hundred transactions (Part 8), and they can take longer than
the work window. If the only deadline were "proof verified by time X", a slow machine could
use the proof window as extra time to compute. So the design splits the epoch:

1. **Work window.** Compute `y`, then publish only the **commitment** `c` (a hash of `y`). The
   commitment's timestamp proves you knew `y` before the commit deadline.
2. **Proof window.** Upload and verify the proof. Admission checks that the verified `y`
   produces a commitment that was recorded in time.

Nothing derived from `y` other than `c` leaves the miner before the deadline: `release_rule` in
`perp_miner/src/miner.c` withholds `y`, `w`, the prime, the hint and the proof until a
finalized block past the deadline is observed on every endpoint.

### The timeline, with the devnet numbers

![One epoch on devnet, to scale: a 900-second work window in which miners square and commit, then an 1,800-second proof window in which they prove and admit claims, then collection](diagrams/epoch-timeline.svg)

The devnet profile sets work window `W = 900 s` and proof window `P = 1800 s`.

```
t = 0           start_epoch (slot S recorded)         budget stored for the epoch
t = a few s     fix_seed (hash of slot S)             commitments allowed from here
t = 900         commit_deadline = start + W           no more commitments; proofs allowed
t = 2700        proof_deadline  = commit_deadline + P claim count frozen; collection opens
```

`solana/programs/solana/src/lifecycle.rs` names the phases (`Unseeded`, `Commit`, `Proof`,
`Final`) and has one function per question: `in_commit_window`, `in_proof_window`,
`is_final`, `commit_window_over`, `epoch_retirable`. The next epoch may start as soon as the
current one's commit deadline passes, so epochs overlap: epoch `n+1` does its work while
epoch `n` is in its proof window.

On devnet, `T = 20,000,000`. The C miner measured about 1,224 ns per squaring on one core of an
Intel i9-10850K (`perp_miner/README.md`, calibration record), so one chain takes about
`20,000,000 × 1,224.3 ns ≈ 24.5 s`, well inside the 900-second window. The profile's
`windowBudget` block budgets 120 s for sequential work.

### Nobody runs the clock: the epoch-advance prefix

There is no keeper that starts epochs. Instead, every Mine action must be the instruction
**immediately after** an `advance_epoch` or `check_epoch_advance` for the same currency
(`require_advance` in `instructions/prefix.rs`). `advance_epoch` does at most one step: start
the epoch that is due, or fix the seed that is waiting (`plan` in `instructions/advance.rs`).
So miners move the clock forward as a side effect of their own transactions, and the action
and the step see one `Clock`. The EVM `CoreMine` does the same with its internal `_advance`.

### What could go wrong

- **A seed that can be predicted or ground.** A slot leader can influence its block hash a
  little; the review judges this "a head start of milliseconds" (§5(c)5).
- **A forged instructions sysvar or a CPI that fakes the prefix.** Guarded by
  `native_lifecycle.rs::native_automatic_advance_refuses_cpi_and_forged_instructions_sysvar`
  and `native_automatic_advance_requires_adjacent_exact_currency_prefix_and_keeps_noop_readonly`.
- **Fixing a seed twice.** `fix_seed` is idempotent once a seed is set:
  `native_epoch_repeated_seed_is_idempotent_even_after_a_later_epoch_starts`.
- **Releasing `y` early.** `tests/test_coremine_solana_miner.py::test_native_release_guard_withholds_before_confirmed_boundary`
  and `tests/test_perp_miner_keeps_mining.py::test_nothing_printed_and_nothing_sent_before_a_commitment_deadline_holds_that_epochs_result`.
- **Two workers racing to start the same epoch.** `solana/tests/epoch-race.test.ts`.
- **EVM seed rules.** `PrrpMineHaltSeed.t.sol`, and the deliberately broken builds in
  `contracts/perp/test/mining/broken-builds/` (for example
  `seed-fixed-in-the-starting-block.patch`), which the tests must catch.

---

## 6. Emission: halving eras and the equal split

### The schedule

A currency is created with an **epoch budget** `B`, an **era length** `H` (counted in *seeded*
epochs) and the fixed number of eras, 76 (`LAST_ERA` in `solana/programs/solana/src/emission.rs`
and in `CoreMine.sol`). The epoch seeded at place `p` (1 for the first seeded epoch) is in era
`(p − 1) / H`, and its budget is `B` shifted right once per era:

```
budget(p) = B >> era     for era < 76,   and 0 from era 76 on
```

The budget is stored in the epoch when it starts and never changes. Void epochs do not count,
so an era has no fixed length in time.

### The devnet numbers

`solana/configs/devnet-rehearsal.json`: `decimals = 6`, `epochBudget = 1,000,000,000` base
units (1,000 CMDEV), `eraLength = 3500`.

| Era | Budget per epoch (base units) | In CMDEV |
| ---: | ---: | ---: |
| 0 | 1,000,000,000 | 1,000 |
| 1 | 500,000,000 | 500 |
| 2 | 250,000,000 | 250 |
| 3 | 125,000,000 | 125 |
| 10 | 976,562 | 0.976562 |
| 29 | 1 | 0.000001 |
| 30 to 75 | 0 | 0 |

Because `1,000,000,000 < 2^30`, the shift reaches zero at era 30: the last 46 eras pay nothing.
The finite precision is deliberate and documented ("Finite minor-unit precision makes later
right-shifted epoch budgets zero", `docs/native-solana.md`).

**The mined lifetime** is everything mining can ever create (`Schedule::lifetime`):

```
mined_lifetime = H × Σ_{era=0}^{75} (B >> era)
               = 3500 × 1,999,999,987
               = 6,999,999,954,500 base units
               = 6,999,999.9545 CMDEV
```

Era 0 alone is `3500 × 1,000 = 3,500,000` CMDEV, a little over half of the lifetime.

**How long is an era?** The next epoch can start only when the previous commit deadline has
passed, so seeded epochs are at least `W = 900 s` apart. An era of 3,500 seeded epochs therefore
takes at least `3500 × 900 s = 3,150,000 s ≈ 36.5 days`. The 30 paying eras take at least about
three years.

### The equal split

After the proof deadline the claim count is frozen. Each claim collects

```
reward = floor(budget / count)
```

in `settle` (`solana/programs/solana/src/instructions/settlement.rs`). With 7 claims in an era-0
epoch: `floor(1,000,000,000 / 7) = 142,857,142` base units each, and `1,000,000,000 − 7 ×
142,857,142 = 6` base units of **dust** are never minted. With one claim, the single miner
takes the whole 1,000 CMDEV.

Compare a lottery: every honest proof in an epoch gets the same reward, and the reward depends
only on how many proofs were admitted, not on who was fastest.

### What could go wrong

- **An off-by-one in the era or the shift.** Guarded by
  `solana/programs/solana/tests/emission_schedule.rs::mine_and_gate_mined_ceilings_agree_in_every_era_and_past_the_lifetime`,
  by `tests/test_perp_emission_reference.py` (for example
  `test_the_seventy_sixth_era_pays_one_base_unit_and_the_seventy_seventh_nothing` and
  `test_budget_halves_between_the_last_epoch_of_one_era_and_the_first_of_the_next`), and on EVM
  by `PrrpMineEras.t.sol` (`testAVoidEpochStoresABudgetAndTheNextEpochGetsTheBudgetItWouldHaveHad`)
  and `PrrpTokenSchedule.t.sol` (`testCeilingStopsForGoodAfterTheSeventySixthEra`).
- **The total overflows u64.** Creation computes the lifetime in u128 and refuses if
  `mined_lifetime + airdrop_ceiling` exceeds u64:
  `native_lifecycle.rs::unsafe_combined_native_supply_rolls_back_currency_and_mint_creation`.
- **The count changes after collection starts.** Admission is allowed only in the proof
  window and collection only after it, so the count is frozen first. Double collection is
  stopped by the `collected` flag:
  `native_lifecycle.rs::native_commit_prove_admit_collect_two_claims_recovers_rent_without_reopening_claims`
  (two recipients, budget 5, count 2: each collects 2 and 1 unit stays unminted).

---

## 7. The Gate and its two ceilings

### Why a second program

A mining program is big (about 682 KB of SBPF) and complicated. If it had a bug, or were
maliciously upgraded, it could mint without limit. So the right to mint is given to a
separate, small program, the **Gate** (`solana/programs/token-gate/`), and the Mine has to ask
it.

### How the mint authority works

At creation, `create_currency_v2` (in `instructions/native.rs`) makes a CPI to the Gate's
`initialize_supply_v2` (`token-gate/src/instructions.rs`). The Gate:

- creates the mint at a fixed PDA (`MINT_SEED_V2 = "native-mint-v2"`, currency, genesis) with
  **no freeze authority**;
- makes its own PDA `["native-supply", currency]` the mint authority;
- snapshots the schedule (`B`, `W`, `H`, `earliest_start`, decimals, airdrop ceiling) and the
  mined lifetime into a `NativeSupply` account (`token-gate/src/state.rs`).

The Gate accepts this only from the **canonical** currency PDA `["native-currency", founder,
identity]` derived under the fixed Mine program ID (`MINING_PROGRAM_ID` in
`token-gate/src/lib.rs`), so the Mine must have actually signed for it.

From then on, `mint_mined` mints only when the currency PDA signs, which only the Mine can do.

### Two independent ceilings

Every collection is checked twice:

1. **In the Mine** (`settle`): `mined_total + reward ≤ Schedule::mined_ceiling(now)` and
   `≤ mined_lifetime`.
2. **In the Gate** (`mint_mined`): `mined_total + amount ≤ mined_ceiling(supply, now)` and
   `≤ supply.mined_lifetime`.

The Gate's `mined_ceiling` is a **clock ceiling**: it counts the whole work windows elapsed
since `earliest_start`, and allows one budget per window, halving per era. Why is that a safe
upper bound for an honest Mine? Because seeded epochs are at least one window apart (Part 6),
the number of epochs that can have paid out is never more than the number of windows elapsed.

The two implementations share **no code** on purpose (`emission.rs` says so), and the test
`emission_schedule.rs` checks they agree in every era.

After each mint both programs re-read the mint and the destination and require exact deltas
(`TokenConservation` / `Conservation` errors). `mined_total` only goes up, so burning tokens
never frees room to mint more.

### A worked example of the clock ceiling, and finding G-1

The devnet profile has `earliestStart = 0` (1970). At a clock of about `1.79 × 10^9` s:

```
windows = 1,790,000,000 / 900 ≈ 1,988,888
eras    = 1,988,888 / 3500   ≈ 568   ≥ 76
```

So the Gate's clock ceiling is already the **whole** mined lifetime. It backs nothing. This is
the review's finding **G-1** (medium, defence in depth): today the honest Mine still limits
issuance per epoch, so it is not a live exploit, but the backstop does not work.

With the fix (anchor at `max(earliest_start, creation time)`), one hour after creation the
ceiling is `floor(3600 / 900) = 4` windows × 1,000 CMDEV = **4,000 CMDEV**, which is the most an
honest Mine could have paid by then.

### The airdrop path

A currency may also reserve an **airdrop ceiling**: tokens created once, for a list of
addresses, by Merkle proof. `create_currency_v3` (`solana/programs/solana/src/instructions/airdrop.rs`)
creates the currency and, in the same transaction, a Gate `NativeAirdropV3` account holding a
Merkle root (`initialize_airdrop_v3`). A claim (`claim_native_airdrop` in the Mine, which CPIs
the Gate's `claim_airdrop_v3`) proves a leaf

```
leaf = keccak(0x00 ‖ "Coremine-Solana-airdrop-v3" ‖ genesis ‖ Mine ID ‖ Gate ID ‖ currency ‖ mint ‖ recipient ‖ amount ‖ decimals)
```

up to the root with `root_from_v3`, where inner nodes are `keccak(0x01 ‖ left ‖ right)` and the
position's bits pick left or right (`token-gate/src/airdrop.rs`). A permanent receipt
`["airdrop-claim-v3", airdrop, recipient]` stops a second claim. The Gate checks
`airdropped_total ≤ airdrop_ceiling` and `mined_total + airdropped_total ≤ mined_lifetime +
airdrop_ceiling`. Long paths are uploaded in steps through `staged_airdrop.rs`.

Before r3 the Mine closed the airdrop when the second era begins: `claim_native_airdrop` requires
`seeded_count ≤ era_length`. Part 15 explains how r3 changes this.

### What could go wrong

- **A faulty or malicious Mine.** `solana/test-programs/faulty-mine/` is a deliberately bad
  Mine with no verifier. `token_gate.rs::separate_token_gate_refuses_faulty_mine_above_clock_bound_and_burns_never_reopen_allowance`
  shows it cannot mint above the Gate's ceilings or reclaim room by burning.
- **A look-alike currency.** `token_gate.rs::external_mine_owned_keypair_cannot_initialize_gate_without_canonical_mine_pda`.
- **Overflow in the schedule.** `token_gate.rs::independent_token_schedule_rejects_unsupported_units_and_overflow_without_partial_accounts`
  and `independent_token_exact_u64_lifetime_limit_does_not_wrap_or_reopen_after_burn`.
- **Airdrop abuse.** `native_airdrop.rs` covers duplicates, the ceiling, burns, wrong roots and
  domains (`airdrop_permissionless_recipient_duplicate_ceiling_burn_and_conservation`,
  `airdrop_wrong_root_full_deployment_domains_and_zero_entitlement`) and the closing rule
  (`airdrop_stays_open_after_the_first_era_and_on_any_later_clock`). Finding **G-2**: the
  receipt is keyed by recipient, so a recipient listed twice can claim only once; the tree
  builder must enforce one leaf per recipient.
- **The upgrade authority.** Until the programs are made final, whoever holds the upgrade
  authority can change them. The review's trust note: the Mine's authority is bounded by
  `mined_lifetime` (the Gate still checks it), the Gate's is unbounded.
- **G-1**, above. Fixed in v1.1.0-devnet (Part 15). Guarded by
  `token_gate.rs::gate_clock_ceiling_is_anchored_at_creation_when_the_earliest_start_is_past`.

---

## 8. The Solana mining program and its multi-transaction verifier

### The accounts

All state lives in PDAs of the Mine (`solana/programs/solana/src/state/native.rs`):

| Account | Seeds | Holds |
| --- | --- | --- |
| `NativeCurrency` | `"native-currency"`, founder, identity | the immutable parameters, counters (`latest_epoch`, `seeded_count`, `mined_total`) |
| `NativeEpoch` | `"native-epoch"`, currency, number | start, deadlines, budget, seed, digest, `count`, `collected_count` |
| `NativeCommitment` | `"native-commit"`, epoch, value | one recorded commitment |
| `NativeVerification` | `"native-proof"`, currency, epoch, payer, transcript | the uploaded proof and the verifier's cursor |
| `NativeClaim` | `"native-claim"`, epoch, recipient | one admitted claim and its `collected` flag |

Every epoch-scoped account remembers who paid its rent and refunds only that payer when it
closes (`close_native_proof`, `close_native_claim`, `close_native_commitment`,
`close_native_epoch`). The table in the header of `lifecycle.rs` says when each may close.

### The journey of one claim

1. `start_epoch` and `fix_seed` (often done by `advance_epoch` as a prefix).
2. `record_commitment(value)` in the work window.
3. `begin_native_proof(transcript, recipient, hint)` in the proof window: creates the
   verification account.
4. `write_native_proof(expected_offset, chunk)`: appends the 1,168-byte payload.
5. `advance_native_proof(expected_sequence)`, 89 times: runs the verifier.
6. `admit_native_proof`: checks the verified work against the commitment and registers the
   claim (`admit` in `instructions/admission.rs`).
7. After the proof deadline, `collect_native_claim`: mints the reward through the Gate
   (`settle`).
8. Close the proof, claim and commitment accounts to recover rent.

### Why many transactions?

A Solana transaction may use at most **1.4 million compute units** (CU). The program avoids the
feature-gated `sol_big_mod_exp` syscall on purpose (`docs/solana-verifier-feasibility.md`:
its feature was not observed active, and the review notes it has had a metering bug), so all
2048-bit arithmetic is software (`crypto-bigint`). One full check costs about **85.7 million
CU**: the feasibility harness measured **85,672,690 CU** in total, and the native program
measured **85.17–85.74 million CU** for the 89 progress transactions. That is about 61 times
the per-transaction limit. So the check is cut into steps, and the state between steps is
kept in the verification account.

### The 1,168-byte payload

`verifier::layout` (little-endian integers):

| Bytes | Field |
| --- | --- |
| 0..256 | modulus `N` |
| 256..512 | base `g` |
| 512..768 | result `y` |
| 768..1024 | proof `π` |
| 1024..1056 | prime `ℓ` (32 bytes) |
| 1056..1064 | `T` |
| 1064..1072 | rounds (must be 64) |
| 1072..1168 | genesis, currency, recipient (32 bytes each) |

The client uploads it in 256-byte writes: `ceil(1168 / 256) = 5` uploads.
`write_native_proof` takes an `expected_offset`, so a chunk retried after a lost reply is
refused instead of being appended twice.

### Counting the 89 steps

`verifier::STEPS` is computed, not written by hand:

| Phase | Steps | Why |
| --- | ---: | --- |
| Bind (`begin` plus `validate_native_binding`) | 1 | check operands, recompute `g` and `ℓ` from chain state |
| Primality | 22 | 64 rounds at `ROUNDS_PER_STEP = 3`: `ceil(64/3) = 22` |
| Residual `r = 2^T mod ℓ` | 1 | arithmetic modulo the 256-bit prime |
| `π^ℓ mod N` | 32 | 256 exponent bits at `BITS_PER_STEP = 8` |
| `g^r mod N` | 32 | the same |
| Check `π^ℓ · g^r = ±y` | 1 | sets `verified = 1` |
| **Total** | **89** | `1 + 22 + 1 + 2 × 32 + 1` |

Each RSA step does 8 square-and-multiply rounds on 2048-bit numbers. The cursor
(`phase`, `next_round`, `processed_bits`, `accumulator`, `first_power`, `residual`) is saved in
the account after every step, and `expected_sequence` must match the account's `sequence`, so
steps cannot be skipped, repeated or reordered.

### The compute budget, in real numbers

- The average step is about `85,672,690 / 89 ≈ 962,600` CU.
- The heaviest RSA step (all 8 exponent bits set, plus an epoch-advance prefix that starts the
  next epoch) is about 1,257,000 CU on LiteSVM. `STEP_COMPUTE_UNITS = 1,300,000` is the
  envelope the client requests for each step, 100,000 below the 1.4 M limit.
- On the devnet feature set the heaviest observed `advance_native_proof` used **1,242,160 CU,
  88.7 %** of the limit (production gaps §3, review S-3).
- The largest serialized transaction was 512 bytes in the harness (limit 1,232).

### Counting a whole epoch's transactions

`solana/client/native-constants.ts` derives the counts from the IDL constants
(`NATIVE_PROOF_BYTES`, `NATIVE_PROOF_STEPS`, `NATIVE_PROOF_STEP_COMPUTE_UNITS` in `lib.rs`):

```
PROOF_INCLUSIONS   = 1 begin + 5 uploads + 89 steps + 1 admission     = 96
EPOCH_TRANSACTIONS = 1 start + 1 seed + 1 commit + 96 + 1 collect + 3 closes = 103
```

`docs/native-solana.md` reports the same shape from measurement: 95 transactions for begin,
uploads and progress; 98 from commitment through collection; 101 with three closures. At the
observed 5,000-lamport single-signature fee, 98 transactions cost 490,000 lamports. A proof
account of 2,280 bytes held 12,232,640 lamports of refundable rent in that measurement.

### Admission and collection

`admit` (in `admission.rs`) requires: the epoch prefix; the verification account in phase
`VERIFIED` for this currency, epoch, seed and number; the commitment recomputed from the
verified `y` equals a recorded commitment of this epoch; and a fresh claim (`register_claim`
refuses `DuplicateClaim`). It increments `epoch.count` once.

`settle` (in `settlement.rs`) requires the epoch to be final, the claim uncollected, computes
`floor(budget / count)`, checks both ceilings, mints through the Gate, and then checks the
mint supply, the destination balance and the counters all moved by exactly the reward.

### What could go wrong

- **A step that runs out of compute.** Then no proof could ever complete, and an immutable
  program could not be fixed. Guarded by
  `verifier_steps.rs::every_native_proof_step_stays_under_the_verifier_compute_envelope`. The
  margin is thin (88.7 %); production gaps §3 asks for a CI guard and a measurement of the
  `--arch v3` build.
- **Lost replies and retries.** `native_lifecycle.rs::native_proof_upload_retried_chunk_cannot_append_twice`;
  `verifier_cost.rs::full_chunked_software_proof_with_default_features_and_client_restart`;
  `verifier_cost.rs::independent_progress_and_same_state_serialization_are_explicit`.
- **Both token programs.** Every lifecycle test runs for classic SPL Token and Token-2022
  (`native_token_extensions_collects_real_rewards_and_recovers_rent`).
- **The loader refuses the program.** `loader_acceptance.rs::actual_upgradeable_loader_accepts_observed_v2_policy_and_refuses_v3_only_policy`.
  SIMD-0500 will stop deploying v2 programs once active (production gaps §3).
- **Finding S-1 (medium): reassigned token accounts.** Under classic SPL Token, the owner of an
  associated token account (ATA) can be changed with `SetAuthority(AccountOwner)`, and the
  address stays occupied. Before v1.1.0, collection checked the destination's **current owner**
  (`associated_token::authority = recipient` in `CollectNativeClaimAccountConstraints`, and
  `destination.owner() == claim.recipient` in `settle`'s tipped route). A recipient or payee
  who reassigns their ATA blocks collection for good, so `collected_count < count` forever and
  `close_native_epoch` never succeeds. The fix binds accounts by their canonical ATA address,
  mint and token program. It ships in v1.1.0-devnet (Part 15). The tests are in
  `solana/programs/solana/tests/ata_owner_reassignment.rs`, three classic-Token cases.
- **Feasibility instructions in production** (review S-2): `initialize_verification`,
  `write_verification`, `software_multiply`, `software_prime`, `verify_software_chunk` and
  `measure_modexp` in `lib.rs` touch no mining state but add surface. They should go behind a
  cargo feature for mainnet.

---

## 9. The native miner in C

`perp_miner/src/miner.c` (built with `make -C perp_miner`) is one program for both chain
families. It reads no chain, holds no key and sends nothing; it prints one JSON object per
step. The worker calls it as `perp-miner native-run …` and later `perp-miner native-prove …`
(`solana/client/miner.ts`, class `NativeMiner`).

### Squaring fast, and safely across crashes

- `set_modulus` and `square` use Montgomery form: multiply, then reduce without division, on
  fixed 32-limb (2048-bit) values. `choose_arithmetic` picks a code path for the processor.
- `compute` squares `x` in runs of `spacing` squarings (default `DEFAULT_SPACING = 2400`) and
  appends each intermediate value to a file (`store_append`), syncing it to disk
  (`store_sync`, which calls `fsync`) every `report_every` squarings. A killed run resumes
  from the last saved value instead of starting over.
- For `T = 20,000,000` that is `floor(20,000,000 / 2400) + 1 = 8,334` saved values of 256 bytes,
  about 2.1 MB.

### Building the proof without a second T squarings

The proof is `π = g^q` with `q = floor(2^T / ℓ)`, a number with about `T` bits. Raising `g` to
it directly would cost another `T` squarings. `build_proof` instead uses the saved values: it
produces the base-`2^k` digits of `q` by long division (`k = DEFAULT_DIGIT_BITS = 12`), and
each digit multiplies a power of `g` that is already on disk. With buckets per digit value the
cost is about `T / k ≈ 20,000,000 / 12 ≈ 1.67 million` multiplications, plus a small fixed
amount. `proof_holds` then checks the verifier's own equation before anything is released.

### Rules about time and order, as pure functions

- `release_rule`: release `y` and the proof only when the boundary block past the commit
  deadline is reported identically by every endpoint, is settled, and the machine's clock
  agrees. Otherwise it prints why it withheld (`no_boundary_block`, `endpoints_disagree`,
  `deadline_not_reached`, …).
- `wait_seconds`: a deterministic per-recipient delay before starting an epoch, so miners do
  not all send at once.
- `send_proof_now`: the proof-margin rule.
- `default_tip`, `break_even_count`: tip arithmetic (Part 14).
- `benchmark`: measures the sustained job on one core (squaring while proving the previous
  epoch), used to calibrate `T` (`perp_miner/README.md`, "Calibrating `T`").

### What could go wrong

- **A crash corrupts saved values.** Guarded by
  `tests/test_coremine_solana_miner.py::test_interrupted_native_work_restarts_from_durable_saved_values`
  and the `resume_check` in `perp_miner/artifact_checks.py`.
- **Proof and Python disagree.** `test_native_c_proof_matches_independent_python_and_reuses_checkpoint`.
- **The miner releases too early.** `test_native_release_guard_withholds_before_confirmed_boundary`.
- **Open findings** from the review (low): C1, unchecked `snprintf` truncation of the
  values-file path; C2, `strtoull` accepts `" 10"` and `"+5"`. Neither gives a wrong result.
- **Process control.** `solana/tests/miner-exit.test.ts` (crash mid-line, killed by a signal,
  structured refusal, an aborted run ends its whole process group) and
  `solana/tests/miner-lock.test.ts`.

---

## 10. The TypeScript client and the worker

### The layers

| File | Role |
| --- | --- |
| `solana/client/worker.ts` | The command: `start`, `resume`, `status`, `stop`. Preflight, then epoch after epoch. |
| `solana/client/native-client.ts` | `openNativeMiningV1`, `stepNativeEpochV1`, class `NativeMiningClient` with `tick()`: one journey (one epoch for one recipient) as a state machine. |
| `solana/client/transactions.ts` | `DurableTransactions`: sign, journal, send, reconcile; the fee cap. |
| `solana/client/checkpoint.ts` | `CheckpointFile`, `CheckpointStore`: private journal files and kernel `flock` leases. |
| `solana/client/admitted-deployment.ts` | `NativeAdmittedDeploymentV1`, `readNativeSnapshotV1`, `epochClosedV1`: what the chain says, read with fences. |
| `solana/client/executable-pin.ts` | `verifyExecutablePinV1`: the deployed programs must match the manifest's SHA-256 pins. |
| `solana/client/miner.ts` | `NativeMiner`: runs `perp-miner` as a child process. |
| `solana/client/rpc.ts` | `retryingTransport`, `createWorkerRpc`: retries HTTP 429/502/503/504. |
| `solana/client/refusals.ts` | Turns a program error into a reaction (`reread`, `advance`, `lost-race`, …). |

### A journey, as states

`ClientState` in `native-client.ts` lists them: `committed`, `waiting-boundary`, `submitted`,
`pending`, `verified`, `admitted`, `waiting-finality`, `collected`, `closed`, `expired`,
`paused`. The worker calls `tick()` repeatedly; each tick does at most one thing and saves the
result before the next.

### Never sending twice, never losing a claim

The hard part of a worker that sends about a hundred dependent transactions is a crash at the
wrong moment. `DurableTransactions` writes the **exact signed bytes** to the journal (fsynced and
renamed into place) **before** sending them. After a restart it re-reads the journal: if a
transaction is pending, it resends the *same* bytes (the same signature, so it cannot land
twice) or waits until the blockhash has provably expired at a finalized slot before signing a
replacement. Every read uses a **minimum context slot** that never goes backwards, so a lagging
RPC node cannot make the worker forget what it already saw.

### Preflight: refuse before signing

Before signing anything, the worker checks: the config is valid and strict; the keypair file is
mode 0600, not a symlink, and owned by the user; both RPC endpoints answer and agree on the
genesis hash; the deployed programs match the pins in the deployment manifest
(`solana/deployments/devnet-manifest.json`); the balance covers `EPOCH_TRANSACTIONS × fee cap`
plus rent and reserve. A refusal prints one JSON document. `workerExitCode` decides the exit
code: 0 for a stop or a report, 1 for a failure or a *transient* refusal (`rpc_unavailable`,
`state_root_locked`) so systemd restarts it, 2 for a refusal an operator must fix or a paused
journey. `solana/deploy/coremine-worker.service` is the hardened systemd unit
(`RestartPreventExitStatus=2`).

### Two endpoints as witnesses

The worker needs two RPC endpoints. The miner releases the proof only when both report the
same finalized boundary block past the commit deadline (`finalizedBoundaries` in
`NativeMiningClient`, passed to `perp-miner --tag-boundary-report`). One dishonest endpoint
cannot make the miner reveal `y` early.

### Real-world cadence on devnet

On public devnet RPC each proof step took about 12–15 s, so the 96-step proof phase took about
20–23 minutes, longer than the 15-minute work window. Workers therefore mined every other epoch
(production gaps §5 and §7). Keyed RPC or wider windows fix that.

### What could go wrong

- **Busy polling (T-1).** `"committed"` was missing from `WAITING` in `worker.ts`, so a worker
  polled back to back for the whole work window. Fixed; guarded by
  `solana/tests/worker-pacing.test.ts` ("a journey waiting for its commit deadline is a waiting
  round, not a busy one").
- **A node stopped for good by a flaky endpoint (T-2, T-3).** Fixed with `workerExitCode`;
  `solana/tests/worker.test.ts`.
- **A landed transaction recorded as expired (T-4).** Fixed; `solana/tests/transactions.test.ts`
  ("a signature that finalizes while expiry is checked is recorded as landed, not expired", "a
  status recheck from a node behind the expiry bank keeps the signature pending").
- **Crashes at every point.** `solana/programs/solana/tests/native_client.rs` runs real Kit-signed
  transactions against LiteSVM and kills the worker with SIGKILL after commitment, during
  upload and after an uncertain submission
  (`real_kit_client_restarts_after_upload_and_uncertain_committed_submission`,
  `finite_cold_mining_classic_recovery`). `solana/tests/native_worker_svm.ts` and
  `solana/tests/checkpoint.test.ts` cover the journal and locks.
- **An epoch closed by someone else.** `solana/tests/closed-epoch.test.ts` and
  `epoch_lifecycle.rs::an_epoch_closed_by_a_third_party_before_resume_stays_closed_and_its_journey_still_retires`.
- **Upgraded programs.** `solana/tests/executable-pin.test.ts`: changed code, slot, authority or
  owner is refused.
- **Open (low):** T-5, `stop` during a first start's preflight answers `not_running`; T-6, a hung
  HTTP request ignores the stop signal for up to 300 s.

---

## 11. The game kit

`solana/client/game-kit.ts` is the consumer surface for games that use CORE, documented in
`docs/game-integration.md`. A game never mints; it moves existing coins.

| Function | What it does |
| --- | --- |
| `COREMINE_DEVNET`, `COREMINE_DEVNET_TEAM_ALLOCATION`, `COREMINE_DEVNET_R2` | CORE on devnet (r3) and its 50/50 split (`solana/deployments/devnet.json`), and the first coin r2 as history |
| `rpcAccountReader` | reads accounts at finalized commitment |
| `verifyCoin` | checks the currency, the mint, that the mint authority is the Gate's supply PDA (`nativeSupplyAddress`), decimals and token program; throws `CoinMismatch` |
| `toBaseUnits`, `formatBaseUnits` | exact conversion: `toBaseUnits("2.5", 6) = 2,500,000n`; refuses `"1e3"`, negatives, too many decimals and values above u64 |
| `playerTokenAccount`, `gameVaultAddress`, `playerBalance` | ATA addresses and balances |
| `depositInstructions`, `payoutInstructions` | idempotent ATA creation plus `TransferChecked` |
| `writeWorkerConfig`, `runWorker`, `spawnWorker`, `workerStatus`, `stopWorker`, `workerSupports` | start and control a mining worker |

`solana/tools/coin-check.ts` runs `verifyCoin` from the shell.

CORE on devnet is r3: mint `BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes` (on-chain symbol `CMR3`),
classic SPL Token, 6 decimals. Its mint authority is the Gate supply PDA
`53rjsS7LMCkb97yFBAGieUsfsaXAwbMDYU62ozsXeN1p`, and it has no freeze authority. The first coin,
r2 (mint `81ocvU88…`), stays on chain as history.

### What could go wrong

- **A game accepts a look-alike mint.** The guide tells game programs to constrain the mint and
  token program; `verifyCoin` checks it at startup. Test: `solana/tests/game-kit.test.ts`
  ("verifyCoin admits the mint whose authority is the supply PDA and refuses any other").
- **Floating-point amounts.** "amounts convert between display text and base units without
  floating point".
- **Crediting a deposit twice or too early.** The guide: credit only at finalized commitment,
  once per signature.
- **Mining with mismatched program IDs or artifact pins.** Current source names the devnet Mine
  `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` and Gate
  `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU`, matching `solana/deployments/devnet.json`.
  Read-only evidence proves executable accounts and founder upgrade authority, not the deployed
  binary/version. `writeWorkerConfig` refuses a coin the tree was not built for (`workerSupports`).
- **No token metadata.** Wallets show "Unknown token" until the Gate gets a `create_metadata`
  instruction (review §4, P1).

---

## 12. The EVM side: CoreMine and CoreToken

The same coin design, written for the EVM in `contracts/perp/src/core/`.

### What is the same

- Epochs, seeds from the starting block's hash, the digest, void epochs, eras of seeded epochs,
  76 eras (`LAST_ERA`), budgets halving with the remainder dropped.
- Commitments in the work window, proofs in the proof window, equal split after the proof
  deadline.
- The base from nine Keccak blocks squared (`_base`), the hashed prime with top and low bits
  set (`_candidatePrime`), 64 hashed Miller–Rabin rounds (`_requirePrime`, `_testValue`), the
  `±y` check (`_checkProof`).
- An advance step carried by every state-changing call (`advance()`, `_advance`, `_plan`).

### What is different

- **One transaction per proof.** The EVM's MODEXP precompile (`MODEXP = 0x05`, `_modexp`) does
  the 2048-bit exponentiations natively, so `prove` checks a proof in one call.
- **Batching.** `proveMany`, `collectMany`, and `mine` (a commitment, a proof and collections in
  one call); each item succeeds or is skipped on its own.
- **Aggregation.** `recordRoot` and `recordLeaves` record many commitments under one Merkle root
  (`MAX_PATH = 24`); `perp_services/aggregator.py` is a reference aggregator.
- **The token is ERC-20 with 18 decimals** (`CoreToken`, OpenZeppelin v5.7.0). `CoreMine`'s
  constructor creates the token, so each names the other; `mint` accepts only the mine.
  `CoreToken.minedCeiling` is the same clock ceiling as the Gate's. The airdrop is in the token
  (`claimAirdrop`), open only while the mine reports the first era.
- **20-byte addresses**, and tip consent by ECDSA (`tipAuthorizationHash`) instead of Ed25519.
- **No owner, pause or adjustable value**: parameters are constructor arguments.

### Building and running it

- `coremine/configuration.py` validates a named configuration such as
  `configurations/copper-local.json` (18 decimals, `T = 65,536`, windows 10 s and 14 s, public
  test modulus, `local_demonstration_only: true`).
- `coremine/build.py` compiles it and writes `unsigned-deployment.json`. It signs nothing.
- `coremine/local_demo.py` starts a throwaway Anvil, deploys, mines two epochs with an interrupt
  and a resume, and writes every receipt.
- `perp_miner/keep_mining.py` is the EVM worker (Part 13).

### What could go wrong

- **Someone else mints.** `PrrpMineCollection.t.sol::testNobodyButTheMineCreatesMinedPrrp`.
- **The schedule.** `PrrpTokenSchedule.t.sol` (`testCeilingIsZeroUntilOneWholeWindowHasPassed`,
  `testFuzzCeilingNeverExceedsTheLargestMinedSupply`, `testFuzzCeilingNeverFallsAsTimePasses`).
- **Commitment rules.** `PrrpMineCommitments.t.sol`
  (`testARepeatUnderTheSameKindSucceedsAndLeavesTheDigestUnchanged`).
- **Airdrop.** `PrrpTokenAirdrop.t.sol` (`testASecondClaimForTheSameAddressIsRefused`,
  `testAPathReadWithAWrongPositionIsRefused`).
- **Hostile chain layers.** `PrrpMineHostileChain.t.sol`; gas limits in `*Gas.t.sol`.
- Run them with `forge test --root contracts/perp --offline`. Finding P7 (fixed): Foundry is
  found through `$ANVIL`/`$FORGE`, then `PATH`, then `~/.foundry/bin`
  (`tests/test_foundry_tools.py`).

---

## 13. The Python services

### `coremine/`: the kit's Python

| Module | Role |
| --- | --- |
| `configuration.py` | `validate_configuration`, `fingerprints`, `validate_startup_data`, `generate`: EVM configurations |
| `build.py` | unsigned deployment artifacts |
| `local_demo.py` | the full local EVM journey (`run`, with `CostJournal`) |
| `vectors.py` | publishes deterministic vectors for a configuration |
| `solana_reference.py` | an **independent** native Solana proof maker (`NativeDomain`, `base`, `candidate`, `prove`), used by the Rust tests to make real proofs |
| `configurations/prrp/` | the PRRP reference configuration and its vector builders (`emission_vectors.py`, `tip_vectors.py`, …) |

### `perp_reference/`: the reference model

A plain-Python model of every construction, with the byte-level description in
`docs/specs/perp-mining-vectors/README.md`. `mining.py` (`base`, `evaluate`, `work_fingerprint`,
`commitment`, `candidate_prime`, `passes_primality`, `find_hint`, `prove`, `check_proof`),
`schedule.py` (`budget`, `lifetime_mined`, `mined_ceiling`, `reward`, `split`), `airdrop.py`, and
`shortcut.py` (proofs from the factors, Part 2). `python -B -m perp_reference check` rebuilds the
published vectors and compares the bytes.

### `perp_services/`: talking to EVM chains safely

| Module | Role |
| --- | --- |
| `chain_settings.py` | loads one JSON file per chain (`perp_services/chains/local.json`, …) against `chain-settings.schema.json` |
| `chain_view.py` | read-only view of one endpoint; sends nothing, holds no key |
| `endpoint_comparison.py` | reads each value from every endpoint at the same block and returns it only if block hash, timestamp and value agree; otherwise `endpoints_disagree` |
| `transaction_sender.py` | the one sender: gas limit (estimate plus a quarter, at least 200,000 more), price, nonce, replacement, "sent, outcome unknown" |
| `sending_chains.py` | accepts only the local chain or a chain listed in `configurations/checked-chains.json`, unless the user opts in with `--non-local-chain-id` |
| `aggregator.py` | records many miners' commitments in one `recordLeaves`; it is never trusted |
| `private_keys.py`, `request_deadline.py` | key-file signer; a whole-request deadline for the loopback services |

### `perp_miner/` Python: the EVM worker

- `mine_epoch.py`: mines one epoch with its own transactions.
- `keep_mining.py`: `mine_epoch.py` kept going. It proves the previous epoch while computing the
  next, sends a proof in `mine` together with due collections and, when timing allows, the next
  commitment; `status` and `stop` print one JSON line.
- `worker_state.py`: the worker's state file, lock and stop request (`WorkerDirectory`).
- `mine_through_aggregator.py`: commits through an aggregator and checks its own inclusion from
  the chain's `LeavesRecorded` events.
- `build_artifacts.py`, `artifact_checks.py`, `artifact_index.py`: build the C miner for each
  platform and run the vector, resume and benchmark checks.

### What could go wrong

- **An RPC outage loses an epoch (P1, fixed).** `keep_mining.py` used to count three HTTP 429s
  as a simulation refusal and delete the epoch's work. Only a refusal by the mine in simulation
  now counts. Guarded by `tests/test_perp_miner_keeps_mining.py` and
  `tests/test_perp_transaction_sender.py::test_a_refusal_in_simulation_is_named_by_the_mines_code`.
- **A lying endpoint.** `tests/test_perp_endpoint_comparison.py::test_a_true_block_hash_beside_a_false_balance_is_reported_and_no_value_is_returned`.
- **A flooding aggregator client.** `tests/test_perp_aggregator.py::test_a_flood_from_one_source_is_refused_at_the_bound_with_relayer_limit_reached`.
- **Two workers in one directory.** `tests/test_perp_miner_worker_state.py::test_one_worker_holds_the_lock_and_another_is_refused_with_its_pid`.
- **Mining on an unchecked chain.** `tests/test_perp_sending_chains.py`.
- **Open (low):** P2 (a crash between sending a commitment and saving state), P3 (a malformed
  revert payload crashes the worker), P4 (trusting the endpoint's transaction hash), P5 (no
  timeout on `perp-miner` calls), P6 (address parsing accepts whitespace).
- **README drift.** `tests/test_readme.py` checks that a test exercises every README command.

Run the suite with `uv run python -B -m unittest discover -s tests -v`.

---

## 14. Tips, roots and program recipients

These are optional extensions; the direct, untipped path above is the default.

- **Tips.** A recipient may pay part of its reward to whoever does the transactions for it.
  `GLOSSARY.md` separates the **reward recipient**, the **sponsor** (who pays fees, and gains no
  right to change the route) and the **open payee** (pay the logical submitter). The tip is
  bound into the commitment (`tip_commitment`), capped at one epoch budget
  (`require_tip_bound`), and authorized by the recipient: as the payer, as a co-signer, or by an
  Ed25519 signature checked through the precompile (`precompile_authorized` in
  `admission.rs`). Collection pays `min(tip, reward)` to the payee and the rest to the
  recipient (`settle`, `Route::Tipped`).
- **Roots (ADR 0002).** Many commitments can be recorded under one Merkle root
  (`record_native_root`, `record_native_leaves`, up to 16 leaves), with full-depth paths of up
  to 24 siblings staged across transactions (`begin_native_root_path`,
  `write_native_root_path`), because 24 siblings do not fit in one 1,232-byte transaction.
- **Program recipients (ADR 0001).** A PDA has no key to sign consent before work, so it
  creates a Mine-owned **pre-work consent receipt** with `invoke_signed`
  (`authorize_native_pda_work` in `instructions/pda_prework.rs`).

### What could go wrong

- Tips paid without consent: `native_lifecycle.rs::native_recipient_authorized_tip_and_route`,
  `native_pda_tip_handoff_authorizes_exact_recipient_and_preserves_atomic_routes`.
- Roots: `native_roots.rs` (all three tests).
- S-1 hits the tipped route too (the payee's current owner); the fix covers both routes.

---

## 15. The r3 coin: release v1.1.0-devnet

### What r3 is

Release **v1.1.0-devnet** creates a new devnet currency, **r3**, which is CORE (on-chain name "Coremine Devnet r3",
symbol `CMR3`), in
which **50% of the total supply is a team allocation and 50% is publicly mined**. This is the
devnet r3 test profile (50/50), not the final allocation: the final (mainnet) split is 15% team and
35% investors, both vesting in proportion to public emission, and 50% public mining.

The public mining schedule is the devnet profile's, unchanged:
- epoch budget 1,000 CORE (6 decimals);
- era length 3,500;
- 76 eras;
- work window 900 s and proof window 1,800 s;
- `T = 20,000,000`.

The first coin, r2, stays on chain as history; a currency's parameters can never change, so a
new split needs a new currency.

### The mechanism: the existing airdrop, used once

No new minting path is needed. The Gate's creation-time allocation (Part 7) already reserves
`airdrop_ceiling` next to the mined lifetime, and

```
total supply cap = mined_lifetime + airdrop_ceiling
```

r3 sets `airdrop_ceiling = mined_lifetime` and makes the Merkle tree **one leaf**: the leaf
paying the full ceiling to the team wallet `4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT`.

Why one leaf works:
- With one leaf, the root *is* the leaf (`leaf_v3`), the path is empty and the position is 0.
- In `root_from_v3`, an empty path returns the leaf unchanged, and `position >> 0 == 0`
  requires position 0.

The pieces, in order:
- **The profile.** `solana/tools/team-allocation.ts` writes it (`configs/devnet-r3.json`). It
  first prepares the profile without an allocation, to learn the mined lifetime and the
  currency and mint addresses, then sets the ceiling and the root.
- **Creation.** The currency is created with `create_currency_v3`.
- **The claim.** It goes through the Mine's `claim_native_airdrop` and the Gate's
  `claim_airdrop_v3`; `solana/tools/claim-allocation.ts` sends it. Anyone may pay for it, but
  the coins go only to the team wallet's associated token account, and the permanent receipt
  allows one claim.

The r3 addresses are PDAs of the founder, the identity and the genesis, so they are known before
creation:
- currency `GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT`;
- mint `BzsSoS7UgKxDAu2nm9yo8JVou2BtyzZPxymRGtKFDaes`.

### The numbers

```
mined_lifetime  = 3500 × Σ_{era=0}^{75} (1,000,000,000 >> era)
                = 3500 × 1,999,999,987
                = 6,999,999,954,500 base units   (6,999,999.9545 tokens)
airdrop_ceiling = 6,999,999,954,500 base units   (6,999,999.9545 tokens, to the team wallet)
total cap       = 13,999,999,909,000 base units  (13,999,999.909 tokens)
```

The total is far below the u64 limit (`18,446,744,073,709,551,615`), so creation's overflow
check passes.

### The program changes

1. **Allocations never expire.** Before r3, `claim_native_airdrop` (and its staged form) refused
   once `seeded_count > era_length`, that is, once the second era's first epoch was seeded.
   - An unclaimed team allocation would then be forfeited for good.
   - The smallest change that allows "claimable at any time" removes that one condition.
   - The claim stays bounded by the ceiling, by one receipt per recipient and by
     `earliest_start`.
   - (The EVM `CoreToken` keeps its first-era window.)
2. **G-1.** `create_currency_v2` stores `earliest_start = max(earliest_start, now)`, and the Gate's
   `initialize_supply_v2` does the same with its own clock. Both run in the same transaction,
   so the Mine's post-CPI equality check still holds.
   - The Gate's clock ceiling now counts from the real launch. One hour after creation it
     allows 4,000 tokens (four 900-second windows), not the whole lifetime.
   - On the client side, a currency created after its profile's earliest start differs from
     the prepared prediction in exactly that field. `createdCurrencyAdmissionV1` in
     `solana/client/deployment.ts` accepts a later start and nothing else, and
     `tools/deployment-manifest.ts` pins the created currency with it.
3. **S-1.** Reward collection binds token accounts by their canonical ATA address, not by their
   current owner field (Part 8).

### Deploying it

`solana/tools/devnet-r3.sh` is the coordinating machine's runbook: `verify`, `upgrade`,
`currency`, `claim`, `manifest`, or `all`.
- **What it does:** it checks the built bytes against `deployments/devnet-r3-release.json`,
  upgrades both programs in place, creates r3, claims the team allocation and writes the
  worker manifest.
- **`--dry-run`** sends nothing.
- **`--rehearse <dir>`** runs everything against a local validator that copies devnet: its
  feature set, token programs and the deployed programs.
- **No keys are printed.**

### The trust implication

The team controls half of the supply, and it claims all of it at once. Mining releases its half
slowly. Era 0 (at least about 36.5 days) mines at most 3,500,000 tokens, which is 50.0000003% of
the mined lifetime. So right after era 0 the team would hold at least about two thirds of all
tokens in existence (6,999,999.95 of about 10,499,999.95), and only after all paying eras does
its share approach one half. Whoever holds the team wallet's key holds that power. **For mainnet
the team wallet should be a multisig**, with a published vesting and spending policy
(production gaps §10). On mainnet the team share is 15% and vests with mining instead.

### What could go wrong

- **A leaf that does not match the claim** (wrong amount, mint, decimals or wallet) can never be
  claimed: the ceiling stays reserved and unmintable. `team-allocation.ts` recomputes the
  leaf from the prepared addresses, and `devnet-r3.sh` refuses a recomputed profile that
  differs from the committed one. The test is `tests/team-allocation.test.ts`.
- **The split, the claim and mining together:** `solana/programs/solana/tests/team_allocation.rs`.
  - `creation_splits_the_total_supply_half_team_allocation_half_mined` checks the 50/50
    ceilings and the anchored start in both programs.
  - `the_team_claims_exactly_the_ceiling_once_right_after_creation_and_mining_adds_only_its_schedule`
    checks four things: a wrong amount is refused, the exact ceiling is minted once, a second
    claim is refused, and one genuine mined epoch adds only its budget, so supply stays within
    `mined_lifetime + airdrop_ceiling`.
- **No expiry:** `native_airdrop.rs::airdrop_stays_open_after_the_first_era_and_on_any_later_clock`,
  `staged_complete_proof_rechecks_open_time_and_stays_open_after_the_first_era`, and the client
  scenario `airdrop_client.rs::durable_v3_airdrop_classic_completes_a_claim_begun_after_the_first_era`.
- **The anchored pin:** `tests/deployment.test.ts` ("a currency created after its profile's
  earliest start is admitted with the anchored start, and nothing else").

---

## 16. Trust, and what stands between devnet and mainnet

Pulling the threads together (`docs/solana-production-gaps.md`, `docs/releases/v1.1.0-devnet.md`):

| Gap | Why it matters |
| --- | --- |
| The modulus | RSA-2048 rests on a 2001 promise that its factors were destroyed; the alternative is an MPC ceremony |
| An external audit | only internal reviews so far |
| Final programs | until the upgrade authority is set to none, its holder can change what the programs do |
| Compute headroom | 88.7 % of the limit in the heaviest step; qualify `--arch v3` before SIMD-0500 activates |
| The team allocation | on devnet r3 the team controls half the supply (final: 15%, vesting with mining); mainnet needs a multisig and a published policy (Part 15) |
| Epoch rent | no sweeper; about 2.03 M lamports per epoch stay locked |
| Keyed RPC | public RPC halves the epoch cadence |
| Token metadata | wallets show "Unknown token" |
| Key management, monitoring | production gaps §4 and §6 |

The review's verdict on novelty: the Wesolowski verifier as a resumable multi-transaction state
machine on Solana has no public precedent the reviewer found; fixed, lottery-free emission split
equally among proofs is uncommon. The cryptography itself is known and applied with care.

---

## Appendix A: redo the arithmetic

Every number in Parts 2, 3, 6 and 15 can be checked with plain Python:

```python
N, g, T, l = 11 * 23, 4, 10, 7
y = g
for _ in range(T):
    y = y * y % N
assert y == 234 and pow(g, pow(2, T, 110), N) == 234          # the trapdoor shortcut
r, q = pow(2, T, l), 2**T // l
pi = pow(g, q, N)
assert (r, q, pi) == (2, 146, 202)
assert pow(pi, l, N) * pow(g, r, N) % N == y                  # the Wesolowski check
assert min(y, N - y) == 19                                     # canonical form
assert pow(2, 20_000_000, 7) == 4                              # a real-T residual

B, H = 1_000_000_000, 3500
lifetime = H * sum(B >> era for era in range(76))
assert lifetime == 6_999_999_954_500
assert 2 * lifetime == 13_999_999_909_000                      # r3 total cap
assert B // 7 == 142_857_142 and B - 7 * (B // 7) == 6        # equal split and dust
assert 1 + -(-64 // 3) + 1 + 2 * 32 + 1 == 89                  # verifier steps
assert 1 + -(-1168 // 256) + 89 + 1 == 96                      # proof inclusions
```

The same `lifetime` formula reproduces the PRRP figure in `docs/native-solana.md`
(`B = 41,666,666,666`, `H = 3500` gives 291,666,666,602,500).

## Appendix B: where to read next

- `README.md`: install, deploy and mine commands.
- `docs/native-solana.md`, `docs/native-token-gate.md`, `docs/native-solana-client.md`: the
  Solana programs and client in depth.
- `docs/solana-verifier-feasibility.md`: how the verifier's cost was measured.
- `docs/game-integration.md`: using CORE in a game.
- `docs/reviews/2026-10-21-independent-review.md`: the findings referred to above (S-1, G-1,
  T-1 to T-6, P1 to P7, C1, C2).
- `docs/adr/0001-native-pda-prework-authorization.md`, `docs/adr/0002-staged-native-commitment-membership.md`.
- `docs/solana-devnet-runbook.md`: the devnet deployment, step by step.
- `perp_miner/README.md`: the miner's commands, calibration of `T` and the margin rules.
