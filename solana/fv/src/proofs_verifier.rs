//! Kani harnesses for the batched Straus verifier. Bounds are stated per harness.
use crate::verifier_model::*;
use crate::MiningError;

/// The inductive invariant of the phase machine. Holds for a freshly created
/// (all-zero) verification, for a legacy verified proof (phase 6, verified 1) and
/// for a legacy in-flight proof in phase 1 or 2; legacy phases 3 to 5 satisfy it
/// vacuously and can never advance (`retired_and_unknown_phases_cannot_advance`).
fn inv<A>(s: &Verification<A>, p: &Params) -> bool {
    (s.verified == 1) == (s.phase == phase::VERIFIED)
        && s.next_round <= p.rounds
        && s.processed_bits <= p.eb
        && (s.phase != phase::BIND || (s.next_round == 0 && s.processed_bits == 0))
        && (s.phase != phase::PRIMALITY || s.next_round < p.rounds)
        && (s.phase != phase::COMBINED_POWER || s.processed_bits < p.eb)
}

/// `bit_index` (the chain loop's position-to-bit mapping) fails exactly when the
/// position is at or past the exponent width, for any u64 position, and then maps
/// to bit `eb - 1 - position`. Lets the production-width harnesses check a range
/// by its two endpoints.
#[kani::proof]
fn bit_index_fails_exactly_at_or_past_the_width() {
    let position: u64 = kani::any();
    let r = bit_index(PROD.eb, position);
    assert!(r.is_ok() == (position < PROD.eb));
    if let Ok(bit) = r {
        assert!(u64::from(bit) == PROD.eb - 1 - position);
    }
}

/// A position in the schedule; strictly increases on every accepted step.
fn rank<A>(s: &Verification<A>, p: &Params) -> u64 {
    match s.phase {
        phase::BIND => 0,
        phase::PRIMALITY => 1 + s.next_round,
        phase::RESIDUAL => 1 + p.rounds + 1,
        phase::COMBINED_POWER => 1 + p.rounds + 2 + s.processed_bits,
        _ => 1 + p.rounds + 2 + p.eb,
    }
}

fn any_work() -> Option<u64> {
    if kani::any() {
        Some(kani::any())
    } else {
        None
    }
}

fn any_state(primality_ok: bool, final_ok: bool) -> Verification<AbstractArith> {
    Verification {
        verified: kani::any(),
        phase: kani::any(),
        next_round: kani::any(),
        processed_bits: kani::any(),
        length: kani::any(),
        data_len: kani::any(),
        operands_ok: kani::any(),
        arith: AbstractArith::new(primality_ok, final_ok),
    }
}

// ===========================================================================
// 1. Straus / interleaved chain == reference sequential computation
// ===========================================================================
//
// Why a CONCRETE modulus per harness: with a symbolic modulus the SAT problem is
// a miter of two multiplier/divider circuits and does not finish (a 7-bit
// symbolic N timed out at 250 s on a 4-multiplication identity). Each harness is
// therefore instantiated at one literal odd modulus (primes, prime powers and
// composites; the literal is in the harness name) with EVERYTHING else symbolic:
// pi, g, y, both exponents, and every batch size.

fn any_small_state(eb: u64, n: Word) -> Verification<SmallArith> {
    let proof: Word = kani::any();
    let base: Word = kani::any();
    let y: Word = kani::any();
    // check_operands: 1 <= pi, g and every operand at most N/2.
    kani::assume(proof >= 1 && proof <= n / 2);
    kani::assume(base >= 1 && base <= n / 2);
    kani::assume(y <= n / 2);
    let ell: u32 = kani::any();
    let residual: u32 = kani::any();
    kani::assume(ell < (1u32 << eb) && residual < (1u32 << eb));
    Verification {
        verified: 0,
        phase: phase::RESIDUAL,
        next_round: kani::any(),
        processed_bits: kani::any(),
        length: 0,
        data_len: 0,
        operands_ok: true,
        arith: SmallArith { n, proof, base, y, ell, residual, acc: 0, both: 0 },
    }
}

/// Universal (all-N) chain proofs on exponent vectors; see [`ExpArith`].
fn any_exp_state(eb: u32, phase_now: u64) -> Verification<ExpArith> {
    let ell: u128 = kani::any();
    let residual: u128 = kani::any();
    if eb < 128 {
        kani::assume(ell < (1u128 << eb) && residual < (1u128 << eb));
    }
    Verification {
        verified: 0,
        phase: phase_now,
        next_round: kani::any(),
        processed_bits: 0,
        length: 0,
        data_len: 0,
        operands_ok: true,
        arith: ExpArith { ell, residual, acc: (0, 0), final_acc: None, y_ok: kani::any() },
    }
}

/// The first `k` bits of an `eb`-bit exponent, i.e. `e >> (eb - k)`.
fn prefix(e: u128, eb: u32, k: u32) -> u128 {
    if k == 0 {
        0
    } else {
        e >> (eb - k)
    }
}

/// Runs the whole combined power from the residual step with arbitrary batch
/// sizes (each call 1..=256 bits or the default) and checks that the value
/// handed to the final comparison is exactly `pi^l * g^r` (vector `(l, r)`), and
/// that the machine accepts iff `y` equals that reference value.
fn run_universal(eb: u32) {
    let p = Params { rounds: 64, rounds_per_step: 3, eb: eb as u64, bits_per_step: 8, max_work: 256 };
    let mut s = any_exp_state(eb, phase::RESIDUAL);
    let (ell, r, y_ok) = (s.arith.ell, s.arith.residual, s.arith.y_ok);
    let mut calls = 0;
    while s.verified == 0 && calls <= eb {
        let work = any_work();
        if let Some(w) = work {
            kani::assume(w >= 1 && w <= p.max_work);
        }
        match advance_batch(&mut s, &p, work) {
            Ok(()) => {}
            Err(e) => {
                // Only the final comparison can fail, and only for a wrong y.
                assert!(e == MiningError::InvalidProof && !y_ok);
                assert!(s.arith.final_acc == Some((ell, r)));
                return;
            }
        }
        calls += 1;
    }
    assert!(s.verified == 1 && y_ok);
    assert!(s.arith.final_acc == Some((ell, r)));
}

macro_rules! universal_harness {
    ($name:ident, $eb:expr, $unwind:expr) => {
        /// Bounds: exponents of `$eb` bits (l, r symbolic), every batch size
        /// symbolic; holds for every modulus (exponent-vector model).
        #[kani::proof]
        #[kani::unwind($unwind)]
        fn $name() {
            run_universal($eb)
        }
    };
}
universal_harness!(straus_chain_computes_pi_l_times_g_r_universal_eb8, 8, 12);
universal_harness!(straus_chain_computes_pi_l_times_g_r_universal_eb16, 16, 20);
universal_harness!(straus_chain_computes_pi_l_times_g_r_universal_eb32, 32, 36);
universal_harness!(straus_chain_computes_pi_l_times_g_r_universal_eb64, 64, 68);

/// Inductive step: from ANY point k of the chain whose accumulator is the k-bit
/// prefix of `(l, r)`, ONE call with any batch size 1..=256 (or the default) leaves
/// the accumulator at the new prefix, and when it reaches the last bit hands exactly
/// `(l, r)` to the final comparison. Together with the initial state (k = 0,
/// accumulator one: `straus_chain_base_case_accumulator_is_one`) this proves the
/// chain for every chunking by induction, at `eb` exponent bits.
fn inductive_step(eb: u32) {
    let p = Params { rounds: 64, rounds_per_step: 3, eb: eb as u64, bits_per_step: 8, max_work: 256 };
    let mut s = any_exp_state(eb, phase::COMBINED_POWER);
    let k: u32 = kani::any();
    kani::assume(k < eb);
    s.processed_bits = k as u64;
    let (ell, r) = (s.arith.ell, s.arith.residual);
    s.arith.acc = (prefix(ell, eb, k), prefix(r, eb, k));
    let work = any_work();
    if advance_batch(&mut s, &p, work).is_ok() {
        if s.verified == 1 {
            assert!(s.arith.final_acc == Some((ell, r)) && s.arith.y_ok);
        } else {
            let k2 = s.processed_bits as u32;
            assert!(k2 > k && k2 < eb);
            assert!(s.arith.acc == (prefix(ell, eb, k2), prefix(r, eb, k2)));
        }
    }
}

/// Inductive step at 64 exponent bits (all N). unwind 68.
#[kani::proof]
#[kani::unwind(68)]
fn straus_chain_inductive_step_universal_eb64() {
    inductive_step(64)
}

/// Inductive step at 128 exponent bits (all N), the widest the u128 vector holds.
#[kani::proof]
#[kani::unwind(132)]
fn straus_chain_inductive_step_universal_eb128() {
    inductive_step(128)
}

/// The inductive base: the residual step leaves the accumulator at one (the
/// empty prefix, vector (0,0)) and `processed_bits = 0`.
#[kani::proof]
fn straus_chain_base_case_accumulator_is_one() {
    let p = PROD;
    // The residual phase ignores the batch size, so both forms are covered by `any_work`.
    let mut s = any_exp_state(128, phase::RESIDUAL);
    s.arith.acc = (kani::any(), kani::any());
    let work = any_work();
    if let Some(w) = work {
        kani::assume(w >= 1 && w <= p.max_work);
    }
    assert!(advance_batch(&mut s, &p, work).is_ok());
    assert!(s.phase == phase::COMBINED_POWER && s.processed_bits == 0 && s.arith.acc == (0, 0));
}

// --- Numeric spot checks at concrete small moduli (see the note above) ------

/// Drives the machine from the residual step with arbitrary batch sizes and
/// returns whether the final verify accepted. Asserts that the chain has
/// finished within `eb` + 1 calls (each call does at least one bit).
fn run_chunked(s: &mut Verification<SmallArith>, p: &Params) -> bool {
    let mut outcome: Option<bool> = None;
    // Call 1 is the residual step; then at most `eb` combined steps.
    let mut calls = 0;
    while calls < p.eb + 1 && outcome.is_none() {
        let work = any_work();
        if let Some(w) = work {
            kani::assume(w >= 1 && w <= p.max_work);
        }
        match advance_batch(s, p, work) {
            Ok(()) => {
                if s.verified == 1 {
                    outcome = Some(true)
                }
            }
            Err(e) => {
                assert!(e == MiningError::InvalidProof);
                outcome = Some(false)
            }
        }
        calls += 1;
    }
    assert!(outcome.is_some());
    outcome.unwrap()
}

fn small_params(eb: u64, bits_per_step: u64) -> Params {
    Params { rounds: 64, rounds_per_step: 3, eb, bits_per_step, max_work: 256 }
}

fn check_equals_naive(eb: u64, bits_per_step: u64, n: Word) {
    let p = small_params(eb, bits_per_step);
    let mut s = any_small_state(eb, n);
    let (proof, base, y, ell, r) = (s.arith.proof, s.arith.base, s.arith.y, s.arith.ell, s.arith.residual);
    let accepted = run_chunked(&mut s, &p);
    let expected = fold(pow_naive(proof, ell, n) * pow_naive(base, r, n) % n, n);
    assert!(accepted == (y == expected));
}

fn check_equals_sqmul(eb: u64, bits_per_step: u64, n: Word) {
    let p = small_params(eb, bits_per_step);
    let mut s = any_small_state(eb, n);
    let (proof, base, y, ell, r) = (s.arith.proof, s.arith.base, s.arith.y, s.arith.ell, s.arith.residual);
    let accepted = run_chunked(&mut s, &p);
    let a = pow_sqmul(proof, ell, eb, n); // retired phase 3: pi^l
    let b = pow_sqmul(base, r, eb, n); // retired phase 4: g^r
    let expected = fold(a * b % n, n); // retired phase 5: compare with +-y
    assert!(accepted == (y == expected));
}

/// Bounds: EXPONENT_BITS = 2 or 3 (exponents < 4 or < 8), every
/// call's batch size symbolic in 1..=256 or the default; N literal (name).
/// Reference: `pi^l` and `g^r` by repeated multiplication. Accepted set equals
/// { y : y = fold(pi^l * g^r mod N) }, so a wrong y is always rejected and the
/// right y always accepted.
macro_rules! naive_harness {
    ($name:ident, $eb:expr, $step:expr, $n:expr) => {
        #[kani::proof]
        #[kani::unwind(12)]
        fn $name() {
            check_equals_naive($eb, $step, $n)
        }
    };
}
naive_harness!(straus_matches_repeated_multiplication_eb2_n9, 2, 1, 9);
naive_harness!(straus_matches_repeated_multiplication_eb3_n15, 3, 2, 15);

/// Bounds: EXPONENT_BITS = 3 or 4, batch sizes symbolic, N literal. Reference: the retired sequential verifier: `pi^l` by
/// square-and-multiply, `g^r` by square-and-multiply, product folded to <= N/2.
macro_rules! sqmul_harness {
    ($name:ident, $eb:expr, $step:expr, $n:expr) => {
        #[kani::proof]
        #[kani::unwind(12)]
        fn $name() {
            check_equals_sqmul($eb, $step, $n)
        }
    };
}
sqmul_harness!(straus_matches_sequential_sqmul_eb3_n9, 3, 2, 9);
sqmul_harness!(straus_matches_sequential_sqmul_eb4_n15, 4, 3, 15);

/// The interleaved step: one squaring then one multiplication by `pi*g` (both
/// exponent bits set) equals the two separate sequential multiplications. N
/// literal, acc/pi/g symbolic in [0, N).
macro_rules! shamir_harness {
    ($name:ident, $n:expr) => {
        #[kani::proof]
        fn $name() {
            let n: Word = $n;
            let acc: Word = kani::any();
            let pi: Word = kani::any();
            let g: Word = kani::any();
            kani::assume(acc < n && pi < n && g < n);
            let sq = acc * acc % n;
            assert!(sq * (pi * g % n) % n == (sq * pi % n) * g % n);
        }
    };
}
shamir_harness!(interleaved_multiply_equals_two_sequential_multiplies_n9, 9);
shamir_harness!(interleaved_multiply_equals_two_sequential_multiplies_n15, 15);

/// A wrong claimed result is always rejected whatever the batching: for any y
/// that is not the folded product the chain ends in `InvalidProof` and never sets
/// `verified`. (EXPONENT_BITS = 3, N = 15; the all-N, 64-bit version is
/// `straus_chain_computes_pi_l_times_g_r_universal_eb64`.)
#[kani::proof]
#[kani::unwind(12)]
fn final_verify_rejects_every_wrong_result_eb3_n15() {
    let p = small_params(3, 2);
    let n: Word = 15;
    let mut s = any_small_state(3, n);
    let expected = fold(
        pow_sqmul(s.arith.proof, s.arith.ell, 3, n) * pow_sqmul(s.arith.base, s.arith.residual, 3, n) % n,
        n,
    );
    kani::assume(s.arith.y != expected);
    let accepted = run_chunked(&mut s, &p);
    assert!(!accepted && s.verified == 0 && s.phase != phase::VERIFIED);
}

// ===========================================================================
// 2. Phase state transitions, with the PRODUCTION constants (64/3/256/8/256)
// ===========================================================================

/// The initial (all-zero) verification satisfies the invariant.
#[kani::proof]
fn initial_state_satisfies_invariant() {
    let s = Verification {
        verified: 0, phase: phase::BIND, next_round: 0, processed_bits: 0,
        length: 0, data_len: 0, operands_ok: true,
        arith: AbstractArith::new(true, true),
    };
    assert!(inv(&s, &PROD));
}

/// Bounds: production constants; arbitrary state satisfying the invariant;
/// `work` = None or any u64 (so the 0, >256 and u64::MAX cases are included);
/// the primality and final-compare results are free. Proves, for every accepted
/// step: the invariant is preserved, the schedule position strictly increases
/// (no replay) by exactly the range handed to the math (no skip: the range
/// starts at the stored index), the stored indexes stay <= 64 / <= 256, only the
/// listed transitions occur, and `verified` becomes 1 only when the final
/// compare said the value is correct.
#[kani::proof]
#[kani::unwind(4)]
fn phase_machine_step_prod_constants() {
    let p = PROD;
    let mut s = any_state(kani::any(), kani::any());
    kani::assume(inv(&s, &p));
    let before = s.clone();
    let result = advance_batch(&mut s, &p, any_work());
    if result.is_ok() {
        assert!(inv(&s, &p));
        assert!(rank(&s, &p) > rank(&before, &p));
        assert!(s.next_round <= p.rounds && s.processed_bits <= p.eb);
        assert!(before.verified == 0);
        match before.phase {
            phase::PRIMALITY => {
                let (first, end) = s.arith.log_rounds.unwrap();
                assert!(first == before.next_round && end == s.next_round);
                assert!(first < end && end <= p.rounds);
                assert!(s.arith.primality_ok);
                if end == p.rounds {
                    assert!(s.phase == phase::RESIDUAL);
                } else {
                    assert!(s.phase == phase::PRIMALITY);
                }
                assert!(!s.arith.log_final && s.arith.log_chain.is_none());
            }
            phase::RESIDUAL => {
                assert!(s.phase == phase::COMBINED_POWER && s.processed_bits == 0);
                assert!(s.arith.log_init && s.arith.log_rounds.is_none());
            }
            phase::COMBINED_POWER => {
                let (from, to) = s.arith.log_chain.unwrap();
                assert!(from == before.processed_bits && from < to && to <= p.eb);
                if to == p.eb {
                    // The only way to verified: the comparison ran and was equal.
                    assert!(s.phase == phase::VERIFIED && s.verified == 1);
                    assert!(s.arith.log_final && s.arith.final_ok);
                } else {
                    assert!(s.phase == phase::COMBINED_POWER && s.processed_bits == to);
                    assert!(!s.arith.log_final && s.verified == 0);
                }
            }
            _ => assert!(false), // retired / bind / verified / unknown never advance
        }
    }
}

/// Phases 0 (the binding step is `begin`, not `advance`), 3, 4, 5 (retired), 6
/// (verified) and every unknown phase can never advance, and the retired phases
/// keep that error whatever the batch size. Any state, any work.
#[kani::proof]
fn retired_and_unknown_phases_cannot_advance() {
    let mut s = any_state(kani::any(), kani::any());
    kani::assume(
        s.phase != phase::PRIMALITY && s.phase != phase::RESIDUAL && s.phase != phase::COMBINED_POWER,
    );
    let work = any_work();
    let result = advance_batch(&mut s, &PROD, work);
    if s.verified != 0 {
        assert!(result == Err(MiningError::AlreadyVerified));
    } else {
        assert!(result == Err(MiningError::InvalidOperand));
    }
}

/// Replay: once a proof is verified no step of any kind is accepted again.
#[kani::proof]
fn verified_proof_rejects_every_step() {
    let mut s = any_state(kani::any(), kani::any());
    s.verified = kani::any();
    kani::assume(s.verified != 0);
    assert!(advance_batch(&mut s, &PROD, any_work()) == Err(MiningError::AlreadyVerified));
    assert!(begin(&mut s) == Err(MiningError::AlreadyVerified));
}

/// `begin` starts primality only from BIND with verified == 0, the payload
/// completely uploaded and the operands valid, and changes nothing else.
#[kani::proof]
fn begin_only_from_bind_unverified() {
    let mut s = any_state(kani::any(), kani::any());
    let before = s.clone();
    let result = begin(&mut s);
    if result.is_ok() {
        assert!(before.phase == phase::BIND && before.verified == 0);
        assert!(before.length == before.data_len && before.operands_ok);
        assert!(s.phase == phase::PRIMALITY);
        assert!(s.next_round == before.next_round && s.processed_bits == before.processed_bits);
        assert!(s.verified == 0);
    }
    if before.phase != phase::BIND || before.verified != 0 {
        assert!(result == Err(MiningError::AlreadyVerified));
    }
}

/// Batch size rules: 0 and anything above 256 are refused in every phase
/// (nothing is written), so a transaction can never ask for u64-sized work.
#[kani::proof]
#[kani::unwind(3)]
fn oversized_or_zero_batch_is_refused() {
    let mut s = any_state(kani::any(), kani::any());
    kani::assume(s.verified == 0);
    let w: u64 = kani::any();
    kani::assume(w == 0 || w > PROD.max_work);
    let before = s.clone();
    assert!(advance_batch(&mut s, &PROD, Some(w)) == Err(MiningError::InvalidOperand));
    assert!(s.phase == before.phase && s.next_round == before.next_round
        && s.processed_bits == before.processed_bits && s.verified == before.verified);
}

/// The default schedule is exactly STEPS = 56 transactions: 1 bind, 22
/// primality, 1 residual, 32 combined; verified only after the 56th, and a 57th
/// is refused. Production constants, through `advance_native_proof_with`.
#[kani::proof]
#[kani::unwind(60)]
fn default_schedule_is_exactly_56_steps() {
    let p = PROD;
    let mut s = Verification {
        verified: 0, phase: phase::BIND, next_round: 0, processed_bits: 0,
        length: 7, data_len: 7, operands_ok: true,
        arith: AbstractArith::new(true, true),
    };
    let mut sequence = 0u64;
    let mut done = 0u64;
    while done < STEPS {
        assert!(s.verified == 0);
        let expected = sequence;
        let r = advance_native_step(&mut s, &mut sequence, &p, expected, None, true);
        assert!(r.is_ok());
        done += 1;
        assert!(sequence == done);
    }
    assert!(s.verified == 1 && s.phase == phase::VERIFIED);
    let expected = sequence;
    assert!(advance_native_step(&mut s, &mut sequence, &p, expected, None, true)
        == Err(MiningError::AlreadyVerified));
}

/// Termination bound for any batching: from BIND, calls with arbitrary valid
/// batch sizes always reach VERIFIED within 1 + 64 + 1 + 256 = 322 calls (each
/// accepted step raises `rank`, which is bounded; see
/// `phase_machine_step_prod_constants`). This harness checks the rank range.
#[kani::proof]
fn rank_is_bounded_so_every_schedule_terminates() {
    let s = any_state(kani::any(), kani::any());
    kani::assume(inv(&s, &PROD));
    assert!(rank(&s, &PROD) <= 1 + PROD.rounds + 2 + PROD.eb);
    assert!(1 + PROD.rounds + 2 + PROD.eb == 323);
}

/// Replay of a transaction: `advance_native_proof_with` takes the stored
/// sequence; resending the same `expected_sequence` after it was accepted is
/// refused. A wrong sequence changes nothing. Production constants, any state
/// satisfying the invariant.
#[kani::proof]
#[kani::unwind(4)]
fn sequence_number_blocks_replay_and_skip() {
    let p = PROD;
    let mut s = any_state(kani::any(), kani::any());
    kani::assume(inv(&s, &p));
    let mut sequence: u64 = kani::any();
    let expected: u64 = kani::any();
    let work = any_work();
    let binding_ok: bool = kani::any();
    let before_sequence = sequence;
    let r = advance_native_step(&mut s, &mut sequence, &p, expected, work, binding_ok);
    if expected != before_sequence {
        assert!(r == Err(MiningError::WrongDomain));
    }
    if r.is_ok() {
        assert!(expected == before_sequence && sequence == before_sequence + 1);
        // The same transaction again: refused (the stored sequence has moved on).
        let mut replay_state = s.clone();
        let mut replay_sequence = sequence;
        let again = advance_native_step(&mut replay_state, &mut replay_sequence, &p, expected, work, binding_ok);
        assert!(again == Err(MiningError::WrongDomain));
    }
}

/// OBSERVATION (not a failing proof): the doc comment on `advance` says a step
/// "fails, leaving the state unchanged", but when the final comparison fails
/// `combined_step` has already stored `processed_bits = 256` in memory. No
/// caller continues after an error (all use `?`, and the runtime rolls the
/// account back), so this is not exploitable; recorded in FV-STATUS.md. This
/// harness is `should_panic`: it passes because the stated property is false.
#[kani::proof]
#[kani::should_panic]
#[kani::unwind(4)]
fn obs_in_memory_state_not_unchanged_on_final_mismatch() {
    let p = PROD;
    let mut s = any_state(true, false);
    kani::assume(inv(&s, &p) && s.phase == phase::COMBINED_POWER && s.verified == 0);
    let before = s.clone();
    let r = advance_batch(&mut s, &p, any_work());
    if r == Err(MiningError::InvalidProof) {
        assert!(s.processed_bits == before.processed_bits); // false: it is 256
    }
}
