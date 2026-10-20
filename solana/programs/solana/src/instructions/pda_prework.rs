use super::{
    native::now, prefix::{previous_advance, require_advance}, tip::tip_authorization_hash,
};
use crate::{lifecycle, state::native::*, MiningError};
use anchor_lang::{address, pinocchio::sysvars::instructions::Instructions, prelude::*};
pub const PDA_WORK_CONSENT_SEED: &[u8] = b"native-pda-work-consent-v1";

/// The runtime must authenticate the recipient PDA before any mining work.
/// Receipt authority is independent of the sponsor and never grants rewards.
pub fn authorize_native_pda_work(
    context: &mut Context<AuthorizeNativePdaWorkAccountConstraints>,
    tip: u64,
    payee: Option<Address>,
) -> Result<()> {
    let accounts = &mut context.accounts;
    let history = Instructions::try_from(accounts.instructions.as_ref())?;
    let current = history.get_instruction_relative(0)?;
    require!(
        current.get_program_id() != &crate::ID && !accounts.recipient.address().is_on_curve(),
        MiningError::TipNotAuthorized
    );
    previous_advance(&history, accounts.currency.address())?;
    require!(
        accounts.epoch.currency == *accounts.currency.address(),
        MiningError::WrongDomain
    );
    require!(
        lifecycle::in_commit_window(&accounts.epoch, now()?),
        MiningError::WrongWindow
    );
    require!(
        tip > 0 && tip <= accounts.currency.epoch_budget,
        MiningError::TipAboveMaximum
    );
    let receipt = &mut accounts.receipt;
    receipt.currency = *accounts.currency.address();
    receipt.epoch = *accounts.epoch.address();
    receipt.recipient = *accounts.recipient.address();
    receipt.controller = *current.get_program_id();
    receipt.rent_recipient = *accounts.payer.address();
    receipt.authorization = tip_authorization_hash(
        &accounts.currency,
        accounts.currency.address(),
        accounts.epoch.address(),
        accounts.epoch.number,
        accounts.recipient.address(),
        tip,
        payee,
    );
    receipt.seed = accounts.epoch.seed;
    receipt.number = accounts.epoch.number;
    receipt.proof_deadline = accounts.epoch.proof_deadline;
    receipt.created_slot = Clock::get()?.slot;
    receipt.created_time = now()?;
    receipt.bump = context.bumps.receipt;
    Ok(())
}

pub fn close_native_pda_work(
    context: &mut Context<CloseNativePdaWorkAccountConstraints>,
) -> Result<()> {
    require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    require!(
        context.accounts.receipt.currency == *context.accounts.currency.address(),
        MiningError::WrongDomain
    );
    require!(
        lifecycle::receipt_retired(context.accounts.receipt.proof_deadline, now()?),
        MiningError::NotFinal
    );
    Ok(())
}

#[derive(Accounts)]
pub struct AuthorizeNativePdaWorkAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    /// Genuine off-curve signer authority is supplied by the runtime, not data.
    pub recipient: Signer,
    #[account(init,payer=payer,seeds=[PDA_WORK_CONSENT_SEED,currency.address().as_ref(),epoch.address().as_ref(),recipient.address().as_ref()],bump)]
    pub receipt: Account<NativePdaWorkConsent>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime Instructions sysvar only.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}

#[derive(Accounts)]
pub struct CloseNativePdaWorkAccountConstraints {
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,close=refund,seeds=[PDA_WORK_CONSENT_SEED,currency.address().as_ref(),receipt.epoch.as_ref(),receipt.recipient.as_ref()],bump=receipt.bump)]
    pub receipt: Account<NativePdaWorkConsent>,
    /// CHECK: immutable refund destination, never caller-selected.
    #[account(mut,address=receipt.rent_recipient)]
    pub refund: UncheckedAccount,
    /// CHECK: canonical runtime Instructions sysvar only.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
