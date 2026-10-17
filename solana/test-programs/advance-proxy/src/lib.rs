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
