use super::{
    admission::{admit, Authority, Evidence, Tip, Work},
    prefix::require_advance,
    native::{now, word},
    settlement::{settle, Route, Settlement},
};
use crate::{lifecycle, state::native::*, MiningError};
use anchor_lang::{address, prelude::*};
use anchor_spl::{
    mint, token,
    token_interface::{Mint, TokenAccount, TokenInterface},
};
use coremine_token_gate as gate;

pub const TIP_SEED: &[u8] = b"native-tip-v1";
pub const TIPPED_CLAIM: u64 = 2;

pub fn tip_commitment(fingerprint: &[u8; 32], tip: u64, payee: Option<Address>) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[
        b"Coremine-solana-tip-v1",
        fingerprint,
        &word(tip),
        &[u8::from(payee.is_some())],
        payee.unwrap_or_default().as_ref(),
    ])
    .to_bytes()
}
pub fn tip_authorization_hash(
    config: &NativeCurrency,
    currency: &Address,
    epoch: &Address,
    number: u64,
    recipient: &Address,
    tip: u64,
    payee: Option<Address>,
) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[
        b"Coremine-Solana-tip-consent-v1",
        &config.genesis,
        crate::ID.as_ref(),
        currency.as_ref(),
        epoch.as_ref(),
        &word(number),
        recipient.as_ref(),
        &word(tip),
        &[u8::from(payee.is_some())],
        payee.unwrap_or_default().as_ref(),
    ])
    .to_bytes()
}
pub fn admit_native_tip(
    context: &mut Context<AdmitNativeTipAccountConstraints>,
    tip: u64,
    payee: Option<Address>,
) -> Result<()> {
    let accounts = &mut context.accounts;
    admit(
        Work {
            payer: &accounts.payer,
            currency: &accounts.currency,
            epoch: &mut accounts.epoch,
            verification: &accounts.verification,
            claim: &mut accounts.claim,
            claim_bump: context.bumps.claim,
            instructions: &accounts.instructions,
        },
        Evidence::Direct(&accounts.commitment),
        Authority::Key {
            co_signer: accounts.recipient_authority.as_ref(),
            tip: Tip {
                terms: &mut accounts.tip_terms,
                terms_bump: context.bumps.tip_terms,
                tip,
                payee,
            },
        },
    )
}

pub fn collect_native_tip(context: &mut Context<CollectNativeTipAccountConstraints>) -> Result<()> {
    require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    let accounts = &mut context.accounts;
    let settled = settle(
        Settlement {
            currency: &mut accounts.currency,
            epoch: &mut accounts.epoch,
            claim: &mut accounts.claim,
            supply: &mut accounts.supply,
            mint: &mut accounts.mint,
            destination: &mut accounts.destination,
            token_program: &accounts.token_program,
        },
        Route::Tipped {
            terms: &mut accounts.tip_terms,
            payee: accounts.payee_destination.as_mut(),
        },
    )?;
    emit!(NativeTipCollected {
        currency: *accounts.currency.address(),
        epoch: *accounts.epoch.address(),
        recipient: accounts.claim.recipient,
        // The principal, also on a self-tip, where the recipient is credited
        // principal + tip (see `NativeTipCollected`).
        recipient_paid: settled.principal,
        tip_paid: settled.tip_paid,
        paid_to: accounts.tip_terms.paid_to,
        collector: *accounts.payer.address()
    });
    Ok(())
}
pub fn close_native_tip(context: &mut Context<CloseNativeTipAccountConstraints>) -> Result<()> {
    require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    require!(
        context.accounts.tip_terms.settled == 1
            && lifecycle::retired(context.accounts.tip_terms.expires, now()?),
        MiningError::NotFinal
    );
    Ok(())
}

#[derive(Accounts)]
pub struct AdmitNativeTipAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,
    #[account(seeds=[b"native-commit",epoch.address().as_ref(),&commitment.value],bump=commitment.bump)]
    pub commitment: Account<NativeCommitment>,
    #[account(init_if_needed,payer=payer,seeds=[b"native-claim",epoch.address().as_ref(),verification.recipient.as_ref()],bump)]
    pub claim: Account<NativeClaim>,
    #[account(init,payer=payer,seeds=[TIP_SEED,claim.address().as_ref()],bump)]
    pub tip_terms: Account<NativeTip>,
    // Omit for self-paid admission; a distinct recipient must really co-sign.
    #[account(address=verification.recipient)]
    pub recipient_authority: Option<Signer>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime sysvar authenticates the adjacent epoch prefix.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
pub struct CollectNativeTipAccountConstraints {
    pub payer: Signer,
    #[account(mut,seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(mut,seeds=[b"native-claim",epoch.address().as_ref(),claim.recipient.as_ref()],bump=claim.bump)]
    pub claim: Account<NativeClaim>,
    #[account(mut,seeds=[TIP_SEED,claim.address().as_ref()],bump=tip_terms.bump)]
    pub tip_terms: Account<NativeTip>,
    #[account(mut,address=currency.supply)]
    pub supply: Account<gate::NativeSupply>,
    pub token_gate_program: Program<gate::TokenGateProgram>,
    #[account(mut,address=currency.mint,mint::authority=supply,mint::decimals=currency.decimals,mint::token_program=token_program)]
    pub mint: InterfaceAccount<Mint>,
    #[account(mut,address=anchor_spl::associated_token::get_associated_token_address_with_program_id(&claim.recipient,mint.address(),token_program.address()),token::mint=mint,token::token_program=token_program)]
    pub destination: InterfaceAccount<TokenAccount>,
    #[account(mut,token::mint=mint,token::token_program=token_program)]
    pub payee_destination: Option<InterfaceAccount<TokenAccount>>,
    pub token_program: Interface<'static, TokenInterface>,
    /// CHECK: canonical runtime sysvar authenticates the adjacent epoch prefix.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
pub struct CloseNativeTipAccountConstraints {
    #[account(mut,close=refund,seeds=[TIP_SEED,tip_terms.claim.as_ref()],bump=tip_terms.bump)]
    pub tip_terms: Account<NativeTip>,
    /// CHECK: exact immutable original payer receives only its rent refund.
    #[account(mut,address=tip_terms.rent_recipient)]
    pub refund: UncheckedAccount,
    #[account(address=tip_terms.currency)]
    pub currency: Account<NativeCurrency>,
    /// CHECK: canonical runtime sysvar authenticates the adjacent epoch prefix.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[event]
pub struct NativeTipVerified {
    pub currency: Address,
    pub epoch: Address,
    pub recipient: Address,
    pub tip: u64,
    pub paid_to: Address,
    pub submitter: Address,
}
/// A tipped claim was collected.
///
/// Accounting: `recipient_paid + tip_paid` is always the whole reward minted.
/// `recipient_paid` is the **principal** (reward less the paid tip), not
/// necessarily the amount credited to the recipient's account:
/// * `paid_to != recipient`: the recipient's account is credited `recipient_paid`
///   and `paid_to`'s account `tip_paid`;
/// * `paid_to == recipient` (self-tip): the recipient's account is credited the
///   whole reward, `recipient_paid + tip_paid`, in one mint.
///
/// Net credit to the recipient = `recipient_paid + (paid_to == recipient ? tip_paid : 0)`.
#[event]
pub struct NativeTipCollected {
    pub currency: Address,
    pub epoch: Address,
    pub recipient: Address,
    /// The principal: reward less the paid tip. See the struct docs for the self-tip case.
    pub recipient_paid: u64,
    /// The tip, capped at the reward; credited to `paid_to` (the recipient on a self-tip).
    pub tip_paid: u64,
    pub paid_to: Address,
    pub collector: Address,
}
