use anchor_lang::prelude::*;
pub mod emission;
pub mod instructions;
pub mod lifecycle;
#[cfg(feature = "modexp-probe")]
mod modexp_probe;
pub mod software;
pub mod state;
pub mod verifier;
pub use instructions::advance::*;
pub use instructions::airdrop::*;
pub use instructions::helper::*;
pub use instructions::native::*;
pub use instructions::pda_tip::*;
pub use instructions::pda_prework::*;
pub use instructions::roots::*;
pub use instructions::pda_root_tip::*;
pub use instructions::tip::*;
pub use state::native::*;

declare_id!("268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm");

/// Total bytes of one native proof payload, uploaded in `write_native_proof` chunks.
#[constant]
pub const NATIVE_PROOF_BYTES: u64 = verifier::layout::PAYLOAD_BYTES as u64;
/// `advance_native_proof` steps that verify one uploaded proof.
#[constant]
pub const NATIVE_PROOF_STEPS: u64 = verifier::STEPS;
/// Compute units one `advance_native_proof` transaction stays within.
#[constant]
pub const NATIVE_PROOF_STEP_COMPUTE_UNITS: u64 = verifier::STEP_COMPUTE_UNITS;

/// Native currency instructions and the retained published-vector verifier diagnostics.
/// Diagnostic arithmetic acceptance is separate from native claim admission.
#[program]
pub mod solana {
    use super::*;

    pub fn record_native_root(context:&mut Context<RecordNativeRootAccountConstraints>,value:[u8;32])->Result<()> {instructions::roots::record_native_root(context,value)}
    pub fn record_native_leaves(context:&mut Context<RecordNativeRootAccountConstraints>,value:[u8;32],commitments:Vec<[u8;32]>)->Result<()> {instructions::roots::record_native_leaves(context,value,commitments)}
    pub fn begin_native_root_path(context:&mut Context<BeginNativeRootPathAccountConstraints>,binding:[u8;32],position:u64,length:u64,path_hash:[u8;32],tip:u64,payee:Option<Address>)->Result<()> {instructions::roots::begin_native_root_path(context,binding,position,length,path_hash,tip,payee)}
    pub fn write_native_root_path(context:&mut Context<WriteNativeRootPathAccountConstraints>,expected_cursor:u64,siblings:Vec<[u8;32]>)->Result<()> {instructions::roots::write_native_root_path(context,expected_cursor,siblings)}
    pub fn close_native_root_path(context:&mut Context<CloseNativeRootPathAccountConstraints>)->Result<()> {instructions::roots::close_native_root_path(context)}
    pub fn close_native_root(context:&mut Context<CloseNativeRootAccountConstraints>)->Result<()> {instructions::roots::close_native_root(context)}
    pub fn admit_native_root_proof(context:&mut Context<AdmitNativeRootProofAccountConstraints>)->Result<()> {instructions::roots::admit_native_root_proof(context)}
    pub fn admit_native_root_tip(context:&mut Context<AdmitNativeRootTipAccountConstraints>,tip:u64,payee:Option<Address>)->Result<()> {instructions::roots::admit_native_root_tip(context,tip,payee)}
    pub fn authorize_native_pda_root_tip(context:&mut Context<AuthorizeNativePdaRootTipAccountConstraints>,tip:u64,payee:Option<Address>)->Result<()> {instructions::pda_root_tip::authorize_native_pda_root_tip(context,tip,payee)}
    pub fn admit_native_pda_root_tip(context:&mut Context<AdmitNativePdaRootTipAccountConstraints>,tip:u64,payee:Option<Address>)->Result<()> {instructions::pda_root_tip::admit_native_pda_root_tip(context,tip,payee)}
    pub fn create_currency_v3(
        context: &mut Context<CreateCurrencyV3AccountConstraints>,
        parameters: CurrencyParameters,
        airdrop_root: [u8; 32],
    ) -> Result<()> {
        instructions::airdrop::create_currency_v3(context, parameters, airdrop_root)
    }

    pub fn claim_native_airdrop(
        context: &mut Context<ClaimNativeAirdropAccountConstraints>,
        recipient_address: Address,
        amount: u64,
        position: u64,
        path: Vec<[u8; 32]>,
    ) -> Result<()> {
        instructions::airdrop::claim_native_airdrop(
            context,
            recipient_address,
            amount,
            position,
            path,
        )
    }

    pub fn claim_native_airdrop_staged(
        context: &mut Context<ClaimNativeAirdropStagedAccountConstraints>,
    ) -> Result<()> {
        instructions::airdrop::claim_native_airdrop_staged(context)
    }

    pub fn create_currency_v2(
        context: &mut Context<CreateCurrencyV2AccountConstraints>,
        parameters: CurrencyParameters,
    ) -> Result<()> {
        instructions::native::create_currency_v2(context, parameters)
    }

    pub fn start_epoch(
        context: &mut Context<StartEpochAccountConstraints>,
        number: u64,
    ) -> Result<()> {
        instructions::native::start_epoch(context, number)
    }
    pub fn advance_epoch(context: &mut Context<AdvanceEpochAccountConstraints>) -> Result<()> {
        instructions::advance::advance_epoch(context)
    }
    pub fn check_epoch_advance(
        context: &mut Context<CheckEpochAdvanceAccountConstraints>,
    ) -> Result<()> {
        instructions::advance::check_epoch_advance(context)
    }
    pub fn fix_seed(context: &mut Context<FixSeedAccountConstraints>) -> Result<()> {
        instructions::native::fix_seed(context)
    }
    pub fn record_commitment(
        context: &mut Context<RecordCommitmentAccountConstraints>,
        value: [u8; 32],
    ) -> Result<()> {
        instructions::native::record_commitment(context, value)
    }

    pub fn begin_native_proof(
        context: &mut Context<BeginNativeProofAccountConstraints>,
        transcript: [u8; 32],
        recipient: Address,
        hint: u16,
    ) -> Result<()> {
        instructions::native::begin_native_proof(context, transcript, recipient, hint)
    }
    pub fn write_native_proof(
        context: &mut Context<WriteNativeProofAccountConstraints>,
        expected_offset: u64,
        chunk: Vec<u8>,
    ) -> Result<()> {
        instructions::native::write_native_proof(context, expected_offset, chunk)
    }
    pub fn advance_native_proof(
        context: &mut Context<AdvanceNativeProofAccountConstraints>,
        expected_sequence: u64,
    ) -> Result<()> {
        instructions::native::advance_native_proof(context, expected_sequence)
    }
    pub fn register_helper(
        context: &mut Context<RegisterHelperAccountConstraints>,
        helper: Address,
        expires: u64,
        max_claims: u64,
    ) -> Result<()> {
        instructions::helper::register_helper(context, helper, expires, max_claims)
    }
    pub fn revoke_helper(context: &mut Context<RevokeHelperAccountConstraints>) -> Result<()> {
        instructions::helper::revoke_helper(context)
    }
    pub fn advance_native_proof_batch(
        context: &mut Context<AdvanceNativeProofAccountConstraints>,
        expected_sequence: u64,
        work: u64,
    ) -> Result<()> {
        instructions::native::advance_native_proof_batch(context, expected_sequence, work)
    }
    pub fn admit_native_proof(
        context: &mut Context<AdmitNativeProofAccountConstraints>,
    ) -> Result<()> {
        instructions::native::admit_native_proof(context)
    }
    pub fn admit_native_tip(
        context: &mut Context<AdmitNativeTipAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
    ) -> Result<()> {
        instructions::tip::admit_native_tip(context, tip, payee)
    }
    pub fn authorize_native_pda_tip(
        context: &mut Context<AuthorizeNativePdaTipAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
    ) -> Result<()> {
        instructions::pda_tip::authorize_native_pda_tip(context, tip, payee)
    }
    pub fn authorize_native_pda_work(
        context: &mut Context<AuthorizeNativePdaWorkAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
    ) -> Result<()> {
        instructions::pda_prework::authorize_native_pda_work(context, tip, payee)
    }
    pub fn close_native_pda_work(
        context: &mut Context<CloseNativePdaWorkAccountConstraints>,
    ) -> Result<()> {
        instructions::pda_prework::close_native_pda_work(context)
    }
    pub fn admit_native_pda_tip(
        context: &mut Context<AdmitNativePdaTipAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
    ) -> Result<()> {
        instructions::pda_tip::admit_native_pda_tip(context, tip, payee)
    }

    pub fn collect_native_tip(
        context: &mut Context<CollectNativeTipAccountConstraints>,
    ) -> Result<()> {
        instructions::tip::collect_native_tip(context)
    }
    pub fn close_native_tip(context: &mut Context<CloseNativeTipAccountConstraints>) -> Result<()> {
        instructions::tip::close_native_tip(context)
    }

    pub fn collect_native_claim(
        context: &mut Context<CollectNativeClaimAccountConstraints>,
    ) -> Result<()> {
        instructions::native::collect_native_claim(context)
    }
    pub fn close_native_proof(
        context: &mut Context<CloseNativeProofAccountConstraints>,
    ) -> Result<()> {
        instructions::native::close_native_proof(context)
    }
    pub fn close_native_claim(
        context: &mut Context<CloseNativeClaimAccountConstraints>,
    ) -> Result<()> {
        instructions::native::close_native_claim(context)
    }
    pub fn close_native_commitment(
        context: &mut Context<CloseNativeCommitmentAccountConstraints>,
    ) -> Result<()> {
        instructions::native::close_native_commitment(context)
    }
    pub fn close_native_epoch(
        context: &mut Context<CloseNativeEpochAccountConstraints>,
    ) -> Result<()> {
        instructions::native::close_native_epoch(context)
    }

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
            state.verified == 0 && state.phase == verifier::phase::BIND,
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
        let n = U2048::from_le_slice(&state.data[verifier::layout::MODULUS]);
        let odd = Odd::new(n).expect("validated odd modulus");
        let params = FixedMontyParams::new_vartime(odd);
        let value = U2048::from_le_slice(&state.data[verifier::layout::BASE]);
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
        software::primality_slice(&state.data[verifier::layout::PRIME], 0, rounds)?;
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
            modexp_probe::verify_equation(state.data[..verifier::layout::CONTEXT.start].try_into().unwrap())?;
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
    InvalidConfiguration,
    WrongDomain,
    WrongWindow,
    SeedUnavailable,
    CommitmentMissing,
    DuplicateClaim,
    NotFinal,
    SupplyExceeded,
    IntegerOverflow,
    ClockOutOfRange,
    TokenConservation,
    EpochAdvanceRequired,
    TipAboveMaximum,
    TipNotAuthorized,
    InvalidTipRoute,
    InvalidPdaTipConsent,
    HelperNotAuthorized,
    HelperExpired,
    HelperQuotaExhausted,
    HelperTermsInvalid,
}
