use anchor_lang::prelude::*;
#[cfg(feature = "modexp-probe")]
mod modexp_probe;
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
        #[cfg(not(feature = "modexp-probe"))]
        {
            let _ = ctx;
            Err(MiningError::ModexpProbeDisabled.into())
        }
        #[cfg(feature = "modexp-probe")]
        {
            let state = &mut ctx.accounts.verification;
            require!(state.verified == 0, MiningError::AlreadyVerified);
            require!(
                state.length == state.data.len() as u64,
                MiningError::InvalidLength
            );
            modexp_probe::verify_equation(state.data[..1072].try_into().unwrap())?;
            // Arithmetic-only conditional feature probe cannot set the full
            // predicate acceptance flag used by the software verifier.
            state.software_result[..8].copy_from_slice(&1u64.to_le_bytes());
            Ok(())
        }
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
    ModexpProbeDisabled,
}
