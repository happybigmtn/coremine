# FV-STATUS: Kani proofs for the Coremine claim-gas change

Branch `crypto/claim-gas-kani-20261027`, based on `crypto/claim-gas-20261027` @ `fc02629` and merged up to `1248a9e` (the verifier, helper, native and admission sources are byte-identical to `fc02629` apart from program IDs; `check-drift.py` is in sync at 35 items). Devnet read-only evidence proves the current program IDs executable under founder authority; it does not prove that `1248a9e`, or any other exact source binary, is the deployed version.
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
  arithmetic is proved for the whole chain at 8 exponent bits, and as an inductive step (base case plus step, which covers every length) at 64 bits (the 128-bit step and the whole-chain proofs at 16, 32 and 64 bits timed out or are unfinished, see the table); the production **phase
  machine** is proved with the exact production constants (64 rounds, 3 per step, 256 bits, 8 per
  step, work at most 256, STEPS = 56).
* A per-position loop of 256 iterations is replaced, in the production-constant harnesses only, by an
  endpoint check justified by `bit_index_fails_exactly_at_or_past_the_width` (monotone). The loop is
  exercised in the exponent-vector and small-modulus harnesses.

## Results (host miner-06, Kani 0.68.0 / CBMC 6.11.0, `nice -n 19`, 900 s per harness)

PASS unless stated. "Bounds" are what the solver actually covered; everything else is symbolic. All run on
miner-06 only (never miner-01/02/09), logs in `/root/fv/coremine-fv*/logs*` on that host.

### Harness 1: batched Straus verifier phases (`src/proofs_verifier.rs`)

| Harness | Result | Bounds |
|---|---|---|
| phase_machine_step_prod_constants | PASS 9 s | production constants (64 rounds, 3/step, 256 bits, 8/step, work <= 256); any phase, counters under the invariant |
| retired_and_unknown_phases_cannot_advance | PASS 3 s | any phase value |
| verified_proof_rejects_every_step | PASS 4 s | any state with verified set |
| begin_only_from_bind_unverified | PASS 2 s | any state |
| oversized_or_zero_batch_is_refused | PASS 5 s | any batch size |
| default_schedule_is_exactly_56_steps | PASS 24 s | exactly the production schedule: 1 bind + 22 primality + 1 residual + 32 combined |
| rank_is_bounded_so_every_schedule_terminates | PASS 2 s | any state under the invariant |
| sequence_number_blocks_replay_and_skip | PASS 7 s | any sequence numbers (no replay, no skip) |
| initial_state_satisfies_invariant | PASS 2 s | |
| bit_index_fails_exactly_at_or_past_the_width | PASS 2 s | justifies the endpoint check used in the production-constant harnesses |
| obs_in_memory_state_not_unchanged_on_final_mismatch | PASS 4 s (should_panic) | records observation O1 |
| straus_chain_computes_pi_l_times_g_r_universal_eb8 | PASS 224 s | whole chain, all moduli, 8 exponent bits |
| straus_chain_base_case_accumulator_is_one | PASS 2 s | |
| straus_chain_inductive_step_universal_eb64 | PASS 467 s | inductive step (any chain length), all moduli, 64-bit exponent words |
| straus_chain_inductive_step_universal_eb128 | **TIMEOUT** 900 s | re-bounded to eb64 above |
| straus_chain_computes_pi_l_times_g_r_universal_eb16 / _eb32 / _eb64 | **TIMEOUT** 900 s | re-bounded to eb8 whole-chain plus the inductive step (eb16 was added as an intermediate bound and also timed out) |
| straus_matches_repeated_multiplication_eb2_n9 / _eb3_n15 | PASS 60 s / 107 s | concrete modulus 9 / 15, 2 / 3 exponent bits (cross-check) |
| straus_matches_sequential_sqmul_eb3_n9 / _eb4_n15 | PASS 91 s / 136 s | square-and-multiply reference |
| interleaved_multiply_equals_two_sequential_multiplies_n9 / _n15 | PASS 3 s | |
| final_verify_rejects_every_wrong_result_eb3_n15 | PASS 78 s | every wrong result is rejected, N = 15, 3 bits |

Coverage of "batched equals sequential": proved over exponent vectors for all moduli at 8 bits (whole
chain) and for any length at 64-bit steps (induction); numerically for N = 9 and 15 at 2 to 4 bits. **The
256-bit production width is not solver-sized**; the argument for it is the inductive step plus the
production-constant phase machine, not a direct proof at 256 bits.

### Harness 2: register_helper / revoke_helper binding (`src/proofs_helper.rs`)

Fully symbolic: u32 addresses (injective packing), i64 clock, u64 counters, arbitrary record fields.

| Harness | Result |
|---|---|
| check_helper_accepts_exactly_valid_helpers (exact iff) | PASS 2 s |
| missing_helper_rejected_by_begin_and_admit / wrong_helper_... / expired_helper_... | PASS 2 s / 3 s / 4 s |
| negative_clock_rejected_not_wrapped | PASS 2 s |
| revoked_helper_rejected_by_begin_and_admit (non-recipient revoke and double revoke refused) | PASS 9 s |
| helper_for_one_recipient_or_currency_does_not_authorize_another | PASS 3 s |
| admit_by_non_recipient_always_needs_authority | PASS 5 s |
| register_helper_terms_are_bounded (expiry <= 30 days, max_claims > 0) | PASS 4 s |
| used_counter_never_overflows / used_never_exceeds_max_claims | PASS 3 s / 3 s |
| quota_sequence_accepts_exactly_max_claims | PASS 13 s (6 attempts, unwind 8) |
| admit_does_not_consume_quota_by_design | PASS 3 s |
| f1_payer_equals_recipient_needs_no_helper_documented | PASS 5 s |
| begin_refuses_only_the_zero_recipient_before_helper_logic | PASS 3 s |

**Security F1 (payer == recipient needs no helper) is documented, not fixed**, as asked.

### Mainnet vesting prototype (`src/vesting.rs`, `src/proofs_vesting.rs`)

15/35/50 three-class model (`supply8` for the solver, the identical macro body as `supply64`). The u8 runs
that finish are the strongest; where the unrestricted u8 harness timed out, the 6-bit and 4-bit twins
(all values <= 63 / <= 15, same code) passed. "Inductive" means: any state satisfying the invariant,
one operation, invariant holds after.

| Harness | u8 (unbounded) | 6-bit (<= 63) | 4-bit (<= 15) |
|---|---|---|---|
| creation_mints_no_team_or_investor_coins (needs T + I == P) | PASS 5 s | PASS 7 s | PASS 7 s |
| vesting_invariants_are_inductive (mine / claim team / claim investor; refused leaves state untouched) | **TIMEOUT** | PASS 164 s | PASS 9 s |
| vested_cap_rounds_down_pro_rata (floor, within 1 unit) | PASS 418 s | PASS 30 s | PASS 7 s |
| vested_cap_is_monotone_in_mining | **TIMEOUT** | PASS 52 s | PASS 6 s |
| claim_beyond_vested_is_refused | **TIMEOUT** | PASS 114 s | PASS 9 s |
| full_vesting_equals_each_allocation (total = 2P) | PASS 172 s | PASS 12 s | PASS 8 s |
| classes_vest_in_proportion_within_rounding | **TIMEOUT** | PASS 135 s | PASS 7 s |

Also: vested_cap_refusal_order_full_width PASS 6 s (u64 refusal order), vested_cap_formula_is_identity_8bit
PASS 13 s (50/50 identity), general_formula_bounded_and_monotone_6bit PASS 23 s,
split_refuses_oversubscribed_shares PASS 18 s, split_conserves_the_vested_amount_u4_two_shares PASS 19 s.
**TIMEOUT** (kept as evidence, re-bounded as above): vested_cap_formula_is_identity_16bit,
general_formula_bounded_and_monotone_12bit, split_conserves_the_vested_amount_u16 and _u8 (900 s each).
The u64 width is covered by tests, not the solver (symbolic 64-bit multiply and divide do not finish).

### Cargo tests (miner-06, `work-vest` copy)

`cargo test` and `cargo test --features mainnet-vesting` both: 10 passed, 0 failed.

## Observations (no real bug found)

* **O1.** The doc claim "state unchanged on failure" is false in memory: `combined_step` stores
  `processed_bits = 256` before the final compare. Not exploitable: callers use `?` and the runtime rolls
  the account back. Proved by `obs_in_memory_state_not_unchanged_on_final_mismatch`.
* **O2.** `admit`'s helper is not bound to `begin`'s payer. **Verdict: not exploitable** (details in "O2 verdict" below, with tests).
* **O3.** A revoke or expiry between begin and admit blocks helper admission; the recipient can still admit.
* **O4.** Re-registering a helper resets `used` (recipient-signed only).
* **F1.** payer == recipient needs no helper (partially mitigated, documented, not fixed).

## Plan: vesting for team and investors on mainnet (final rule, G 2026-10-27 12:42 ET)

**Decided STRICT (G, relayed 1:29 PM ET, decided 1:26 PM ET):** vesting is `floor(alloc * mined_total / P)` on claimed supply with **no schedule-end true-up**; any never-released remainder stays unminted. The true-up alternative is **rejected** (see (4)).

G's final allocation rule: **15% team / 35% investors / 50% public**. When X% of the public share has
been mined, X% of the team share and X% of the investor share are vested. Neither team nor investor
coins are minted at creation on mainnet; there is no separate cliff or linear schedule for investors.
Devnet CMR3 is unchanged (the in-place upgrade keeps its pre-minted team half), and nothing here touches
the devnet deploy branch or any mainnet state. Earlier 11:44 ET version was 50/50 team/public; it is the
special case `investor_alloc = 0`, `team_alloc = public_alloc`, which is what Bend's receipt 35d6a5c models.

In base units, with `P = mined_lifetime` (public, 50% of max supply), `T = 0.3 * P` (team, 15% of max
supply), `I = 0.7 * P` (investors, 35%), `T + I = P`, max supply `M = P + T + I = 2P`, and
`mined = supply.mined_total`:

* `team_vested(mined) = floor(T * mined / P)`, `investor_vested(mined) = floor(I * mined / P)` (u128 math).

### What r3 does today (read from the deployed tree, `1248a9e`; logic identical to `fc02629`)

* `create_currency_v3` CPIs the Gate's `initialize_airdrop_v3(genesis, root)`; the root is one Merkle leaf
  paying the team wallet `airdrop_ceiling` (r3 sets it equal to `mined_lifetime`).
* `claim_native_airdrop` -> Gate `claim_airdrop_v3` / `issue_claim_v3` mints the **whole** ceiling at once
  (`solana/programs/solana/tests/team_allocation.rs`). `airdrop_ceiling` is therefore a pre-mint allowance. This is the pre-mint
  behind Bend's 6 expected mismatches.
* `mint_mined` mints public rewards bounded by the clock ceiling and `mined_lifetime`; the Mine's create path
  (`instructions/native.rs`, `lifetime` check) requires `mined_lifetime + airdrop_ceiling <= u64::MAX`.

### (a) Mint authority

Stays the **supply PDA** `["native-supply", currency]` owned by the Gate, exactly as in r3. Vested shares
are minted only by Gate instructions that sign with that PDA (`mint_mined` for the public, the new
`claim_vested` for team and investors). No external minter, no freeze authority, no authority-transfer
instruction; the mainnet test suite must assert `mint.mint_authority == supply PDA` after creation and
that `mint.supply() == 0`.

### (b) Where vesting is computed and enforced

In the Gate, in one new **permissionless** instruction `claim_vested(amount)` (pull model). Not per
claim or per collect: `mint_mined` already increments `supply.mined_total` on every reward, so the vested
cap is a pure function of an existing counter and a miner's claim gains **no** extra account, CPI or
compute (important for the claim-gas change, `docs/native-claim-gas.md`). `claim_vested` computes
`cap = floor(alloc_cap * supply.mined_total / supply.mined_lifetime)` in u128, requires
`minted + amount <= cap` (else `OverClaim`; checked in the division-free form
`(minted + amount) * mined_lifetime <= mined_total * alloc_cap`), checks `mint.supply() == mined_total +
team_minted + investor_minted` before, mints with the supply PDA signing, and re-checks the exact
`+amount` on the mint and destination after (the conservation pattern of `issue_claim_v3`). The
rejected alternative is minting the team/investor delta alongside every reward: an extra `mint_to` CPI and
two hot writable accounts on every claim, plus per-claim rounding.

### (c) Accounts and PDAs

* `NativeVestAllocation`, PDA seeds `["native-vest", supply, class]` with `class = 0` team, `1` investor
  (a separate account type so every `NativeSupply` byte and discriminator is unchanged, as r3 did for the
  airdrop). Fields: `currency, supply, mint`, `class: u8`, `alloc_cap: u64` (`T` or `I`),
  `minted: u64` (class total minted, starts 0), `beneficiary: Address` (team: the treasury owner; investors:
  zero when a root is used) and `root: [u8;32]` (investors: Merkle root of recipients; team: zero), `bump`.
  Created in `create_currency` under the flag with `minted = 0`; creation requires `T + I == P`
  (refusal `AllocationNotPublic`) and `P > 0`.
* Investors with many recipients: a per-recipient permanent receipt PDA
  `["native-vest-claim", allocation, recipient]` with `leaf_cap: u64` and `minted: u64`. The leaf is
  `hash(genesis, currency, mint, recipient, leaf_cap, decimals)` (same domain binding as `leaf_v3`). Each
  recipient vests pro rata, `floor(leaf_cap * mined_total / mined_lifetime) - receipt.minted`, with the
  class cap enforced as well. The sum of leaf caps must equal `I`; that cannot be checked on chain from a
  root, so the profile tool verifies and publishes it, and a root that over-commits can only starve the last
  claimers: the class cap still bounds total minted.
* Who can claim: **anyone may pay and submit**; the coins can only go to the beneficiary's (or leaf
  recipient's) token account, so there is no theft vector and no signer requirement on the recipient.
* All counters u64 on chain, all products u128.

### (d) Rounding and invariants

Rounding is always **down** (floor). Dust is not lost: at `mined_total == mined_lifetime` the cap is
exactly `alloc_cap`. At all times, enforced by the only two mint sites:

* `team_minted <= floor(0.15 * M * mined / P)` i.e. `team_minted * P <= T * mined`,
* `investor_minted <= floor(0.35 * M * mined / P)` i.e. `investor_minted * P <= I * mined`,
* `team_minted + investor_minted <= mined_total` (so non-public <= 50% of everything minted),
* `mined_total + team_minted + investor_minted <= P + T + I = M`.

Inductive: `mint_mined` only raises `mined_total` (caps only grow); `claim_vested` can raise a class only to
its cap. On-chain defence in depth: the division-free product check and the mint-supply equality.
**Proved** (Kani, `src/proofs_vesting.rs`, u8 amounts from the same macro body as the u64 code):
`vesting_invariants_are_inductive`, `vested_cap_rounds_down_pro_rata`, `vested_cap_is_monotone_in_mining`,
`claim_beyond_vested_is_refused`, `full_vesting_equals_each_allocation`,
`classes_vest_in_proportion_within_rounding`, `creation_mints_no_team_or_investor_coins`. At u64 width:
`profile_15_35_50_random_sequences_keep_the_invariants_at_u64` and boundary tests.

### (e) What to remove from the genesis / airdrop path (under feature `mainnet-vesting`)

* `create_currency_v3`: drop the `airdrop_root` argument, the `InitializeAirdropV3` CPI and the `airdrop`
  account; add `initialize_vest` for the two allocation accounts. Creation must leave `mint.supply() == 0`.
* `SupplySchedule.airdrop_ceiling` and `NativeSupply.airdrop_ceiling` (a pre-mint allowance today): replace
  by `team_alloc` and `investor_alloc` with `team_alloc + investor_alloc == mined_lifetime`. The Mine's
  `native.rs` lifetime check becomes `mined_lifetime + team_alloc + investor_alloc <= u64::MAX` (max supply).
* Compile out, or return `AirdropDisabled` from, `initialize_airdrop_v3`, `claim_airdrop_v3`,
  `begin_airdrop_proof_v3`, `append_airdrop_proof_v3`, `claim_staged_airdrop_v3`, `close_airdrop_proof_v3`
  and the Mine's `claim_native_airdrop`; `NativeAirdropV3` / `NativeAirdropClaimV3` become unused.
  Nothing may be able to mint a non-public coin except `claim_vested`.
* Replace the team test "claims the whole ceiling at creation" with: creation mints 0; `claim_vested(1)`
  at `mined_total == 0` is refused; after one epoch the vested amounts equal the formula.

### (f) Replacing `solana/tools/team-allocation.ts` (described only, not built)

Today it writes a 50/50 profile whose single Merkle leaf pays `minedLifetime` to one `--team` address and
sets `airdropCeiling = minedLifetime`. The replacement (`vesting-profile.ts`, v2) would: take `--profile`,
`--team <address>` and either `--investor <address>` or `--investors <recipients file>`; **set
`airdropCeiling = 0` and `airdropRoot = 0x00..00`** (no creation-time allowance); compute `teamAlloc =
0.3 * minedLifetime` and `investorAlloc = minedLifetime - teamAlloc` and refuse unless they are exact
(minedLifetime divisible by 10); for an investor list compute each `leaf_cap` from basis points, refuse
unless the caps sum to `investorAlloc`, and output the Merkle root and each recipient's leaf, position and
path; derive and print the two `["native-vest", supply, class]` PDAs and the receipt PDAs; write the
profile and a separate allocation manifest; sign and send nothing. All percentages, the recipient list and
the kept share stay G's (placeholders: 30/70 within the non-public half, list file path, kept range).

### Status

**Prototype only.** The rule, invariant proofs and Bend differential live in the FV crate
(`vesting.rs`, feature `mainnet-vesting`). Nothing is wired into `token-gate` or `solana`, nothing is
deployed, and the devnet deploy branch is untouched. Wiring is a separate mainnet-only change after G
confirms the placeholders.

## Bend differential

Reference: `happybigmtn/bendgames`, branch `coremine-economy`, commit `35d6a5c` ("Add the vesting and
emission differential receipt"), `economy/receipts/receipt-vesting-2026-10-27.json` (schema
`vestdiff-receipt/1`; model spec at `68a9c3c`). Found and read; vectors copied verbatim into
`vectors/bend-35d6a5c/` (pinned by `SHA256SUMS`). `coremine-rewards` (`b18e8ae`, reward split) is a
different model and not used. **This receipt is the 50/50 model.** Bend is moving it to 15/35/50 by 2 PM
(order g-7ae77b9b819b); when that receipt lands, replace `vectors/bend-35d6a5c/` with it and re-run (the
harness currently asserts 68 + 9 cases).

77 cases = 68 emission + 9 team allocation (3 specs x zero / mid / end stage). A case matches when this
crate's output equals Bend's.

| Rule | match | mismatch |
|---|---|---|
| **Before**: r3, team half minted at creation (`Rule::MintAtCreation`, default build) | **71 / 77** | **6**: `small-5-2-zero`, `small-5-2-mid`, `small-3-3-zero`, `small-3-3-mid`, `small-1-4-zero`, `small-1-4-mid` (team balance 16/12/4 vs Bend's 0/10, 0/6, 0/2) |
| **After**: vest with mining, 50/50 (`Rule::VestWithMining`, `--features mainnet-vesting`) | **77 / 77** | **0** |

The 71 are identical under both rules (68 emission + the three `end` stages). Under the vesting rule the
whole Bend line is compared: `claimable`, `vested_shares`, `kept_vested`. The "before" column reproduces the
r3 binary's recorded `r3_team` for every case.

**15/35/50 against the current receipt.** Bend's stage sizes (public 16, 12, 4) do not divide into 3/10, so
the 9 stages are scaled by 10 and run through the three-class state machine with team = 0.3 P and
investors = 0.7 P: at every stage `team_vested + investor_vested` equals Bend's `vested_team x 10`
**exactly**, in exact 3:7 proportion (test `profile_15_35_50_matches_bend_aggregate_and_splits_3_to_7`,
9 / 9, so 77 / 77 with the 68 emission cases). Unscaled, floors lose at most one unit per class and nothing
at the zero and end stages (`profile_15_35_50_rounding_is_down_within_one_unit_per_class`). This is a
consistency check on the aggregate, not Bend's own 15/35/50 reference, which does not exist yet.

## Answers to the 12:57 ET plan questions (code refs are to this worktree = deployed tip `1248a9e` logic)

Paths: Mine = `solana/programs/solana/src/`, Gate = `solana/programs/token-gate/src/`.

### (2) "Public mined": admitted supply or claimed supply? **Claimed (= minted) supply.**

* **The only supply counter on chain is the minted one.** `NativeSupply.mined_total` (Gate `state.rs:23`) is
  written at exactly one place, `mint_mined` (Gate `instructions.rs:117-133`): `after = mined_total + amount`,
  required `<= mined_ceiling(now)` and `<= mined_lifetime` (`:128`), stored (`:133`), then `mint_to_checked`
  (`:140`). The Mine mirrors it in `NativeCurrency.mined_total` (`state/native.rs:39`), written at
  `settlement.rs:154-162` and cross-checked equal to the Gate's after the mint (`settlement.rs:181`). Both
  use `checked_add` only, so the counter is **monotone non-decreasing**, bounded by the clock ceiling
  (`emission.rs:82`) and by `mined_lifetime` (`emission.rs:68`).
* **"Admitted" is not a supply.** `NativeClaim.admitted` (`state/native.rs:116`, set at `native.rs:704`) is a
  per-claim kind flag (1 whole, 2 tipped), not an amount. The only admitted aggregate is
  `epoch.count` (`native.rs:695`), a number of claims. Its reward is `epoch.budget / epoch.count`
  (`settlement.rs:117-118`), so what an admission is worth is not known until the epoch is final
  (`settlement.rs:109`), and admitted-but-never-collected claims mint nothing.
* **Manipulation.** Counting admissions would let sybil admissions (cost: one proof each) advance vesting
  against coins that are never minted (the claim is not collected, or the epoch seeds nothing), so team and
  investors could end above X% of what the public really got. Counting minted supply cannot be pushed up:
  an attacker's collections only mint what the schedule already allowed (`settlement.rs:159`), so vesting
  can run no faster than emission. What an actor can do is **delay** collecting (or collect for someone
  else, `native.rs:852` lets the payer differ from the recipient), which only delays or advances the same
  already-allowed mint; delay is conservative for the lab. Recommendation: **`supply.mined_total` (Gate)**,
  read by `claim_vested` in the same program that holds the counter; require it equals the Mine's counter.

### (3) How the vest mint works and where each share is held

* `create_currency` (mainnet profile) mints **nothing**: `mint.supply() == 0` after the transaction (add as a
  hard `require!` and as a test). The mint authority stays the supply PDA `["native-supply", currency]`
  (`mint::authority=supply`, Gate `instructions.rs:201`); the only mint calls are `mint_mined` and the new
  `claim_vested`, both Gate instructions that the supply PDA signs.
* `claim_vested` is permissionless (anyone pays). Coins do **not** sit in a vesting account first: unvested
  coins do not exist (an unminted share is a counter, `alloc_cap - minted`, not a balance), and a vested coin
  is minted straight into the beneficiary's token account, bound by its canonical associated token
  address, the pattern already used at `native.rs:874` and Gate `airdrop.rs:148`. A PDA-owned vault in
  between adds a second transfer and a custody point and no extra safety, because the cap is enforced at mint.
* **Team (15%)**: one `NativeVestAllocation` PDA `["native-vest", supply, 0]`, `beneficiary` fixed at creation
  (the lab treasury, ideally a multisig); mints go to its ATA.
* **Investors (35%), terms undecided; options (all use the same class cap, so none can exceed 35%):**

| Option | Held as | Pros | Cons |
|---|---|---|---|
| **A. Pooled** | one class PDA `["native-vest", supply, 1]`, `beneficiary` = an investor pool wallet (multisig); lab distributes | smallest change, no per-investor data on chain, terms can stay off chain until decided | custody by the pool wallet; the program enforces only the class total |
| **B. Merkle root** | class PDA with `root` plus per-recipient receipt PDA `["native-vest-claim", class_pda, recipient]` (`leaf_cap`, `minted`); leaf hash binds genesis, currency, mint, recipient, cap | investors self-claim pro rata, no custody, verifiable | the root is immutable once created, so the list and caps must be final before the mainnet currency exists; proofs cost compute (`airdrop.rs` pattern) |
| **C. Per-investor PDAs** | N class PDAs `["native-vest", supply, 1, investor]`, each with its own cap | simplest on chain, no Merkle code, individually auditable | N accounts created at setup (rent), the list is fixed at creation, and `sum(caps) == I` must be checked at creation |

  Recommendation: **A at creation if terms are still open** (lets the list change without a program change),
  **B** if the final list is known before mainnet creation and investors must self-claim. Either way
  `sum(leaf caps) == I` is checked by the profile tool, and the on-chain class cap bounds the total.

### (4) Rounding, sums, and whether everything releases

* **Cumulative, not incremental.** `claim_vested` never accumulates deltas: it computes
  `cap_class(m) = floor(alloc_class * m / P)` from the current counter `m` (u128) and allows
  `minted_class + amount <= cap_class`. A skipped, repeated or reordered claim cannot change the cap, so
  floors never drift (**proved**: `vested_cap_is_monotone_in_mining`, `claim_beyond_vested_is_refused`).
* **Sum.** `cap_T(m) + cap_I(m) <= floor((T+I) * m / P) = m` (floors of parts never exceed the floor of the
  whole), and it falls short of `m` by **at most 1 base unit per class** (`classes_vest_in_proportion_within_rounding`,
  test `profile_15_35_50_rounding_is_down_within_one_unit_per_class`). Hence
  `total_minted(m) = m + cap_T + cap_I <= 2m`, and at `m == P` the three shares are exactly `P`, `T`, `I`:
  total `2P` = max supply (**proved**: `full_vesting_equals_each_allocation`).
* **Does `m` ever reach `P`? Not in general.** Public minting is `epoch.budget / epoch.count` per claim
  (`settlement.rs:117-118`), floored, so each epoch mints `count * floor(budget / count) <= budget`; an
  epoch with `count == 0` mints nothing (`checked_div` by zero is an error, nothing settles); epochs that are
  never seeded or never collected mint nothing. Meanwhile `mined_lifetime = sum(era budgets) * era_length`
  (`emission.rs:68`, 76 eras). So `mined_total < mined_lifetime` for any real run, by at least the sum of
  `budget mod count` plus all uncollected rewards. **Under the strict rule neither share fully releases.**
  At the end the deficit per class is `alloc * (P - m) / P`, i.e. exactly the same percentage as the public
  shortfall.
* **DECISION (G, relayed by rsociety 1:29 PM ET, decided 1:26 PM ET): STRICT.** Team and investors vest
  only `floor(alloc * mined_total / P)` on **claimed** supply (`supply.mined_total`). **No schedule-end
  true-up.** Any remainder that never vests stays **unminted** (total supply ends below `2P` by the same
  factor for all three shares). `claim_vested` therefore needs no clock, no `finalize` instruction and no
  grace period, and the proofs above (cap `<= pro rata share` at all times) hold for the whole life of the
  currency, not only before an end date.
* **Rejected alternative (do not build): schedule-end release.** It would have let each class claim its
  whole `alloc` after `earliest_start + work_window * era_length * 76 + proof_window` plus a grace period
  (`m_eff = mined_lifetime`). Rejected because it pays team and investors 15% and 35% of a supply in which
  the public got less than 50%, breaking "X% mined => X% vests".

### (5) CM-102: what it defines, and whether the plan satisfies it

**What it is** (read-only: edge branch `design/browser-miner-amendments-20261027` @ `99c0901a`,
`.scratch/coremine/issues/102-team-airdrop-unclaimable-until-vesting.md`, map.md line 145; an earlier search
by number alone found only an unrelated records ticket on another branch). **"CM-102: Lock the team
allocation until vesting (P0)"**, a Head of Security finding (CEO g-a091e187fb61). The defect: "Anyone can
trigger the team airdrop claim, and the current code can mint the whole team leaf at once." The deliverable
is a *temporary refusal* in a local candidate based on tag `v1.1.0-devnet`: the team allocation is refused in
the direct, staged and every reachable CPI claim path, "in force for every state until CM-78 replaces it with
enforced vesting; the mere existence of a schedule must not unlock it." Acceptance: the old r3 claim
succeeds, the candidate fails with a named lock error and no receipt or mint change; every CPI path
enumerated; the live devnet pin and deploy stay unchanged; independent review. The ticket itself notes
that the 15/35/50 mainnet target "would also need the lock question answered for the investor share" and
refers that to Crypto (CM-78).

**(b) Is the lock still needed on devnet r3? Yes, if the devnet should behave like the intended
product; it is real, not hypothetical.** The r3 path can pay the whole team leaf before any vesting:
* `claim_native_airdrop` (Mine, `airdrop.rs:52-80`) checks only `now >= currency.earliest_start` and that
  the airdrop domain matches, then CPIs `claim_airdrop_v3`; the staged twin `claim_native_airdrop_staged`
  (`airdrop.rs:138-160`) is the same. The Gate's `issue_claim_v3` (`token-gate/src/airdrop.rs:70-105`)
  checks the Merkle leaf, `receipt.claimed == 0` and `after <= airdrop.ceiling`, then `mint_to_checked`s
  the **whole** amount with the supply PDA signing. There is no vesting or mined-total check.
* The `payer` is any signer (`ClaimAirdropV3AccountConstraints.payer`); the coins go only to the team
  wallet's ATA (`require!(destination.owner() == recipient_address)`), so it is early minting, not theft.
* Proven by the repo's own test: `tests/team_allocation.rs:75-97`
  (`the_team_claims_exactly_the_ceiling_once_right_after_creation...`) claims `MINED_LIFETIME` right after
  creation. The devnet leaf is in `evidence/solana/devnet-r3-20261022/deploy/team-allocation.json` (one leaf,
  position 0, amount 6999999954500). I did **not** query devnet to see whether it was already claimed.
* The descriptor retains the release label `v1.1.0-devnet`, but read-only evidence does not establish
  whether CM-102's exact binary is deployed. The r3 rules described here can mint the team half to the
  team wallet at any time by anyone. It is accepted only because r3 is labelled a 50/50
  test profile. Needed on devnet only if that behaviour must be refused; mainnet must not inherit it.

**(a) On mainnet under this plan: satisfied by construction, for both classes, as long as the airdrop path
is removed as in (e).**
* Creation mints nothing (`mint.supply() == 0`), and the only non-public mint is `claim_vested`, which
  mints at most `floor(alloc * mined_total / P) - minted` per class. At `mined_total == 0` the cap is 0, so
  "unclaimable until it vests" is the formula, not a separate flag. **Proved**:
  `creation_mints_no_team_or_investor_coins` and `claim_beyond_vested_is_refused` (u8 unbounded for
  creation, 6-bit and 4-bit for the claim), `vesting_invariants_are_inductive_{6,4}bit`.
* "A schedule alone never bypasses the lock": there is no schedule object and no unlock flag; the cap is
  derived only from `supply.mined_total`, which only `mint_mined` raises (Gate `instructions.rs:133`) and
  only within the emission ceiling.
* **Investors are covered by the same function** (`Class::Investor`, same cap formula, the proofs quantify
  over both classes), so no second lock is needed for them.
* "Every reachable CPI path": with the airdrop instructions compiled out, the only instructions that call
  `mint_to_checked` on the currency mint are `mint_mined` (public, bounded by the public counter) and
  `claim_vested`. If the airdrop path were left in, `issue_claim_v3` would still refuse any amount because
  `airdrop.ceiling == supply.airdrop_ceiling == 0` forces `after <= 0`; remove it anyway.
* Remaining power, as CM-102 itself says: the **upgrade authority** can replace the programs. This is
  disclosed, not prevented.
* So **CM-102's refusal is not needed as separate logic on mainnet**; its acceptance tests become the
  mainnet tests: creation mints 0; `claim_vested(1)` at `mined_total == 0` is refused with the cap error
  for both classes; the airdrop instructions do not exist; every CPI path to the mint is enumerated.

### O2 verdict: not exploitable (admit's helper vs begin's payer)

Question: can a signer other than `begin`'s payer admit someone else's in-flight claim, steal or redirect
the reward, grief it, or burn the helper's `used` count? **No**, for these reasons (worktree of `1248a9e`):
* **Who may admit.** `admit_native_proof` accepts any `payer: Signer` (`native.rs:833`) but calls
  `check_helper(helper, currency, payer, proof.recipient)` (`admission.rs:91-97`), which returns Ok only if
  the admitting signer **is the recipient**, or presents a record for that recipient whose `helper` equals
  the admitting signer and whose PDA and expiry check out (`helper.rs:76-104`). A stranger, a holder of a
  record for another recipient, and a stranger presenting the begin payer's record are all refused
  `HelperNotAuthorized`.
* **No redirect or theft of the reward.** The recipient is fixed at begin (`native.rs:558-566`, stored in the
  verification); the claim is a PDA of (epoch, `verification.recipient`) (`native.rs:841`), and collection
  mints only to the ATA of `claim.recipient` (`native.rs:874`). An admitting signer cannot change either.
  The admit-time payer becomes only the **claim's rent recipient** (`native.rs:702`), and it paid that rent
  (`init_if_needed, payer = payer`, `native.rs:841`), so nothing is moved from anyone.
* **No quota burn.** Admit's `helper` account is not `mut` (`native.rs:844`) and `check_helper` takes no
  claim; only `begin` consumes quota (`require_helper`, `native.rs:550`, helper `mut` at `:800`), and
  `begin` needs `record.helper == payer`, so only the helper key itself can spend its own quota.
* **Grief.** Another authorized signer (the recipient, or another helper of the same recipient) can admit
  first. That is authorized by the recipient, pays the same reward to the same recipient, and costs the
  first helper only its work. If the begin helper is revoked or expires before admit, the recipient or
  another helper can still admit (this is O3). Closing the verification still refunds only its original
  payer (`native.rs:944`, `refund` is `verification.rent_recipient`).
* **Residual (not a vulnerability).** A recipient-authorized helper B can admit helper A's proof, so A's
  `used` slot was spent without A's reward credit. Rewards go to the recipient either way.

**Tests** (miner-06, `cargo test --test o2_admit_binding`, 5 passed, 0 failed):
`a_stranger_cannot_admit_a_helpers_in_flight_proof`,
`admit_by_another_authorized_signer_cannot_redirect_or_burn_quota`,
`the_recipient_may_always_admit_and_the_reward_stays_theirs`,
`nobody_can_begin_a_proof_for_a_recipient_without_that_recipients_record`,
`quota_is_only_consumed_by_the_holders_own_begin`. **Limit:** these drive the helper model
(`helper_model.rs`, drift-checked against `helper.rs`/`admission.rs`), not the compiled program. The
repo's LiteSVM suite (`solana/programs/solana/tests/helper.rs`) needs `target/deploy/*.so` built with the
SBF toolchain, which miner-06 does not have; I did not install it. The Kani proofs already cover the
same properties symbolically (`admit_by_non_recipient_always_needs_authority`,
`admit_does_not_consume_quota_by_design`,
`helper_for_one_recipient_or_currency_does_not_authorize_another`).

Hardening that would still be reasonable, not required: store the begin payer in the verification and
require admit's helper to equal it (the verification already stores it as `core.authority`). It would
stop B from admitting A's work. I recommend **not** changing the program for O2: it removes a recipient's
own freedom to have any of its helpers finish the work and fixes no loss.
### CR-21 addition: house escrow funding on mainnet

The repo's `CR-21.md` (edge-worktrees `.scratch/coremine/change-requests/CR-21.md`, "part A / D147") is the
holder split of the close, not house funding, so the new rule below is an addition to it. The house is an
edge-core account (`onchain/programs/edge-core/src/epoch_close/accounts.rs:5`, `House`); I did not read its
funding path in this task. Rule: **the house escrow may be funded only from already-vested team Core, or
from the lab's own funds until then; nothing is pre-funded at creation.**

What can and cannot be enforced on chain: Core is fungible, so no program can tell team-vested coins from
lab-wallet coins once they sit in a wallet. What is enforceable and checkable:

1. **Nothing at creation.** `mint.supply() == 0` and the house escrow token balance `== 0` in the creation
   transaction (hard `require!`), plus a test that a mainnet currency's house funding before the first
   `claim_vested` is refused or zero.
2. **Provenance by path, not by tracing.** Funding from the team class goes through one instruction that
   reads the team `NativeVestAllocation`: either `claim_vested_to_house`, which mints the vested amount
   directly into the house escrow token account (so the cap `team_minted <= floor(0.15 * M * m / P)`
   applies to it), or an edge-core funding instruction that takes the team allocation as a read-only
   account and keeps `house.team_funded` with `house.team_funded + amount <= team.minted`.
3. **Lab funds** are by definition a signed transfer from the lab wallet: unrestricted, and not counted in
   `team_funded`.
4. **Invariant to monitor** (and a Kani/LiteSVM check once edge-core is wired): `house.team_funded <=
   team.minted <= floor(0.15 * M * m / P)` at every step, and `house escrow balance == 0` until the later of
   the first team vest and the first lab transfer. The check is accounting, not coin tracing, and it is
   stated as such.

Not built, not verified against edge-core's funding code; this is a plan.
