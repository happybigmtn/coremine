//! Bounded software verification of the existing proof equation and 64 primality rounds.
use crate::{MiningError, Verification};
use anchor_lang::prelude::*;
use crypto_bigint::{
    modular::{FixedMontyForm, FixedMontyParams},
    NonZero, Odd, U2048, U256, U4096, U512,
};

pub fn primality_slice(candidate: &[u8], first_round: u64, end_round: u64) -> Result<()> {
    require!(
        candidate.len() == 32 && candidate[31] & 128 != 0 && candidate[0] & 3 == 3,
        MiningError::InvalidPrime
    );
    require!(
        first_round < end_round && end_round <= 64,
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

pub fn step(state: &mut Verification) -> Result<()> {
    require!(state.verified == 0, MiningError::AlreadyVerified);
    require!(
        state.length == state.data.len() as u64,
        MiningError::InvalidLength
    );
    if state.phase == 0 {
        let actual = transcript(&state.data);
        require!(actual == state.transcript, MiningError::InvalidOperand);
        validate_operands(state)?;
        validate_domain(&state.data)?;
        state.phase = 1;
        state.accumulator[0] = 1;
        // Domain reconstruction and its RSA square have their own bounded stage.
        return Ok(());
    }
    advance_arithmetic(state)
}

/// Starts the shared arithmetic after the caller has authenticated its own
/// immutable domain and uploaded transcript. Native admission supplies 32-byte
/// identities; the feasibility wrapper supplies its published EVM context.
pub(crate) fn start_bound(state: &mut Verification) -> Result<()> {
    require!(
        state.phase == 0 && state.verified == 0,
        MiningError::AlreadyVerified
    );
    require!(
        state.length == state.data.len() as u64,
        MiningError::InvalidLength
    );
    validate_operands(state)?;
    state.phase = 1;
    state.accumulator = [0; 256];
    state.accumulator[0] = 1;
    Ok(())
}

fn validate_operands(state: &Verification) -> Result<()> {
    let n = U2048::from_le_slice(&state.data[..256]);
    require!(
        state.data[255] & 128 != 0 && state.data[0] & 1 == 1,
        MiningError::InvalidOperand
    );
    let half = n.shr_vartime(1);
    for (index, value) in state.data[256..1024].chunks_exact(256).enumerate() {
        let value = U2048::from_le_slice(value);
        let minimum = if index < 2 { U2048::ONE } else { U2048::ZERO };
        require!(
            value > minimum && value <= half,
            MiningError::InvalidOperand
        );
    }
    require!(
        u64::from_le_bytes(state.data[1064..1072].try_into().unwrap()) == 64,
        MiningError::InvalidPrime
    );
    require!(
        u64::from_le_bytes(state.data[1056..1064].try_into().unwrap()) > 0,
        MiningError::InvalidOperand
    );
    Ok(())
}

pub(crate) fn advance_arithmetic(state: &mut Verification) -> Result<()> {
    require!(state.verified == 0, MiningError::AlreadyVerified);
    match state.phase {
        1 => {
            let end = state
                .next_round
                .checked_add(3)
                .ok_or(MiningError::InvalidOperand)?
                .min(64);
            primality_slice(&state.data[1024..1056], state.next_round, end)?;
            state.next_round = end;
            if end == 64 {
                state.phase = 2;
            }
        }
        2 => {
            let ell = U256::from_le_slice(&state.data[1024..1056]);
            let params =
                FixedMontyParams::new_vartime(Odd::new(ell).expect("verified candidate is odd"));
            let work = u64::from_le_bytes(state.data[1056..1064].try_into().unwrap());
            let residual = FixedMontyForm::new(&U256::from_u64(2), &params)
                .pow_bounded_exp(&U256::from_u64(work), 64)
                .retrieve();
            state.residual.copy_from_slice(&residual.to_le_bytes());
            state.phase = 3;
        }
        3 | 4 => rsa_step(state)?,
        5 => {
            let n = U2048::from_le_slice(&state.data[..256]);
            let params =
                FixedMontyParams::new_vartime(Odd::new(n).expect("verified modulus is odd"));
            let left = FixedMontyForm::new(&U2048::from_le_slice(&state.first_power), &params);
            let right = FixedMontyForm::new(&U2048::from_le_slice(&state.accumulator), &params);
            let mut result = left.mul(&right).retrieve();
            if result > n.shr_vartime(1) {
                result = n.wrapping_sub(&result);
            }
            require!(
                result == U2048::from_le_slice(&state.data[512..768]),
                MiningError::InvalidProof
            );
            state.verified = 1;
            state.phase = 6;
        }
        _ => return Err(MiningError::InvalidOperand.into()),
    }
    Ok(())
}

#[inline(never)]
fn rsa_step(state: &mut Verification) -> Result<()> {
    let n = U2048::from_le_slice(&state.data[..256]);
    let params = FixedMontyParams::new_vartime(Odd::new(n).expect("verified modulus is odd"));
    let (base_bytes, exponent) = if state.phase == 3 {
        (
            &state.data[768..1024],
            U256::from_le_slice(&state.data[1024..1056]),
        )
    } else {
        (&state.data[256..512], U256::from_le_slice(&state.residual))
    };
    let base = FixedMontyForm::new(&U2048::from_le_slice(base_bytes), &params);
    let mut accumulator = FixedMontyForm::new(&U2048::from_le_slice(&state.accumulator), &params);
    let end = state
        .processed_bits
        .checked_add(8)
        .ok_or(MiningError::InvalidOperand)?
        .min(256);
    for position in state.processed_bits..end {
        accumulator = accumulator.square();
        if exponent.bit_vartime(
            u32::try_from(
                255u64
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
    if end == 256 {
        state.processed_bits = 0;
        if state.phase == 3 {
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

/// Bind immutable staged bytes to this exact verifier deployment as well as the
/// original chain/deployment/epoch/recipient context inside the payload.
pub fn transcript(data: &[u8]) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[b"Coremine-feasibility-v1", crate::ID.as_ref(), data]).to_bytes()
}

fn word(number: u64) -> [u8; 32] {
    let mut result = [0u8; 32];
    result[24..].copy_from_slice(&number.to_be_bytes());
    result
}

#[inline(never)]
fn validate_domain(data: &[u8]) -> Result<()> {
    // Context: chain u64 LE, EVM deployment20, epoch u64 LE, seed32,
    // recipient20, hint u16 LE, six required zero padding bytes.
    let context = &data[1072..];
    require!(context[90..] == [0u8; 6], MiningError::InvalidOperand);
    let chain = u64::from_le_bytes(context[..8].try_into().unwrap());
    let epoch = u64::from_le_bytes(context[28..36].try_into().unwrap());
    let work = u64::from_le_bytes(data[1056..1064].try_into().unwrap());
    require!(chain > 0 && epoch > 0, MiningError::InvalidOperand);
    let mut modulus = data[..256].to_vec();
    modulus.reverse();
    let modulus_id = solana_keccak_hasher::hash(&modulus);
    let h = solana_keccak_hasher::hashv(&[
        b"PERP-base",
        &word(chain),
        &context[8..28],
        modulus_id.as_ref(),
        &word(epoch),
        &context[36..68],
        &word(work),
        &context[68..88],
    ]);
    let base = base_from_hash(&data[..256], h.as_ref())?;
    require!(
        base > U2048::ONE && base == U2048::from_le_slice(&data[256..512]),
        MiningError::InvalidOperand
    );
    let mut g = data[256..512].to_vec();
    g.reverse();
    let mut y = data[512..768].to_vec();
    y.reverse();
    let hint = u16::from_le_bytes(context[88..90].try_into().unwrap()).to_be_bytes();
    let mut candidate = solana_keccak_hasher::hashv(&[
        b"PERP-prime",
        &word(chain),
        &context[8..28],
        modulus_id.as_ref(),
        &word(epoch),
        &context[36..68],
        &word(work),
        &context[68..88],
        &g,
        &y,
        &hint,
    ])
    .to_bytes();
    candidate[0] |= 128;
    candidate[31] |= 3;
    candidate.reverse();
    require!(candidate == data[1024..1056], MiningError::InvalidPrime);
    Ok(())
}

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
