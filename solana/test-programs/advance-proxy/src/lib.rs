//! Adversarial local-SVM fixture; never part of native currency deployment.
use anchor_lang::{prelude::*, CpiContext, InstructionData};

declare_id!("3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA");

#[program]
pub mod coremine_advance_proxy {
    use super::*;
    pub fn record_commitment(
        context: &mut Context<ForwardRecordAccountConstraints>,
        value: [u8; 32],
    ) -> Result<()> {
        let accounts = &mut context.accounts;
        CpiContext::new(
            &coremine_program::ID,
            coremine_program::instructions::native::__cpi_accounts_recordcommitmentaccountconstraints::RecordCommitmentAccountConstraints {
                payer: accounts.payer.try_to_cpi_handle_mut()?,
                currency: accounts.currency.to_cpi_handle(),
                epoch: accounts.epoch.try_to_cpi_handle_mut()?,
                commitment: accounts.commitment.try_to_cpi_handle_mut()?,
                system_program: accounts.system_program.to_cpi_handle(),
                instructions: accounts.instructions.to_cpi_handle(),
            },
        ).invoke(&coremine_program::instruction::RecordCommitment { value }.data())
    }
    /// The fixture signs only its genuine recipient PDA; it cannot sign a wallet.
    pub fn admit_native_tip(
        context: &mut Context<ForwardTipAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
    ) -> Result<()> {
        let bump = [context.bumps.recipient];
        let seeds = [b"tip-recipient".as_ref(), bump.as_ref()];
        let accounts = &mut context.accounts;
        CpiContext::new_with_signer(
            &coremine_program::ID,
            coremine_program::instructions::tip::__cpi_accounts_admitnativetipaccountconstraints::AdmitNativeTipAccountConstraints {
                payer: accounts.payer.try_to_cpi_handle_mut()?,
                currency: accounts.currency.to_cpi_handle(),
                epoch: accounts.epoch.try_to_cpi_handle_mut()?,
                verification: accounts.verification.to_cpi_handle(),
                commitment: accounts.commitment.to_cpi_handle(),
                claim: accounts.claim.try_to_cpi_handle_mut()?,
                tip_terms: accounts.tip_terms.try_to_cpi_handle_mut()?,
                recipient_authority: Some(accounts.recipient.to_cpi_handle()),
                system_program: accounts.system_program.to_cpi_handle(),
                instructions: accounts.instructions.to_cpi_handle(),
            }, &[&seeds[..]],
        ).invoke(&coremine_program::instruction::AdmitNativeTip { tip, payee }.data())
    }
}

#[derive(Accounts)]
pub struct ForwardRecordAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    pub currency: Account<coremine_program::NativeCurrency>,
    #[account(mut)]
    pub epoch: Account<coremine_program::NativeEpoch>,
    /// CHECK: the actual mining program performs initialization and PDA checks.
    #[account(mut)]
    pub commitment: UncheckedAccount,
    pub system_program: Program<System>,
    /// CHECK: passed through to the mining program's canonical sysvar constraint.
    pub instructions: UncheckedAccount,
    #[account(executable)]
    pub mining_program: Program<coremine_program::NativeMiningProgram>,
}

#[derive(Accounts)]
pub struct ForwardTipAccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    pub currency: Account<coremine_program::NativeCurrency>,

    #[account(mut)]
    pub epoch: Account<coremine_program::NativeEpoch>,

    pub verification: Account<coremine_program::NativeVerification>,

    pub commitment: Account<coremine_program::NativeCommitment>,

    /// CHECK: the actual Mine validates and initializes its own claim PDA.
    #[account(mut)]
    pub claim: UncheckedAccount,

    /// CHECK: the actual Mine validates and initializes its own immutable terms.
    #[account(mut)]
    pub tip_terms: UncheckedAccount,

    /// CHECK: runtime invoke_signed authenticates this exact fixture-owned PDA.
    #[account(seeds=[b"tip-recipient"],bump)]
    pub recipient: UncheckedAccount,

    pub system_program: Program<System>,

    /// CHECK: forwarded to the Mine's fixed canonical Instructions sysvar constraint.
    pub instructions: UncheckedAccount,

    #[account(executable)]
    pub mining_program: Program<coremine_program::NativeMiningProgram>,
}
