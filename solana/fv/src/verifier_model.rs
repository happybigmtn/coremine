//! Model of the batched Straus verifier (`programs/solana/src/verifier.rs`).
//!
//! What is mirrored line for line: the phase machine (`begin`, `advance_batch`,
//! `residual`, `combined_step` control flow, the phase table and the step-size
//! rules), with the production constants (`PROD`: 64 rounds, 3 per step, 256
//! exponent bits, 8 per step, work at most 256).
//!
//! What is abstracted, and why (see FV-STATUS.md "Trust base"):
//! * Big-integer arithmetic (`crypto-bigint` U2048/U256 and Montgomery form) is
//!   replaced by plain modular arithmetic on small integers ([`SmallArith`]),
//!   with the exponent width as a parameter. Montgomery form is a ring
//!   isomorphism and `crypto-bigint`'s correctness is out of scope.
//! * Miller-Rabin and the `2^T mod l` residual are an oracle ([`Arith`]).
//!   Their control flow (round ranges) is mirrored; their math is not.
//! * `check_operands` is one boolean (`operands_ok`).
use crate::{require, MiningError, Result};

/// Production constants, `verifier.rs` lines 83-93.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub rounds: u64,         // PRIMALITY_ROUNDS
    pub rounds_per_step: u64, // ROUNDS_PER_STEP
    pub eb: u64,             // EXPONENT_BITS
    pub bits_per_step: u64,  // BITS_PER_STEP
    pub max_work: u64,       // MAXIMUM_STEP_WORK
}
pub const PROD: Params = Params {
    rounds: 64,
    rounds_per_step: 3,
    eb: 256,
    bits_per_step: 8,
    max_work: 256,
};

/// `verifier::phase`.
pub mod phase {
    pub const BIND: u64 = 0;
    pub const PRIMALITY: u64 = 1;
    pub const RESIDUAL: u64 = 2;
    pub const RETIRED_PROOF_POWER: u64 = 3;
    pub const RETIRED_BASE_POWER: u64 = 4;
    pub const RETIRED_CHECK: u64 = 5;
    pub const VERIFIED: u64 = 6;
    pub const COMBINED_POWER: u64 = 7;
}

/// `STEPS` at the default step sizes: bind + ceil(64/3) + residual + ceil(256/8).
pub const STEPS: u64 = 1 + PROD.rounds.div_ceil(PROD.rounds_per_step) + 1 + PROD.eb.div_ceil(PROD.bits_per_step);
const _: () = assert!(STEPS == 56);

/// The arithmetic the phase machine drives.
pub trait Arith {
    /// Miller-Rabin rounds `first..end` on the candidate (the math, as an oracle).
    fn primality_ok(&mut self, first: u64, end: u64) -> bool;
    /// `residual`: compute `r`, `pi*g`, set the accumulator to one.
    fn init_chain(&mut self);
    /// Shared squaring chain over positions `from..to` (MSB first), `eb` bits wide.
    fn chain(&mut self, from: u64, to: u64, eb: u64) -> Result<()>;
    /// The final comparison of the folded product with `y`.
    fn final_matches(&mut self) -> bool;
    /// Zero the accumulator and `first_power`.
    fn clear_chain(&mut self);
}

/// `Verification`, reduced to the fields the phase machine reads or writes.
#[derive(Clone, Debug)]
pub struct Verification<A> {
    pub verified: u64,
    pub phase: u64,
    pub next_round: u64,
    pub processed_bits: u64,
    pub length: u64,
    pub data_len: u64,
    /// `check_operands(state).is_ok()`.
    pub operands_ok: bool,
    pub arith: A,
}

// MIRRORS verifier.rs::begin (+ start)
pub fn begin<A: Arith>(state: &mut Verification<A>) -> Result<()> {
    require!(
        state.phase == phase::BIND && state.verified == 0,
        MiningError::AlreadyVerified
    );
    require!(state.length == state.data_len, MiningError::InvalidLength);
    require!(state.operands_ok, MiningError::InvalidOperand);
    state.phase = phase::PRIMALITY;
    Ok(())
}

// MIRRORS verifier.rs::advance
pub fn advance<A: Arith>(state: &mut Verification<A>, p: &Params) -> Result<()> {
    advance_batch(state, p, None)
}

// MIRRORS verifier.rs::advance_batch
pub fn advance_batch<A: Arith>(
    state: &mut Verification<A>,
    p: &Params,
    work: Option<u64>,
) -> Result<()> {
    require!(state.verified == 0, MiningError::AlreadyVerified);
    if let Some(work) = work {
        require!(work > 0 && work <= p.max_work, MiningError::InvalidOperand);
    }
    match state.phase {
        phase::PRIMALITY => {
            let end = state
                .next_round
                .checked_add(work.unwrap_or(p.rounds_per_step))
                .ok_or(MiningError::InvalidOperand)?
                .min(p.rounds);
            primality_slice(&mut state.arith, p, state.next_round, end)?;
            state.next_round = end;
            if end == p.rounds {
                state.phase = phase::RESIDUAL;
            }
        }
        phase::RESIDUAL => residual(state)?,
        phase::COMBINED_POWER => combined_step(state, p, work.unwrap_or(p.bits_per_step))?,
        _ => return Err(MiningError::InvalidOperand),
    }
    Ok(())
}

// MIRRORS verifier.rs::primality_slice (range checks only; the math is the oracle)
fn primality_slice<A: Arith>(a: &mut A, p: &Params, first: u64, end: u64) -> Result<()> {
    require!(first < end && end <= p.rounds, MiningError::InvalidPrime);
    require!(a.primality_ok(first, end), MiningError::InvalidPrime);
    Ok(())
}

// MIRRORS verifier.rs::residual
fn residual<A: Arith>(state: &mut Verification<A>) -> Result<()> {
    state.arith.init_chain();
    state.processed_bits = 0;
    state.phase = phase::COMBINED_POWER;
    Ok(())
}

/// The loop's bit index, as in `combined_step`.
pub fn bit_index(eb: u64, position: u64) -> Result<u32> {
    u32::try_from(
        (eb - 1)
            .checked_sub(position)
            .ok_or(MiningError::InvalidOperand)?,
    )
    .map_err(|_| MiningError::InvalidOperand)
}

// MIRRORS verifier.rs::combined_step
fn combined_step<A: Arith>(state: &mut Verification<A>, p: &Params, bits: u64) -> Result<()> {
    let end = state
        .processed_bits
        .checked_add(bits)
        .ok_or(MiningError::InvalidOperand)?
        .min(p.eb);
    state.arith.chain(state.processed_bits, end, p.eb)?;
    state.processed_bits = end;
    if end < p.eb {
        return Ok(());
    }
    require!(state.arith.final_matches(), MiningError::InvalidProof);
    state.arith.clear_chain();
    state.processed_bits = 0;
    state.verified = 1;
    state.phase = phase::VERIFIED;
    Ok(())
}

/// `advance_native_proof_with`: the sequence check, the verified check and the
/// begin/advance dispatch (the binding validation is `binding_ok`).
// MIRRORS native.rs::advance_native_proof_with
pub fn advance_native_step<A: Arith>(
    state: &mut Verification<A>,
    sequence: &mut u64,
    p: &Params,
    expected_sequence: u64,
    work: Option<u64>,
    binding_ok: bool,
) -> Result<()> {
    require!(*sequence == expected_sequence, MiningError::WrongDomain);
    require!(state.verified == 0, MiningError::AlreadyVerified);
    if state.phase == phase::BIND {
        begin(state)?;
        require!(binding_ok, MiningError::WrongDomain);
    } else {
        advance_batch(state, p, work)?;
    }
    *sequence = sequence.checked_add(1).ok_or(MiningError::IntegerOverflow)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Control-flow-only arithmetic: every math question is a nondeterministic input.
// ---------------------------------------------------------------------------

/// Used to prove the phase machine with the production constants. The `log_*`
/// fields record which ranges the machine asked the math to cover, so the proofs
/// can show the ranges are contiguous (no skip, no replay).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbstractArith {
    pub primality_ok: bool,
    pub final_ok: bool,
    pub log_rounds: Option<(u64, u64)>,
    pub log_chain: Option<(u64, u64)>,
    pub log_final: bool,
    pub log_init: bool,
}
impl AbstractArith {
    pub fn new(primality_ok: bool, final_ok: bool) -> Self {
        Self { primality_ok, final_ok, log_rounds: None, log_chain: None, log_final: false, log_init: false }
    }
}
impl Arith for AbstractArith {
    fn primality_ok(&mut self, first: u64, end: u64) -> bool {
        self.log_rounds = Some((first, end));
        self.primality_ok
    }
    fn init_chain(&mut self) {
        self.log_init = true;
    }
    fn chain(&mut self, from: u64, to: u64, eb: u64) -> Result<()> {
        self.log_chain = Some((from, to));
        // The real loop calls `bit_index` for every position in `from..to`.
        // `bit_index(eb, p)` fails exactly when `p >= eb` (proved by
        // `bit_index_fails_exactly_at_or_past_the_width`), which is monotone, so the
        // first and last positions decide it. This keeps the 256-iteration loop out
        // of the solver; the loop itself is exercised by `SmallArith` / `ExpArith`.
        if from < to {
            bit_index(eb, from)?;
            bit_index(eb, to - 1)?;
        }
        Ok(())
    }
    fn final_matches(&mut self) -> bool {
        self.log_final = true;
        self.final_ok
    }
    fn clear_chain(&mut self) {}
}

// ---------------------------------------------------------------------------
// Small-integer arithmetic: the same chain over Z/N with N < 2^16.
// ---------------------------------------------------------------------------

/// Machine word of the small ring: N < 2^8 so every product fits.
pub type Word = u16;

/// The accumulator state of the shared squaring chain over a small modulus.
#[derive(Clone, Copy, Debug)]
pub struct SmallArith {
    pub n: Word,
    pub proof: Word, // pi
    pub base: Word,  // g
    pub y: Word,
    pub ell: u32,      // exponent of pi
    pub residual: u32, // exponent of g (r = 2^T mod ell, taken as given)
    pub acc: Word,
    pub both: Word, // pi*g
}
fn bit_of(e: u32, bit: u32) -> bool {
    // crypto-bigint's `bit_vartime` is false past the integer's width.
    bit < 32 && (e >> bit) & 1 == 1
}
impl Arith for SmallArith {
    fn primality_ok(&mut self, _first: u64, _end: u64) -> bool {
        true
    }
    // MIRRORS verifier.rs::residual (arithmetic part)
    fn init_chain(&mut self) {
        self.both = self.proof * self.base % self.n;
        self.acc = 1 % self.n;
    }
    // MIRRORS verifier.rs::combined_step (the loop)
    fn chain(&mut self, from: u64, to: u64, eb: u64) -> Result<()> {
        let mut acc = self.acc;
        for position in from..to {
            let bit = bit_index(eb, position)?;
            acc = acc * acc % self.n;
            match (bit_of(self.ell, bit), bit_of(self.residual, bit)) {
                (true, true) => acc = acc * self.both % self.n,
                (true, false) => acc = acc * self.proof % self.n,
                (false, true) => acc = acc * self.base % self.n,
                (false, false) => {}
            }
        }
        self.acc = acc;
        Ok(())
    }
    fn final_matches(&mut self) -> bool {
        self.y == fold(self.acc, self.n)
    }
    fn clear_chain(&mut self) {
        self.acc = 0;
        self.both = 0;
    }
}

/// Exponent-vector arithmetic: the free commutative monoid on {pi, g}. An element
/// `(a, b)` stands for `pi^a * g^b`; multiplication adds vectors, squaring doubles
/// them. The map `(a, b) -> pi^a g^b mod N` is a monoid homomorphism for EVERY
/// modulus N (and every commutative ring), so what the chain computes here is
/// what it computes mod N: this proves the interleaving for all N at once,
/// without the solver having to reason about multiplication and division.
#[derive(Clone, Copy, Debug)]
pub struct ExpArith {
    pub ell: u128,      // exponent of pi
    pub residual: u128, // exponent of g
    pub acc: (u128, u128),
    /// The vector handed to the final comparison (set by `final_matches`).
    pub final_acc: Option<(u128, u128)>,
    /// "y equals the folded reference value `pi^l * g^r`", a free input.
    pub y_ok: bool,
}
fn bit_of128(e: u128, bit: u32) -> bool {
    bit < 128 && (e >> bit) & 1 == 1
}
impl Arith for ExpArith {
    fn primality_ok(&mut self, _first: u64, _end: u64) -> bool {
        true
    }
    // MIRRORS verifier.rs::residual (arithmetic part): accumulator = one
    fn init_chain(&mut self) {
        self.acc = (0, 0);
    }
    // MIRRORS verifier.rs::combined_step (the loop)
    fn chain(&mut self, from: u64, to: u64, eb: u64) -> Result<()> {
        let mut acc = self.acc;
        for position in from..to {
            let bit = bit_index(eb, position)?;
            acc = (acc.0 * 2, acc.1 * 2); // square
            match (bit_of128(self.ell, bit), bit_of128(self.residual, bit)) {
                (true, true) => acc = (acc.0 + 1, acc.1 + 1), // * (pi * g)
                (true, false) => acc = (acc.0 + 1, acc.1),    // * pi
                (false, true) => acc = (acc.0, acc.1 + 1),    // * g
                (false, false) => {}
            }
        }
        self.acc = acc;
        Ok(())
    }
    fn final_matches(&mut self) -> bool {
        self.final_acc = Some(self.acc);
        self.y_ok
    }
    fn clear_chain(&mut self) {
        self.acc = (0, 0);
    }
}

/// `if result > n/2 { n - result }`.
pub fn fold(x: Word, n: Word) -> Word {
    if x > n / 2 {
        n - x
    } else {
        x
    }
}

/// Reference 1: repeated multiplication, `base^e mod n`, `e` times.
pub fn pow_naive(base: Word, e: u32, n: Word) -> Word {
    let mut result = 1 % n;
    let mut i = 0u32;
    while i < e {
        result = result * base % n;
        i += 1;
    }
    result
}

/// Reference 2: the retired sequential verifier's square-and-multiply, MSB first
/// over `eb` bits (`pi^l` as one phase, `g^r` as another).
pub fn pow_sqmul(base: Word, e: u32, eb: u64, n: Word) -> Word {
    let mut acc = 1 % n;
    for position in 0..eb {
        let bit = (eb - 1 - position) as u32;
        acc = acc * acc % n;
        if bit_of(e, bit) {
            acc = acc * base % n;
        }
    }
    acc
}
