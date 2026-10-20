use super::{
    admission::{admit, authorize_handoff, Admission, Authority, Evidence, Handoff, Tip, Work},
    pda_tip::PDA_TIP_CONSENT_SEED,
    tip::TIP_SEED,
};
use crate::state::native::*;
use anchor_lang::{address, prelude::*};
/// Genuine recipient invoke_signed consent is valid for exactly the matching
/// top-level admission two positions later, with the canonical Check in between.
pub fn authorize_native_pda_root_tip(
    context: &mut Context<AuthorizeNativePdaRootTipAccountConstraints>,
    tip: u64,
    payee: Option<Address>,
) -> Result<()> {
    let accounts = &mut context.accounts;
    authorize_handoff(
        Handoff {
            payer: &accounts.payer,
            currency: &accounts.currency,
            epoch: &accounts.epoch,
            verification: &accounts.verification,
            evidence: *accounts.membership.address(),
            claim: *accounts.claim.address(),
            terms: *accounts.tip_terms.address(),
            consent: &mut accounts.consent,
            consent_bump: context.bumps.consent,
            recipient: &accounts.recipient,
            system_program: *accounts.system_program.address(),
            instructions: &accounts.instructions,
        },
        Admission::Root,
        tip,
        payee,
    )
}

/// Preserve the existing top-level/adjacent-advance guard; the authenticated
/// consumed handoff supplies recipient self-authority, never a fee-payer grant.
pub fn admit_native_pda_root_tip(
    context: &mut Context<AdmitNativePdaRootTipAccountConstraints>,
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
        Evidence::Root(&accounts.membership),
        Authority::Pda {
            consent: &accounts.consent,
            tip: Tip {
                terms: &mut accounts.tip_terms,
                terms_bump: context.bumps.tip_terms,
                tip,
                payee,
            },
        },
    )
}

#[derive(Accounts)]
pub struct AuthorizeNativePdaRootTipAccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,

    #[account(seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,

    #[account(seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,

    #[account(seeds=[super::roots::ROOT_PATH_SEED,verification.address().as_ref(),membership.authority.as_ref(),&membership.binding],bump=membership.bump)]
    pub membership: Account<NativeRootPath>,

    /// CHECK: only its exact canonical future claim address is used, not its data.
    #[account(seeds=[b"native-claim",epoch.address().as_ref(),verification.recipient.as_ref()],bump)]
    pub claim: UncheckedAccount,

    /// CHECK: only its exact canonical future terms address is used, not its data.
    #[account(seeds=[TIP_SEED,claim.address().as_ref()],bump)]
    pub tip_terms: UncheckedAccount,

    #[account(init,payer=payer,seeds=[PDA_TIP_CONSENT_SEED,claim.address().as_ref()],bump)]
    pub consent: Account<NativePdaTipConsent>,

    #[account(address=verification.recipient)]
    pub recipient: Signer,

    pub system_program: Program<System>,

    /// CHECK: only the genuine runtime Instructions sysvar is accepted.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}

#[derive(Accounts)]
pub struct AdmitNativePdaRootTipAccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,

    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,

    #[account(seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,

    #[account(seeds=[super::roots::ROOT_PATH_SEED,verification.address().as_ref(),membership.authority.as_ref(),&membership.binding],bump=membership.bump)]
    pub membership: Account<NativeRootPath>,

    #[account(init_if_needed,payer=payer,seeds=[b"native-claim",epoch.address().as_ref(),verification.recipient.as_ref()],bump)]
    pub claim: Account<NativeClaim>,

    #[account(init,payer=payer,seeds=[TIP_SEED,claim.address().as_ref()],bump)]
    pub tip_terms: Account<NativeTip>,

    #[account(mut,close=payer,seeds=[PDA_TIP_CONSENT_SEED,claim.address().as_ref()],bump=consent.bump)]
    pub consent: Account<NativePdaTipConsent>,

    pub system_program: Program<System>,

    /// CHECK: only the genuine runtime Instructions sysvar is accepted.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
