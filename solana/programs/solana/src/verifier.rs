//! The bounded RSA2048 proof verifier: the proof payload's layout, the phase
//! schedule that splits the predicate into transaction-sized steps, and the work
//! each step does. The predicate is the existing proof equation `π^ℓ · g^r = ±y
//! (mod N)` with `r = 2^T mod ℓ`, after 64 Miller-Rabin rounds on the
//! hash-derived prime `ℓ`.
//!
//! Two adapters drive it. The native proof path (`advance_native_proof`) binds
//! the payload to its currency, epoch and recipient; the retained feasibility
//! harness (`verify_software_chunk`) binds it to a published EVM context. On the
//! first step each calls [`begin`], which checks the operands and starts
//! primality, and authenticates its own context in the same transaction; every
//! later step calls [`advance`]. [`STEPS`] counts them all, and every step's
//! transaction stays within [`STEP_COMPUTE_UNITS`].
use crate::{MiningError, Verification};
use anchor_lang::prelude::*;
use crypto_bigint::{
    modular::{FixedMontyForm, FixedMontyParams},
    NonZero, Odd, U2048, U256, U4096, U512,
};

/// Byte ranges of the uploaded proof payload. Integers are little-endian.
pub mod layout {
    use core::ops::Range;
    /// The RSA modulus `N`; odd, top bit set.
    pub const MODULUS: Range<usize> = 0..256;
    /// The hash-derived base `g`.
    pub const BASE: Range<usize> = 256..512;
    /// The claimed result `y = g^(2^T)`, canonical (at most `N/2`).
    pub const RESULT: Range<usize> = 512..768;
    /// The proof `π`.
    pub const PROOF: Range<usize> = 768..1024;
    /// The hash-derived prime candidate `ℓ`.
    pub const PRIME: Range<usize> = 1024..1056;
    /// The squaring count `T` (u64).
    pub const SQUARINGS: Range<usize> = 1056..1064;
    /// The Miller-Rabin round count (u64), always [`super::PRIMALITY_ROUNDS`].
    pub const ROUNDS: Range<usize> = 1064..1072;
    /// The caller-bound context following the arithmetic.
    pub const CONTEXT: Range<usize> = 1072..1168;
    /// The whole payload.
    pub const PAYLOAD_BYTES: usize = 1168;

    /// The native path's context: three 32-byte identities.
    pub mod native {
        use core::ops::Range;
        pub const GENESIS: Range<usize> = 1072..1104;
        pub const CURRENCY: Range<usize> = 1104..1136;
        pub const RECIPIENT: Range<usize> = 1136..1168;
    }

    /// The feasibility harness's published EVM context: chain u64, deployment
    /// 20 bytes, epoch u64, seed 32 bytes, recipient 20 bytes, hint u16 and six
    /// zero padding bytes.
    pub mod published {
        use core::ops::Range;
        pub const CHAIN: Range<usize> = 1072..1080;
        pub const DEPLOYMENT: Range<usize> = 1080..1100;
        pub const EPOCH: Range<usize> = 1100..1108;
        pub const SEED: Range<usize> = 1108..1140;
        pub const RECIPIENT: Range<usize> = 1140..1160;
        pub const HINT: Range<usize> = 1160..1162;
        pub const PADDING: Range<usize> = 1162..1168;
    }
}

// `Verification::data` holds exactly one payload, the context last.
const _: () = assert!(
    layout::PAYLOAD_BYTES == 1168
        && layout::CONTEXT.end == layout::PAYLOAD_BYTES
        && layout::native::RECIPIENT.end == layout::PAYLOAD_BYTES
        && layout::published::PADDING.end == layout::PAYLOAD_BYTES
);

/// Miller-Rabin rounds on `ℓ`.
pub const PRIMALITY_ROUNDS: u64 = 64;
/// Miller-Rabin rounds per primality step.
pub const ROUNDS_PER_STEP: u64 = 3;
/// Bits of each RSA exponent (`ℓ`, then `r`), processed most significant first.
pub const EXPONENT_BITS: u64 = 256;
/// Exponent bits per RSA step: one modular squaring each, plus one modular
/// multiplication per set bit.
pub const BITS_PER_STEP: u64 = 8;

/// Verifier phases, as stored in `Verification::phase`.
pub mod phase {
    /// Nothing verified; the adapter binds its context and calls `begin`.
    pub const BIND: u64 = 0;
    /// Miller-Rabin rounds on `ℓ`.
    pub const PRIMALITY: u64 = 1;
    /// The residual `r = 2^T mod ℓ`.
    pub const RESIDUAL: u64 = 2;
    /// `π^ℓ mod N`.
    pub const PROOF_POWER: u64 = 3;
    /// `g^r mod N`.
    pub const BASE_POWER: u64 = 4;
    /// The final comparison with `±y`.
    pub const CHECK: u64 = 5;
    /// The predicate holds.
    pub const VERIFIED: u64 = 6;
}

/// Every verifier step of one proof: binding, primality, residual, the two RSA
/// powers and the check (89).
pub const STEPS: u64 = 1
    + PRIMALITY_ROUNDS.div_ceil(ROUNDS_PER_STEP)
    + 1
    + 2 * EXPONENT_BITS.div_ceil(BITS_PER_STEP)
    + 1;

/// The compute-unit envelope of one verifier step's whole transaction: compute
/// budget, epoch-advance prefix and the step. The heaviest is an RSA step whose
/// eight exponent bits are all set and whose prefix starts the next epoch, about
/// 1,257,000 CU on LiteSVM's mainnet feature set. The envelope leaves 100,000 CU
/// below the runtime's 1,400,000 CU transaction limit.
pub const STEP_COMPUTE_UNITS: u64 = 1_300_000;

pub fn primality_slice(candidate: &[u8], first_round: u64, end_round: u64) -> Result<()> {
    require!(
        candidate.len() == 32 && candidate[31] & 128 != 0 && candidate[0] & 3 == 3,
        MiningError::InvalidPrime
    );
    require!(
        first_round < end_round && end_round <= PRIMALITY_ROUNDS,
        MiningError::InvalidPrime
    );
    let ell = U256::from_le_slice(candidate);
    let params = FixedMontyParams::new_vartime(Odd::new(ell).expect("candidate is odd"));
    let minus_one = ell.wrapping_sub(&U256::ONE);
    let exponent = minus_one.shr_vartime(1);
    let divisor =
        NonZero::new(ell.wrapping_sub(&U256::from_u64(3))).expect("candidate exceeds three");
    let mut candidate_be = candidate.to_vec();
    candidate_be.reverse();
    for round in first_round..end_round {
        let mut round_be = [0u8; 32];
        round_be[24..].copy_from_slice(&round.to_be_bytes());
        let first = solana_keccak_hasher::hashv(&[b"PERP-mr", &candidate_be, &round_be, &[0]]);
        let second = solana_keccak_hasher::hashv(&[b"PERP-mr", &candidate_be, &round_be, &[1]]);
        let mut wide = [first.as_ref(), second.as_ref()].concat();
        wide.reverse();
        let witness = U512::from_le_slice(&wide)
            .rem_vartime(&divisor)
            .wrapping_add(&U256::from_u64(2));
        let result = FixedMontyForm::new(&witness, &params)
            .pow(&exponent)
            .retrieve();
        require!(
            result == U256::ONE || result == minus_one,
            MiningError::InvalidPrime
        );
    }
    Ok(())
}

/// Checks the complete, unverified payload's arithmetic operands: an odd
/// full-size modulus, `1 < g, y` and every operand at most `N/2`, 64 rounds
/// and a positive squaring count.
fn check_operands(state: &Verification) -> Result<()> {
    let n = U2048::from_le_slice(&state.data[layout::MODULUS]);
    require!(
        state.data[255] & 128 != 0 && state.data[0] & 1 == 1,
        MiningError::InvalidOperand
    );
    let half = n.shr_vartime(1);
    for (index, value) in state.data[layout::BASE.start..layout::PROOF.end]
        .chunks_exact(256)
        .enumerate()
    {
        let value = U2048::from_le_slice(value);
        let minimum = if index < 2 { U2048::ONE } else { U2048::ZERO };
        require!(
            value > minimum && value <= half,
            MiningError::InvalidOperand
        );
    }
    require!(
        u64::from_le_bytes(state.data[layout::ROUNDS].try_into().unwrap()) == PRIMALITY_ROUNDS,
        MiningError::InvalidPrime
    );
    require!(
        squarings(&state.data) > 0,
        MiningError::InvalidOperand
    );
    Ok(())
}

/// Leaves the binding phase for primality.
fn start(state: &mut Verification) {
    state.phase = phase::PRIMALITY;
    state.accumulator = [0; 256];
    state.accumulator[0] = 1;
}

/// The first step: an unverified, completely uploaded payload with valid
/// operands starts primality. The adapter authenticates its context in the same
/// transaction, so a context that fails rolls this back.
pub(crate) fn begin(state: &mut Verification) -> Result<()> {
    require!(
        state.phase == phase::BIND && state.verified == 0,
        MiningError::AlreadyVerified
    );
    require!(
        state.length == state.data.len() as u64,
        MiningError::InvalidLength
    );
    check_operands(state)?;
    start(state);
    Ok(())
}

/// One verifier step after binding. Fails, leaving the state unchanged, when
/// the predicate does not hold.
pub(crate) fn advance(state: &mut Verification) -> Result<()> {
    require!(state.verified == 0, MiningError::AlreadyVerified);
    match state.phase {
        phase::PRIMALITY => {
            let end = state
                .next_round
                .checked_add(ROUNDS_PER_STEP)
                .ok_or(MiningError::InvalidOperand)?
                .min(PRIMALITY_ROUNDS);
            primality_slice(&state.data[layout::PRIME], state.next_round, end)?;
            state.next_round = end;
            if end == PRIMALITY_ROUNDS {
                state.phase = phase::RESIDUAL;
            }
        }
        phase::RESIDUAL => {
            let ell = U256::from_le_slice(&state.data[layout::PRIME]);
            let params =
                FixedMontyParams::new_vartime(Odd::new(ell).expect("verified candidate is odd"));
            let work = squarings(&state.data);
            let residual = FixedMontyForm::new(&U256::from_u64(2), &params)
                .pow_bounded_exp(&U256::from_u64(work), 64)
                .retrieve();
            state.residual.copy_from_slice(&residual.to_le_bytes());
            state.phase = phase::PROOF_POWER;
        }
        phase::PROOF_POWER | phase::BASE_POWER => rsa_step(state)?,
        phase::CHECK => {
            let n = U2048::from_le_slice(&state.data[layout::MODULUS]);
            let params =
                FixedMontyParams::new_vartime(Odd::new(n).expect("verified modulus is odd"));
            let left = FixedMontyForm::new(&U2048::from_le_slice(&state.first_power), &params);
            let right = FixedMontyForm::new(&U2048::from_le_slice(&state.accumulator), &params);
            let mut result = left.mul(&right).retrieve();
            if result > n.shr_vartime(1) {
                result = n.wrapping_sub(&result);
            }
            require!(
                result == U2048::from_le_slice(&state.data[layout::RESULT]),
                MiningError::InvalidProof
            );
            state.verified = 1;
            state.phase = phase::VERIFIED;
        }
        _ => return Err(MiningError::InvalidOperand.into()),
    }
    Ok(())
}

#[inline(never)]
fn rsa_step(state: &mut Verification) -> Result<()> {
    let n = U2048::from_le_slice(&state.data[layout::MODULUS]);
    let params = FixedMontyParams::new_vartime(Odd::new(n).expect("verified modulus is odd"));
    let (base_bytes, exponent) = if state.phase == phase::PROOF_POWER {
        (
            &state.data[layout::PROOF],
            U256::from_le_slice(&state.data[layout::PRIME]),
        )
    } else {
        (
            &state.data[layout::BASE],
            U256::from_le_slice(&state.residual),
        )
    };
    let base = FixedMontyForm::new(&U2048::from_le_slice(base_bytes), &params);
    let mut accumulator = FixedMontyForm::new(&U2048::from_le_slice(&state.accumulator), &params);
    let end = state
        .processed_bits
        .checked_add(BITS_PER_STEP)
        .ok_or(MiningError::InvalidOperand)?
        .min(EXPONENT_BITS);
    for position in state.processed_bits..end {
        accumulator = accumulator.square();
        if exponent.bit_vartime(
            u32::try_from(
                (EXPONENT_BITS - 1)
                    .checked_sub(position)
                    .ok_or(MiningError::InvalidOperand)?,
            )
            .map_err(|_| MiningError::InvalidOperand)?,
        ) {
            accumulator = accumulator.mul(&base);
        }
    }
    state
        .accumulator
        .copy_from_slice(&accumulator.retrieve().to_le_bytes());
    state.processed_bits = end;
    if end == EXPONENT_BITS {
        state.processed_bits = 0;
        if state.phase == phase::PROOF_POWER {
            state.first_power = state.accumulator;
            state.accumulator = [0; 256];
            state.accumulator[0] = 1;
        }
        state.phase = state
            .phase
            .checked_add(1)
            .ok_or(MiningError::InvalidOperand)?;
    }
    Ok(())
}

/// The payload's squaring count `T`.
pub(crate) fn squarings(data: &[u8]) -> u64 {
    u64::from_le_bytes(data[layout::SQUARINGS].try_into().unwrap())
}

/// The canonical base for `hash` under `modulus`: nine Keccak blocks reduced
/// modulo `N`, squared, then folded to at most `N/2`. Both adapters derive the
/// expected `g` with it from their own domain hash.
#[inline(never)]
pub(crate) fn base_from_hash(modulus: &[u8], hash: &[u8]) -> Result<U2048> {
    require!(
        modulus.len() == 256 && modulus[255] & 128 != 0 && modulus[0] & 1 == 1,
        MiningError::InvalidOperand
    );
    let mut wide = [0u8; 512];
    for block in 0..9u64 {
        let digest = solana_keccak_hasher::hashv(&[hash, &word(block)]);
        wide[224 + block as usize * 32..256 + block as usize * 32].copy_from_slice(digest.as_ref());
    }
    wide.reverse();
    let n = U2048::from_le_slice(modulus);
    let reduced = U4096::from_le_slice(&wide).rem_vartime(&NonZero::new(n).unwrap());
    let params = FixedMontyParams::new_vartime(Odd::new(n).unwrap());
    let mut base = FixedMontyForm::new(&reduced, &params).square().retrieve();
    if base > n.shr_vartime(1) {
        base = n.wrapping_sub(&base);
    }
    Ok(base)
}

/// A big-endian 32-byte word holding `number`.
pub(crate) fn word(number: u64) -> [u8; 32] {
    let mut result = [0u8; 32];
    result[24..].copy_from_slice(&number.to_be_bytes());
    result
}
