use anchor_lang::prelude::*;
use solana_big_mod_exp::big_mod_exp;
pub mod software;

declare_id!("FrYq6RzQi1LmwNbM8HNUR7Hk8qPrDU1Napvexj6nSmES");

/// This instruction harness measures the existing proof equation and primality
/// workload in SBF. It creates no token and grants no mining reward.
#[program]
pub mod solana {
    use super::*;

    pub fn initialize_verification(
        ctx: &mut Context<InitializeVerification>,
        transcript: [u8; 32],
    ) -> Result<()> {
        ctx.accounts.verification.authority = *ctx.accounts.payer.address();
        ctx.accounts.verification.transcript = transcript;
        ctx.accounts.verification.bump = ctx.bumps.verification;
        Ok(())
    }

    pub fn write_verification(ctx: &mut Context<WriteVerification>, chunk: Vec<u8>) -> Result<()> {
        let state = &mut ctx.accounts.verification;
        require!(
            state.verified == 0 && state.phase == 0,
            MiningError::AlreadyVerified
        );
        let start = usize::try_from(state.length).map_err(|_| MiningError::InvalidLength)?;
        let end = start
            .checked_add(chunk.len())
            .ok_or(MiningError::InvalidLength)?;
        require!(
            !chunk.is_empty() && end <= state.data.len(),
            MiningError::InvalidLength
        );
        state.data[start..end].copy_from_slice(&chunk);
        state.length = u64::try_from(end).map_err(|_| MiningError::InvalidLength)?;
        Ok(())
    }

    pub fn software_multiply(ctx: &mut Context<WriteVerification>, repetitions: u32) -> Result<()> {
        use crypto_bigint::{
            modular::{FixedMontyForm, FixedMontyParams},
            Odd, U2048,
        };
        let state = &mut ctx.accounts.verification;
        require!(
            state.length == state.data.len() as u64,
            MiningError::InvalidLength
        );
        require!(
            repetitions > 0 && repetitions <= 32,
            MiningError::InvalidOperand
        );
        require!(
            state.data[255] & 128 != 0 && state.data[0] & 1 == 1,
            MiningError::InvalidOperand
        );
        let n = U2048::from_le_slice(&state.data[..256]);
        let odd = Odd::new(n).expect("validated odd modulus");
        let params = FixedMontyParams::new_vartime(odd);
        let value = U2048::from_le_slice(&state.data[256..512]);
        let value = FixedMontyForm::new(&value, &params);
        state.software_result.copy_from_slice(
            &value
                .square_repeat_vartime(repetitions)
                .retrieve()
                .to_le_bytes(),
        );
        Ok(())
    }

    pub fn software_prime(ctx: &mut Context<WriteVerification>, rounds: u64) -> Result<()> {
        let state = &mut ctx.accounts.verification;
        require!(
            state.length == state.data.len() as u64,
            MiningError::InvalidLength
        );
        software::primality_slice(&state.data[1024..1056], 0, rounds)?;
        state.software_result[..8].copy_from_slice(&rounds.to_le_bytes());
        Ok(())
    }

    pub fn verify_software_chunk(ctx: &mut Context<WriteVerification>) -> Result<()> {
        software::step(&mut ctx.accounts.verification)
    }

    pub fn measure_modexp(ctx: &mut Context<WriteVerification>) -> Result<()> {
        let state = &mut ctx.accounts.verification;
        require!(state.verified == 0, MiningError::AlreadyVerified);
        require!(
            state.length == state.data.len() as u64,
            MiningError::InvalidLength
        );
        verify_equation(state.data[..1072].try_into().unwrap())?;
        // Arithmetic-only conditional feature probe cannot set the full
        // predicate acceptance flag used by the software verifier.
        state.software_result[..8].copy_from_slice(&1u64.to_le_bytes());
        Ok(())
    }
}

#[account]
pub struct Verification {
    pub authority: Address,
    pub length: u64,
    pub verified: u64,
    // Existing arithmetic (1072 bytes), followed by the 96-byte published EVM context.
    // This feasibility harness does not yet define native Solana currency addresses.
    pub data: [u8; 1168],
    pub software_result: [u8; 256],
    pub transcript: [u8; 32],
    pub bump: u8,
    pub padding: [u8; 7],
    pub phase: u64,
    pub next_round: u64,
    pub processed_bits: u64,
    pub accumulator: [u8; 256],
    pub first_power: [u8; 256],
    pub residual: [u8; 32],
}

#[derive(Accounts)]
#[instruction(transcript: [u8;32])]
pub struct InitializeVerification {
    #[account(mut)]
    pub payer: Signer,
    #[account(init, payer = payer, seeds = [b"verification", payer.address().as_ref(), &transcript], bump)]
    pub verification: Account<Verification>,
    pub system_program: Program<System>,
}

#[derive(Accounts)]
pub struct WriteVerification {
    #[account(address = verification.authority)]
    pub authority: Signer,
    #[account(mut, seeds = [b"verification", authority.address().as_ref(), &verification.transcript], bump = verification.bump)]
    pub verification: Account<Verification>,
}

#[error_code]
pub enum MiningError {
    InvalidLength,
    AlreadyVerified,
    InvalidOperand,
    InvalidPrime,
    InvalidProof,
}

fn exponentiate(base: &[u8], exponent: &[u8], modulus: &[u8]) -> Result<Vec<u8>> {
    big_mod_exp(base, exponent, modulus).ok_or_else(|| MiningError::InvalidOperand.into())
}

fn decrement(bytes: &mut [u8], mut value: u8) {
    for byte in bytes {
        let (next, borrowed) = byte.overflowing_sub(value);
        *byte = next;
        value = u8::from(borrowed);
        if value == 0 {
            break;
        }
    }
}

fn increment(bytes: &mut [u8], mut value: u8) {
    for byte in bytes {
        let (next, carried) = byte.overflowing_add(value);
        *byte = next;
        value = u8::from(carried);
        if value == 0 {
            break;
        }
    }
}

fn shift_right(bytes: &mut [u8]) {
    let mut carry = 0;
    for byte in bytes.iter_mut().rev() {
        let next = *byte & 1;
        *byte = (*byte >> 1) | (carry << 7);
        carry = next;
    }
}

fn shift_left(bytes: &mut [u8]) {
    let mut carry = 0;
    for byte in bytes {
        let next = *byte >> 7;
        *byte = (*byte << 1) | carry;
        carry = next;
    }
}

fn less_or_equal(a: &[u8], b: &[u8]) -> bool {
    a.iter().rev().cmp(b.iter().rev()).is_le()
}

fn subtract(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut borrow = false;
    a.iter()
        .zip(b)
        .map(|(&x, &y)| {
            let (difference, first) = x.overflowing_sub(y);
            let (difference, second) = difference.overflowing_sub(u8::from(borrow));
            borrow = first || second;
            difference
        })
        .collect()
}

fn canonical(value: Vec<u8>, modulus: &[u8]) -> Vec<u8> {
    let negative = subtract(modulus, &value);
    if less_or_equal(&value, &negative) {
        value
    } else {
        negative
    }
}

fn product(a: &[u8], b: &[u8]) -> Vec<u8> {
    let limbs = |bytes: &[u8]| -> Vec<u64> {
        bytes
            .chunks_exact(8)
            .map(|chunk| u64::from_le_bytes(chunk.try_into().unwrap()))
            .collect()
    };
    let a = limbs(a);
    let b = limbs(b);
    let mut result = vec![0u64; a.len() + b.len()];
    for (i, left) in a.iter().enumerate() {
        let mut carry = 0u128;
        for (j, right) in b.iter().enumerate() {
            let value = u128::from(*left) * u128::from(*right) + u128::from(result[i + j]) + carry;
            result[i + j] = value as u64;
            carry = value >> 64;
        }
        result[i + b.len()] = carry as u64;
    }
    result.into_iter().flat_map(u64::to_le_bytes).collect()
}

/// Reduction by an even divisor using its odd part and the retained low bits.
fn reduce_even(input: &[u8], divisor: &[u8]) -> Result<Vec<u8>> {
    let mut odd = divisor.to_vec();
    let mut shifted = input.to_vec();
    let mut zeros = 0usize;
    while odd[0] & 1 == 0 {
        shift_right(&mut odd);
        shift_right(&mut shifted);
        zeros += 1;
        require!(zeros < divisor.len() * 8, MiningError::InvalidOperand);
    }
    let mut residue = exponentiate(&shifted, &[1], &odd)?;
    for _ in 0..zeros {
        shift_left(&mut residue);
    }
    for bit in 0..zeros {
        residue[bit / 8] |= input[bit / 8] & (1 << (bit % 8));
    }
    Ok(residue)
}

fn primality(candidate: &[u8], rounds: u64) -> Result<()> {
    require!(
        candidate[31] & 128 != 0 && candidate[0] & 3 == 3,
        MiningError::InvalidPrime
    );
    require!(rounds > 0 && rounds <= 64, MiningError::InvalidPrime);
    let mut d = candidate.to_vec();
    decrement(&mut d, 1);
    let minus_one = d.clone();
    shift_right(&mut d);
    let mut divisor = candidate.to_vec();
    decrement(&mut divisor, 3);
    let mut candidate_be = candidate.to_vec();
    candidate_be.reverse();
    for round in 0..rounds {
        let mut round_be = [0u8; 32];
        round_be[24..].copy_from_slice(&round.to_be_bytes());
        let first = solana_keccak_hasher::hashv(&[b"PERP-mr", &candidate_be, &round_be, &[0]]);
        let second = solana_keccak_hasher::hashv(&[b"PERP-mr", &candidate_be, &round_be, &[1]]);
        let mut wide = [first.as_ref(), second.as_ref()].concat();
        wide.reverse();
        let mut witness = reduce_even(&wide, &divisor)?;
        increment(&mut witness, 2);
        let result = exponentiate(&witness, &d, candidate)?;
        let one = result[0] == 1 && result[1..].iter().all(|byte| *byte == 0);
        require!(one || result == minus_one, MiningError::InvalidPrime);
    }
    Ok(())
}

fn verify_equation(data: &[u8; 1072]) -> Result<()> {
    let n = &data[..256];
    let g = &data[256..512];
    let y = &data[512..768];
    let pi = &data[768..1024];
    let ell = &data[1024..1056];
    let steps = u64::from_le_bytes(data[1056..1064].try_into().unwrap());
    let rounds = u64::from_le_bytes(data[1064..].try_into().unwrap());
    require!(
        n[255] & 128 != 0 && n[0] & 1 != 0,
        MiningError::InvalidOperand
    );
    require!(
        less_or_equal(g, n) && less_or_equal(y, n) && less_or_equal(pi, n),
        MiningError::InvalidOperand
    );
    primality(ell, rounds)?;
    let r = exponentiate(&[2], &steps.to_le_bytes(), ell)?;
    let first = exponentiate(pi, ell, n)?;
    let second = exponentiate(g, &r, n)?;
    let multiplied = product(&first, &second);
    let checked = canonical(exponentiate(&multiplied, &[1], n)?, n);
    require!(checked.as_slice() == y, MiningError::InvalidProof);
    Ok(())
}
