//! Claim admission: the one place verified work becomes a registered claim.
//!
//! Every admission combines fully verified work with one evidence variant (a
//! direct commitment record, or a staged full-depth root path, ADR 0002) and
//! one authority variant (an untipped gift, a recipient key, or a program
//! recipient's runtime handoff, ADR 0001). [`admit`] checks the authority,
//! derives the work commitment once, checks its membership, registers the
//! shared claim and, for a tip, writes its immutable terms. The six admission
//! instructions are account-unpacking adapters over it.
//!
//! A PDA recipient authorizes a tip with [`authorize_handoff`], inside its
//! controller's CPI, for exactly the admission two instructions later; that
//! rule lives here, next to the admission layouts it checks.
use super::{
    native::{now, register_claim, verified_work},
    prefix::{self, BEFORE_PREFIX, HANDOFF_ADMISSION, HANDOFF_CHECK, PREFIX},
    roots::{checked_root_membership, root_work_commitment},
    tip::{tip_authorization_hash, tip_commitment, NativeTipVerified, TIPPED_CLAIM},
};
use crate::{state::native::*, MiningError};
use anchor_lang::{
    address, pinocchio::sysvars::instructions::Instructions, prelude::*, AccountMeta,
    Discriminator, InstructionData, ToAccountMetas,
};

/// The accounts every admission writes or reads.
pub(crate) struct Work<'a> {
    pub payer: &'a Signer,
    pub currency: &'a Account<NativeCurrency>,
    pub epoch: &'a mut Account<NativeEpoch>,
    pub verification: &'a Account<NativeVerification>,
    pub claim: &'a mut Account<NativeClaim>,
    pub claim_bump: u8,
    pub instructions: &'a UncheckedAccount,
}

/// How admission proves the work commitment was recorded.
pub(crate) enum Evidence<'a> {
    /// A direct commitment record (digest kind 0).
    Direct(&'a Account<NativeCommitment>),
    /// A finalized staged path into a recorded root (digest kind 1).
    Root(&'a Account<NativeRootPath>),
}
impl Evidence<'_> {
    fn address(&self) -> Address {
        match self {
            Evidence::Direct(commitment) => *commitment.address(),
            Evidence::Root(membership) => *membership.address(),
        }
    }
}

/// A tip: its immutable terms account and the terms the recipient authorized.
pub(crate) struct Tip<'a> {
    pub terms: &'a mut Account<NativeTip>,
    pub terms_bump: u8,
    pub tip: u64,
    pub payee: Option<Address>,
}

/// Who authorizes the reward's route.
pub(crate) enum Authority<'a> {
    /// No tip: the reward recipient receives the whole reward. A payer that is
    /// not the recipient must hold the recipient's helper record, which `admit`
    /// checks itself.
    Gift {
        helper: Option<&'a Account<NativeHelper>>,
    },
    /// The recipient key: the payer, a co-signer, or a real Ed25519 signature
    /// over the exact terms just before the epoch prefix.
    Key {
        co_signer: Option<&'a Signer>,
        tip: Tip<'a>,
    },
    /// A program recipient's consumed handoff from [`authorize_handoff`].
    Pda {
        consent: &'a Account<NativePdaTipConsent>,
        tip: Tip<'a>,
    },
}

/// Admits verified work as a claim. Fails, writing nothing, unless the epoch
/// prefix precedes it, the authority holds, the work is verified inside its
/// proof window, its commitment is a member of the evidence and the claim is new.
pub(crate) fn admit(work: Work<'_>, evidence: Evidence<'_>, authority: Authority<'_>) -> Result<()> {
    prefix::require_advance(work.currency.address(), work.instructions)?;
    let currency = work.currency;
    let proof = work.verification;
    // A tip and its logical submitter, whose address an open route pays.
    let tip = match authority {
        Authority::Gift { helper } => {
            super::helper::check_helper(
                helper,
                currency.address(),
                work.payer.address(),
                &proof.recipient,
            )?;
            None
        }
        Authority::Key { co_signer, tip } => {
            require_tip_bound(currency, tip.tip)?;
            // A distinct recipient co-signs the actual admission transaction. If
            // the fee payer is the recipient, its existing Signer supplies that.
            require!(
                work.payer.address() == &proof.recipient
                    || co_signer.is_some_and(|signer| signer.address() == &proof.recipient)
                    || precompile_authorized(
                        work.instructions,
                        &proof.recipient,
                        &tip_authorization_hash(
                            currency,
                            currency.address(),
                            work.epoch.address(),
                            work.epoch.number,
                            &proof.recipient,
                            tip.tip,
                            tip.payee
                        )
                    ),
                MiningError::TipNotAuthorized
            );
            Some((tip, *work.payer.address()))
        }
        Authority::Pda { consent, tip } => {
            consumed_handoff(&work, consent, evidence.address(), &tip)?;
            require_tip_bound(currency, tip.tip)?;
            Some((tip, consent.recipient))
        }
    };
    let fingerprint = verified_work(
        currency,
        work.epoch,
        proof,
        currency.address(),
        work.epoch.address(),
    )?;
    let value = match &tip {
        None => root_work_commitment(&fingerprint, 0, None),
        Some((tip, _)) => tip_commitment(&fingerprint, tip.tip, tip.payee),
    };
    match evidence {
        Evidence::Direct(commitment) => {
            require!(
                commitment.epoch == *work.epoch.address()
                    && commitment.registered == 1
                    && commitment.value == value,
                MiningError::CommitmentMissing
            );
        }
        Evidence::Root(membership) => checked_root_membership(
            membership,
            proof,
            proof.address(),
            currency.address(),
            work.epoch.address(),
            &value,
        )?,
    }
    register_claim(
        *currency.address(),
        work.epoch,
        proof,
        work.claim,
        *work.payer.address(),
        work.claim_bump,
        if tip.is_some() { TIPPED_CLAIM } else { 1 },
    )?;
    let Some((tip, submitter)) = tip else {
        return Ok(());
    };
    let paid_to = tip.payee.unwrap_or(submitter);
    let terms = tip.terms;
    terms.currency = *currency.address();
    terms.epoch = *work.epoch.address();
    terms.claim = *work.claim.address();
    terms.recipient = proof.recipient;
    terms.paid_to = paid_to;
    terms.rent_recipient = *work.payer.address();
    terms.tip = tip.tip;
    terms.expires = work.epoch.proof_deadline;
    terms.bump = tip.terms_bump;
    emit!(NativeTipVerified {
        currency: *currency.address(),
        epoch: terms.epoch,
        recipient: proof.recipient,
        tip: tip.tip,
        paid_to,
        submitter
    });
    Ok(())
}

/// A positive tip of at most one epoch budget.
fn require_tip_bound(currency: &NativeCurrency, tip: u64) -> Result<()> {
    require!(
        tip > 0 && tip <= currency.epoch_budget,
        MiningError::TipAboveMaximum
    );
    Ok(())
}

/// The recipient's Ed25519 signature over `digest`, verified by the precompile
/// immediately before the epoch prefix, in the one canonical layout.
pub(crate) fn precompile_authorized(
    instructions: &UncheckedAccount,
    recipient: &Address,
    digest: &[u8; 32],
) -> bool {
    use solana_ed25519_program::{Ed25519SignatureOffsets, DATA_START, SIGNATURE_OFFSETS_START};
    let Ok(history) = Instructions::try_from(instructions.as_ref()) else {
        return false;
    };
    let Ok(instruction) = history.get_instruction_relative(BEFORE_PREFIX) else {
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

/// The PDA handoff's binding: the recipient's exact authorization digest plus
/// the proof, evidence, claim, terms, payer and controller of one admission.
pub(crate) fn binding(
    currency: &Account<NativeCurrency>,
    epoch: &Account<NativeEpoch>,
    verification: &Account<NativeVerification>,
    evidence: &Address,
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
        evidence.as_ref(),
        claim.as_ref(),
        terms.as_ref(),
        payer.as_ref(),
        controller.as_ref(),
    ])
    .to_bytes()
}

/// The admission side of the handoff: the consent was created by its
/// controller two instructions earlier, in this slot, for exactly this
/// admission, and the readonly check step sits between them.
fn consumed_handoff(
    work: &Work<'_>,
    consent: &Account<NativePdaTipConsent>,
    evidence: Address,
    tip: &Tip<'_>,
) -> Result<()> {
    let history = Instructions::try_from(work.instructions.as_ref())?;
    require!(
        consent.recipient == work.verification.recipient
            && consent.rent_recipient == *work.payer.address()
            && consent.slot == Clock::get()?.slot
            && consent.timestamp == now()?
            && consent.instruction_index.checked_add(HANDOFF_ADMISSION as u16)
                == Some(history.load_current_index())
            && history.get_instruction_relative(BEFORE_PREFIX)?.get_program_id()
                == &consent.controller
            && history.get_instruction_relative(PREFIX)?.get_instruction_data()
                == crate::instruction::CheckEpochAdvance::DISCRIMINATOR
            && consent.binding
                == binding(
                    work.currency,
                    work.epoch,
                    work.verification,
                    &evidence,
                    work.claim.address(),
                    tip.terms.address(),
                    work.payer.address(),
                    &consent.controller,
                    tip.tip,
                    tip.payee
                ),
        MiningError::InvalidPdaTipConsent
    );
    Ok(())
}

/// Which admission a handoff authorizes, with its evidence account.
pub(crate) enum Admission {
    /// `admit_native_pda_tip`, with this direct commitment.
    Direct(Address),
    /// `admit_native_pda_root_tip`, with this root path.
    Root(Address),
}
impl Admission {
    fn evidence(&self) -> Address {
        match self {
            Admission::Direct(evidence) | Admission::Root(evidence) => *evidence,
        }
    }
}

/// The accounts of a PDA handoff. `claim` and `terms` are the canonical future
/// addresses of the admission's claim and tip terms.
pub(crate) struct Handoff<'a> {
    pub payer: &'a Signer,
    pub currency: &'a Account<NativeCurrency>,
    pub epoch: &'a Account<NativeEpoch>,
    pub verification: &'a Account<NativeVerification>,
    pub claim: Address,
    pub terms: Address,
    pub consent: &'a mut Account<NativePdaTipConsent>,
    pub consent_bump: u8,
    pub recipient: &'a Signer,
    pub system_program: Address,
    pub instructions: &'a UncheckedAccount,
}

/// Genuine recipient `invoke_signed` consent, valid for exactly the matching
/// top-level admission two positions later, with the canonical check between.
pub(crate) fn authorize_handoff(
    accounts: Handoff<'_>,
    admission: Admission,
    tip: u64,
    payee: Option<Address>,
) -> Result<()> {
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
    prefix::previous_advance(&history, accounts.currency.address())?;
    require_tip_bound(accounts.currency, tip)?;
    verified_work(
        accounts.currency,
        accounts.epoch,
        accounts.verification,
        accounts.currency.address(),
        accounts.epoch.address(),
    )?;
    let check = history
        .get_instruction_relative(HANDOFF_CHECK)
        .map_err(|_| MiningError::InvalidPdaTipConsent)?;
    let latest = prefix::readonly_check(&check, accounts.currency.address())?
        .ok_or(MiningError::InvalidPdaTipConsent)?;
    require!(
        latest
            == prefix::latest_epoch_slot(
                accounts.currency.address(),
                accounts.currency.latest_epoch
            ),
        MiningError::WrongDomain
    );
    let next = history
        .get_instruction_relative(HANDOFF_ADMISSION)
        .map_err(|_| MiningError::InvalidPdaTipConsent)?;
    let evidence = admission.evidence();
    let (data, expected) = expected_admission(&accounts, admission, tip, payee);
    require!(
        next.get_program_id() == &crate::ID
            && next.get_instruction_data() == data
            && next.num_account_metas() == expected.len(),
        MiningError::InvalidPdaTipConsent
    );
    for (index, expected) in expected.iter().enumerate() {
        require!(
            next.get_instruction_account_at(index)?.key == expected.pubkey,
            MiningError::InvalidPdaTipConsent
        );
    }
    require!(
        next.get_instruction_account_at(0)?.is_signer(),
        MiningError::InvalidPdaTipConsent
    );
    let consent = accounts.consent;
    consent.binding = binding(
        accounts.currency,
        accounts.epoch,
        accounts.verification,
        &evidence,
        &accounts.claim,
        &accounts.terms,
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
    consent.bump = accounts.consent_bump;
    Ok(())
}

/// The authorized admission's exact data and accounts, from its generated layout.
fn expected_admission(
    accounts: &Handoff<'_>,
    admission: Admission,
    tip: u64,
    payee: Option<Address>,
) -> (Vec<u8>, Vec<AccountMeta>) {
    match admission {
        Admission::Direct(evidence) => (
            crate::instruction::AdmitNativePdaTip { tip, payee }.data(),
            crate::accounts::AdmitNativePdaTipAccountConstraints {
                payer: *accounts.payer.address(),
                currency: *accounts.currency.address(),
                epoch: *accounts.epoch.address(),
                verification: *accounts.verification.address(),
                commitment: evidence,
                claim: accounts.claim,
                tip_terms: accounts.terms,
                consent: *accounts.consent.address(),
                system_program: accounts.system_program,
                instructions: *accounts.instructions.address(),
            }
            .to_account_metas(None),
        ),
        Admission::Root(evidence) => (
            crate::instruction::AdmitNativePdaRootTip { tip, payee }.data(),
            crate::accounts::AdmitNativePdaRootTipAccountConstraints {
                payer: *accounts.payer.address(),
                currency: *accounts.currency.address(),
                epoch: *accounts.epoch.address(),
                verification: *accounts.verification.address(),
                membership: evidence,
                claim: accounts.claim,
                tip_terms: accounts.terms,
                consent: *accounts.consent.address(),
                system_program: accounts.system_program,
                instructions: *accounts.instructions.address(),
            }
            .to_account_metas(None),
        ),
    }
}
