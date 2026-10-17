use super::{
    advance::require_advance,
    native::{mined_ceiling, now, register_claim, verified_work, word},
};
use crate::{state::native::*, MiningError};
use anchor_lang::{address, prelude::*, CpiContext, InstructionData};
use anchor_spl::{
    mint, token,
    token_interface::{Mint, TokenAccount, TokenInterface},
};
use coremine_token_gate as gate;
use gate::instructions::__cpi_accounts_mintminedaccountconstraints::MintMinedAccountConstraints as MintMinedCpi;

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
pub(crate) fn precompile_authorized(
    instructions: &UncheckedAccount,
    recipient: &Address,
    digest: &[u8; 32],
) -> bool {
    use anchor_lang::pinocchio::sysvars::instructions::Instructions;
    use solana_ed25519_program::{Ed25519SignatureOffsets, DATA_START, SIGNATURE_OFFSETS_START};
    let Ok(history) = Instructions::try_from(instructions.as_ref()) else {
        return false;
    };
    // The precompile must execute immediately before the required epoch prefix.
    let Ok(instruction) = history.get_instruction_relative(-2) else {
        return false;
    };
    if instruction.get_program_id() != &address!("Ed25519SigVerify111111111111111111111111111") {
        return false;
    }
    let data = instruction.get_instruction_data();
    if data.len() != DATA_START + 32 + 64 + 32 || data[..2] != [1, 0] {
        return false;
    }
    let offsets = anchor_lang::bytemuck::pod_read_unaligned::<Ed25519SignatureOffsets>(
        &data[SIGNATURE_OFFSETS_START..DATA_START],
    );
    let expected = Ed25519SignatureOffsets {
        signature_offset: 48,
        signature_instruction_index: u16::MAX,
        public_key_offset: 16,
        public_key_instruction_index: u16::MAX,
        message_data_offset: 112,
        message_data_size: 32,
        message_instruction_index: u16::MAX,
    };
    offsets == expected && data[16..48] == recipient.as_ref()[..] && data[112..] == digest[..]
}
pub fn admit_native_tip(
    context: &mut Context<AdmitNativeTipAccountConstraints>,
    tip: u64,
    payee: Option<Address>,
) -> Result<()> {
    require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    let config = &context.accounts.currency;
    let epoch = &context.accounts.epoch;
    let proof = &context.accounts.verification;
    require!(
        tip > 0 && tip <= config.epoch_budget,
        MiningError::TipAboveMaximum
    );
    // A distinct recipient co-signs the actual admission transaction. If the fee
    // payer is the recipient, its existing Signer supplies that authentication.
    require!(
        context.accounts.payer.address() == &proof.recipient
            || context
                .accounts
                .recipient_authority
                .as_ref()
                .is_some_and(|signer| signer.address() == &proof.recipient)
            || precompile_authorized(
                &context.accounts.instructions,
                &proof.recipient,
                &tip_authorization_hash(
                    config,
                    config.address(),
                    epoch.address(),
                    epoch.number,
                    &proof.recipient,
                    tip,
                    payee
                )
            ),
        MiningError::TipNotAuthorized
    );
    complete_tip_admission(
        TipAdmission {
            currency: &context.accounts.currency,
            epoch: &mut context.accounts.epoch,
            verification: &context.accounts.verification,
            commitment: TipCommitmentEvidence::Direct(&context.accounts.commitment),
            claim: &mut context.accounts.claim,
            terms: &mut context.accounts.tip_terms,
            payer: &context.accounts.payer,
            claim_bump: context.bumps.claim,
            terms_bump: context.bumps.tip_terms,
        },
        tip,
        payee,
        *context.accounts.payer.address(),
    )
}

// Both recipient-key and authenticated PDA paths share exactly one claim/count
// and immutable route implementation. This context has no account initialization.
pub(crate) enum TipCommitmentEvidence<'a> {
    Direct(&'a Account<NativeCommitment>),
    Root(&'a Account<NativeRootPath>),
}
pub(crate) struct TipAdmission<'a> {
    pub currency: &'a Account<NativeCurrency>,
    pub epoch: &'a mut Account<NativeEpoch>,
    pub verification: &'a Account<NativeVerification>,
    pub commitment: TipCommitmentEvidence<'a>,
    pub claim: &'a mut Account<NativeClaim>,
    pub terms: &'a mut Account<NativeTip>,
    pub payer: &'a Signer,
    pub claim_bump: u8,
    pub terms_bump: u8,
}

pub(crate) fn complete_tip_admission(
    accounts: TipAdmission<'_>,
    tip: u64,
    payee: Option<Address>,
    logical_submitter: Address,
) -> Result<()> {
    let config = accounts.currency;
    let epoch = &*accounts.epoch;
    let proof = accounts.verification;
    require!(
        tip > 0 && tip <= config.epoch_budget,
        MiningError::TipAboveMaximum
    );
    let fingerprint = verified_work(config, epoch, proof, config.address(), epoch.address())?;
    let value = tip_commitment(&fingerprint, tip, payee);
    match accounts.commitment {
        TipCommitmentEvidence::Direct(commitment) => {
            require!(
                commitment.epoch == *epoch.address()
                    && commitment.registered == 1
                    && commitment.value == value,
                MiningError::CommitmentMissing
            );
        }
        TipCommitmentEvidence::Root(membership) => super::roots::checked_root_membership(
            membership,
            proof,
            proof.address(),
            config.address(),
            epoch.address(),
            &value,
        )?,
    }
    let currency = *config.address();
    let recipient = proof.recipient;
    let paid_to = payee.unwrap_or(logical_submitter);
    register_claim(
        currency,
        accounts.epoch,
        proof,
        accounts.claim,
        *accounts.payer.address(),
        accounts.claim_bump,
        TIPPED_CLAIM,
    )?;
    let terms = accounts.terms;
    terms.currency = currency;
    terms.epoch = *accounts.epoch.address();
    terms.claim = *accounts.claim.address();
    terms.recipient = recipient;
    terms.paid_to = paid_to;
    terms.rent_recipient = *accounts.payer.address();
    terms.tip = tip;
    terms.expires = accounts.epoch.proof_deadline;
    terms.bump = accounts.terms_bump;
    emit!(NativeTipVerified {
        currency,
        epoch: terms.epoch,
        recipient,
        tip,
        paid_to,
        submitter: logical_submitter
    });
    Ok(())
}

fn mint_piece(
    currency: &Account<NativeCurrency>,
    supply: &mut Account<gate::NativeSupply>,
    mint: &mut InterfaceAccount<Mint>,
    destination: &mut InterfaceAccount<TokenAccount>,
    token_program: &Interface<'static, TokenInterface>,
    amount: u64,
) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let bump = [currency.bump];
    let seeds = [
        b"native-currency".as_ref(),
        currency.founder.as_ref(),
        currency.identity.as_ref(),
        bump.as_ref(),
    ];
    CpiContext::new_with_signer(
        &gate::ID,
        MintMinedCpi {
            currency: currency.to_cpi_handle(),
            supply: supply.try_to_cpi_handle_mut()?,
            mint: mint.try_to_cpi_handle_mut()?,
            destination: destination.try_to_cpi_handle_mut()?,
            token_program: token_program.to_cpi_handle(),
        },
        &[&seeds[..]],
    )
    .invoke(&gate::instruction::MintMined { amount }.data())?;
    supply.revalidate_after_cpi()?;
    mint.revalidate_after_cpi()?;
    destination.revalidate_after_cpi()?;
    Ok(())
}
pub fn collect_native_tip(context: &mut Context<CollectNativeTipAccountConstraints>) -> Result<()> {
    require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    let config = &mut context.accounts.currency;
    let epoch = &mut context.accounts.epoch;
    let claim = &mut context.accounts.claim;
    let terms = &mut context.accounts.tip_terms;
    require!(
        epoch.currency == *config.address()
            && claim.currency == *config.address()
            && claim.epoch == *epoch.address()
            && claim.admitted == TIPPED_CLAIM
            && terms.currency == *config.address()
            && terms.epoch == *epoch.address()
            && terms.recipient == claim.recipient
            && terms.claim == *claim.address(),
        MiningError::WrongDomain
    );
    require!(
        now()? >= epoch.proof_deadline && epoch.seed != [0; 32],
        MiningError::NotFinal
    );
    require!(
        claim.collected == 0 && terms.settled == 0,
        MiningError::DuplicateClaim
    );
    let reward = epoch
        .budget
        .checked_div(epoch.count)
        .ok_or(MiningError::InvalidConfiguration)?;
    let paid = terms.tip.min(reward);
    let principal = reward
        .checked_sub(paid)
        .ok_or(MiningError::IntegerOverflow)?;
    let same = terms.paid_to == claim.recipient;
    require!(
        *context.accounts.destination.owner() == claim.recipient,
        MiningError::InvalidTipRoute
    );
    if same {
        require!(
            context.accounts.payee_destination.is_none(),
            MiningError::InvalidTipRoute
        );
    } else {
        let destination = context
            .accounts
            .payee_destination
            .as_ref()
            .ok_or(MiningError::InvalidTipRoute)?;
        require!(
            *destination.owner() == terms.paid_to
                && *destination.address()
                    == anchor_spl::associated_token::get_associated_token_address_with_program_id(
                        &terms.paid_to,
                        context.accounts.mint.address(),
                        context.accounts.token_program.address()
                    ),
            MiningError::InvalidTipRoute
        );
    }
    let before = context.accounts.mint.supply();
    let recipient_before = context.accounts.destination.amount();
    let payee_before = context
        .accounts
        .payee_destination
        .as_ref()
        .map(|account| account.amount())
        .unwrap_or(0);
    let after = config
        .mined_total
        .checked_add(reward)
        .ok_or(MiningError::SupplyExceeded)?;
    require!(
        after <= mined_ceiling(config, now()?)? && after <= config.mined_lifetime,
        MiningError::SupplyExceeded
    );
    config.mined_total = after;
    claim.collected = 1;
    terms.settled = 1;
    epoch.collected_count = epoch
        .collected_count
        .checked_add(1)
        .ok_or(MiningError::IntegerOverflow)?;
    mint_piece(
        config,
        &mut context.accounts.supply,
        &mut context.accounts.mint,
        &mut context.accounts.destination,
        &context.accounts.token_program,
        if same { reward } else { principal },
    )?;
    if !same {
        mint_piece(
            config,
            &mut context.accounts.supply,
            &mut context.accounts.mint,
            context
                .accounts
                .payee_destination
                .as_mut()
                .ok_or(MiningError::InvalidTipRoute)?,
            &context.accounts.token_program,
            paid,
        )?;
    }
    require!(
        context.accounts.supply.mined_total == config.mined_total
            && context.accounts.mint.supply().checked_sub(before) == Some(reward)
            && context
                .accounts
                .destination
                .amount()
                .checked_sub(recipient_before)
                == Some(if same { reward } else { principal })
            && (same
                || context
                    .accounts
                    .payee_destination
                    .as_ref()
                    .unwrap()
                    .amount()
                    .checked_sub(payee_before)
                    == Some(paid)),
        MiningError::TokenConservation
    );
    emit!(NativeTipCollected {
        currency: *config.address(),
        epoch: *epoch.address(),
        recipient: claim.recipient,
        recipient_paid: principal,
        tip_paid: paid,
        paid_to: terms.paid_to,
        collector: *context.accounts.payer.address()
    });
    Ok(())
}
pub fn close_native_tip(context: &mut Context<CloseNativeTipAccountConstraints>) -> Result<()> {
    require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    require!(
        context.accounts.tip_terms.settled == 1 && now()? >= context.accounts.tip_terms.expires,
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
#[event]
pub struct NativeTipCollected {
    pub currency: Address,
    pub epoch: Address,
    pub recipient: Address,
    pub recipient_paid: u64,
    pub tip_paid: u64,
    pub paid_to: Address,
    pub collector: Address,
}
