use super::{
    advance::require_advance,
    native::{now, verified_work},
    tip::{
        complete_tip_admission, tip_authorization_hash, TipAdmission, TipCommitmentEvidence,
        TIP_SEED,
    },
};
use crate::{state::native::*, MiningError};
use anchor_lang::{
    address, pinocchio::sysvars::instructions::Instructions, prelude::*, Discriminator,
    InstructionData,
};

pub const PDA_TIP_CONSENT_SEED: &[u8] = b"native-pda-tip-consent-v1";

pub(crate) fn binding(
    currency: &Account<NativeCurrency>,
    epoch: &Account<NativeEpoch>,
    verification: &Account<NativeVerification>,
    commitment: &Address,
    claim: &Address,
    terms: &Address,
    payer: &Address,
    controller: &Address,
    tip: u64,
    payee: Option<Address>,
) -> [u8; 32] {
    let consent = tip_authorization_hash(
        currency,
        currency.address(),
        epoch.address(),
        epoch.number,
        &verification.recipient,
        tip,
        payee,
    );
    solana_keccak_hasher::hashv(&[
        b"Coremine-Solana-PDA-tip-handoff-v1",
        &consent,
        verification.address().as_ref(),
        &verification.core.transcript,
        commitment.as_ref(),
        claim.as_ref(),
        terms.as_ref(),
        payer.as_ref(),
        controller.as_ref(),
    ])
    .to_bytes()
}
pub(crate) fn previous_advance<T: core::ops::Deref<Target = [u8]>>(
    history: &Instructions<T>,
    currency: &Address,
) -> Result<()> {
    let previous = history
        .get_instruction_relative(-1)
        .map_err(|_| MiningError::EpochAdvanceRequired)?;
    require!(
        previous.get_program_id() == &crate::ID,
        MiningError::EpochAdvanceRequired
    );
    let position =
        if previous.get_instruction_data() == crate::instruction::AdvanceEpoch::DISCRIMINATOR {
            1
        } else if previous.get_instruction_data()
            == crate::instruction::CheckEpochAdvance::DISCRIMINATOR
        {
            0
        } else {
            return Err(MiningError::EpochAdvanceRequired.into());
        };
    require!(
        previous.get_instruction_account_at(position)?.key == *currency,
        MiningError::WrongDomain
    );
    Ok(())
}

/// Genuine recipient invoke_signed consent is valid for exactly the matching
/// top-level admission two positions later, with the canonical Check in between.
pub fn authorize_native_pda_tip(
    context: &mut Context<AuthorizeNativePdaTipAccountConstraints>,
    tip: u64,
    payee: Option<Address>,
) -> Result<()> {
    let accounts = &mut context.accounts;
    let history = Instructions::try_from(accounts.instructions.as_ref())?;
    let current = history.get_instruction_relative(0)?;
    require!(
        current.get_program_id() != &crate::ID,
        MiningError::InvalidPdaTipConsent
    );
    // An off-curve Signer cannot be supplied by an outer transaction key. The
    // runtime must have authenticated it through a caller's real invoke_signed.
    require!(
        !accounts.recipient.address().is_on_curve()
            && *accounts.recipient.address() == accounts.verification.recipient,
        MiningError::TipNotAuthorized
    );
    previous_advance(&history, accounts.currency.address())?;
    require!(
        tip > 0 && tip <= accounts.currency.epoch_budget,
        MiningError::TipAboveMaximum
    );
    verified_work(
        &accounts.currency,
        &accounts.epoch,
        &accounts.verification,
        accounts.currency.address(),
        accounts.epoch.address(),
    )?;
    let next = history
        .get_instruction_relative(1)
        .map_err(|_| MiningError::InvalidPdaTipConsent)?;
    require!(
        next.get_program_id() == &crate::ID
            && next.get_instruction_data() == crate::instruction::CheckEpochAdvance::DISCRIMINATOR
            && next.num_account_metas() == 3
            && next.get_instruction_account_at(0)?.key == *accounts.currency.address()
            && next.get_instruction_account_at(2)?.key
                == address!("SysvarS1otHashes111111111111111111111111111"),
        MiningError::InvalidPdaTipConsent
    );
    let latest = if accounts.currency.latest_epoch == 0 {
        crate::ID
    } else {
        Address::find_program_address(
            &[
                b"native-epoch",
                accounts.currency.address().as_ref(),
                &accounts.currency.latest_epoch.to_le_bytes(),
            ],
            &crate::ID,
        )
        .0
    };
    require!(
        next.get_instruction_account_at(1)?.key == latest,
        MiningError::WrongDomain
    );
    let admission = history
        .get_instruction_relative(2)
        .map_err(|_| MiningError::InvalidPdaTipConsent)?;
    require!(
        admission.get_program_id() == &crate::ID
            && admission.get_instruction_data()
                == crate::instruction::AdmitNativePdaTip { tip, payee }.data()
            && admission.num_account_metas() == 10,
        MiningError::InvalidPdaTipConsent
    );
    let expected = [
        *accounts.payer.address(),
        *accounts.currency.address(),
        *accounts.epoch.address(),
        *accounts.verification.address(),
        *accounts.commitment.address(),
        *accounts.claim.address(),
        *accounts.tip_terms.address(),
        *accounts.consent.address(),
        *accounts.system_program.address(),
        *accounts.instructions.address(),
    ];
    for (index, expected) in expected.iter().enumerate() {
        require!(
            admission.get_instruction_account_at(index)?.key == *expected,
            MiningError::InvalidPdaTipConsent
        );
    }
    require!(
        admission.get_instruction_account_at(0)?.is_signer(),
        MiningError::InvalidPdaTipConsent
    );
    let consent = &mut accounts.consent;
    consent.binding = binding(
        &accounts.currency,
        &accounts.epoch,
        &accounts.verification,
        accounts.commitment.address(),
        accounts.claim.address(),
        accounts.tip_terms.address(),
        accounts.payer.address(),
        current.get_program_id(),
        tip,
        payee,
    );
    consent.recipient = *accounts.recipient.address();
    consent.rent_recipient = *accounts.payer.address();
    consent.controller = *current.get_program_id();
    consent.slot = Clock::get()?.slot;
    consent.timestamp = now()?;
    consent.instruction_index = history.load_current_index();
    consent.bump = context.bumps.consent;
    Ok(())
}

/// Preserve the existing top-level/adjacent-advance guard; the authenticated
/// consumed handoff supplies recipient self-authority, never a fee-payer grant.
pub fn admit_native_pda_tip(
    context: &mut Context<AdmitNativePdaTipAccountConstraints>,
    tip: u64,
    payee: Option<Address>,
) -> Result<()> {
    let accounts = &mut context.accounts;
    require_advance(accounts.currency.address(), &accounts.instructions)?;
    let history = Instructions::try_from(accounts.instructions.as_ref())?;
    let consent = &accounts.consent;
    require!(
        consent.recipient == accounts.verification.recipient
            && consent.rent_recipient == *accounts.payer.address()
            && consent.slot == Clock::get()?.slot
            && consent.timestamp == now()?
            && consent.instruction_index.checked_add(2) == Some(history.load_current_index())
            && history.get_instruction_relative(-2)?.get_program_id() == &consent.controller
            && history.get_instruction_relative(-1)?.get_instruction_data()
                == crate::instruction::CheckEpochAdvance::DISCRIMINATOR
            && consent.binding
                == binding(
                    &accounts.currency,
                    &accounts.epoch,
                    &accounts.verification,
                    accounts.commitment.address(),
                    accounts.claim.address(),
                    accounts.tip_terms.address(),
                    accounts.payer.address(),
                    &consent.controller,
                    tip,
                    payee
                ),
        MiningError::InvalidPdaTipConsent
    );
    complete_tip_admission(
        TipAdmission {
            currency: &accounts.currency,
            epoch: &mut accounts.epoch,
            verification: &accounts.verification,
            commitment: TipCommitmentEvidence::Direct(&accounts.commitment),
            claim: &mut accounts.claim,
            terms: &mut accounts.tip_terms,
            payer: &accounts.payer,
            claim_bump: context.bumps.claim,
            terms_bump: context.bumps.tip_terms,
        },
        tip,
        payee,
        consent.recipient,
    )
}

#[derive(Accounts)]
pub struct AuthorizeNativePdaTipAccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,

    #[account(seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,

    #[account(seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,

    #[account(seeds=[b"native-commit",epoch.address().as_ref(),&commitment.value],bump=commitment.bump)]
    pub commitment: Account<NativeCommitment>,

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
pub struct AdmitNativePdaTipAccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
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

    #[account(mut,close=payer,seeds=[PDA_TIP_CONSENT_SEED,claim.address().as_ref()],bump=consent.bump)]
    pub consent: Account<NativePdaTipConsent>,

    pub system_program: Program<System>,

    /// CHECK: only the genuine runtime Instructions sysvar is accepted.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
