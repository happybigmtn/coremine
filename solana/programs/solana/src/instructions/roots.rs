//! Ordered mining-commitment trees. Record/admission wiring remains separate
//! from the unchanged work-proof predicate and recipient claim registry.
use crate::MiningError;
use anchor_lang::prelude::*;

pub const NATIVE_MAX_COMMITMENT_PATH: usize = 24;
// Native published-list bound: a16-leaf actual signed prefix+record is1015B.
// Full24-level membership remains available to independently recorded roots.
pub const NATIVE_MAX_PUBLISHED_LEAVES: usize = 16;

pub fn commitment_leaf(commitment: &[u8; 32]) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[&[0], commitment]).to_bytes()
}
fn inner(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[&[1], left, right]).to_bytes()
}

/// Position bits encode order; sibling hashes are never sorted by value.
/// Empty paths accept position zero and preserve single-leaf roots.
pub fn commitment_root_from_path(
    commitment: &[u8; 32],
    position: u64,
    path: &[[u8; 32]],
) -> Result<[u8; 32]> {
    require!(
        path.len() <= NATIVE_MAX_COMMITMENT_PATH && position >> path.len() == 0,
        MiningError::InvalidProof
    );
    let mut node = commitment_leaf(commitment);
    for (level, sibling) in path.iter().enumerate() {
        node = if (position >> level) & 1 == 0 {
            inner(&node, sibling)
        } else {
            inner(sibling, &node)
        };
    }
    Ok(node)
}

/// Published leaves preserve input order and duplicate commitments. Padding is
/// the literal zero node, never a hashed zero commitment or a carried-up leaf.
pub fn published_commitment_root(commitments: &[[u8; 32]]) -> Result<[u8; 32]> {
    require!(
        !commitments.is_empty() && commitments.len() <= NATIVE_MAX_PUBLISHED_LEAVES,
        MiningError::InvalidLength
    );
    let mut row: Vec<[u8; 32]> = commitments.iter().map(commitment_leaf).collect();
    row.resize(row.len().next_power_of_two(), [0; 32]);
    while row.len() > 1 {
        row = row
            .chunks_exact(2)
            .map(|pair| inner(&pair[0], &pair[1]))
            .collect();
    }
    Ok(row[0])
}

use super::{
    advance::require_advance,
    native::{now, verified_work},
    tip::{tip_authorization_hash, tip_commitment},
};
use crate::state::native::*;
use anchor_lang::address;
pub fn root_work_commitment(fingerprint: &[u8; 32], tip: u64, payee: Option<Address>) -> [u8; 32] {
    if tip == 0 {
        solana_keccak_hasher::hashv(&[fingerprint, &super::native::word(0), &[0; 32]]).to_bytes()
    } else {
        tip_commitment(fingerprint, tip, payee)
    }
}
pub const ROOT_PATH_SEED: &[u8] = b"native-root-path-v1";

#[event]
pub struct NativeRootRecorded {
    pub currency: Address,
    pub epoch: Address,
    pub root: [u8; 32],
    pub digest: [u8; 32],
}
#[event]
pub struct NativeLeavesRecorded {
    pub currency: Address,
    pub epoch: Address,
    pub root: [u8; 32],
    pub commitments: Vec<[u8; 32]>,
}

pub fn record_native_root(
    context: &mut Context<RecordNativeRootAccountConstraints>,
    value: [u8; 32],
) -> Result<()> {
    require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    let a = &mut context.accounts;
    require!(
        a.epoch.currency == *a.currency.address(),
        MiningError::WrongDomain
    );
    require!(
        a.epoch.seed != [0; 32] && now()? < a.epoch.commit_deadline,
        MiningError::WrongWindow
    );
    if a.root.registered == 1 {
        require!(
            a.root.currency == *a.currency.address()
                && a.root.epoch == *a.epoch.address()
                && a.root.value == value,
            MiningError::WrongDomain
        );
        return Ok(());
    }
    a.root.currency = *a.currency.address();
    a.root.epoch = *a.epoch.address();
    a.root.value = value;
    a.root.registered = 1;
    a.root.expires = a.epoch.proof_deadline;
    a.root.rent_recipient = *a.payer.address();
    a.root.bump = context.bumps.root;
    a.epoch.digest = solana_keccak_hasher::hashv(&[&a.epoch.digest, &[1], &value]).to_bytes();
    emit!(NativeRootRecorded {
        currency: *a.currency.address(),
        epoch: *a.epoch.address(),
        root: value,
        digest: a.epoch.digest
    });
    Ok(())
}

/// Fixed-root context lets callers derive the actual PDA before sending leaves.
/// The computed root must match; no caller-selected alternative tree is admitted.
pub fn record_native_leaves(
    context: &mut Context<RecordNativeRootAccountConstraints>,
    value: [u8; 32],
    commitments: Vec<[u8; 32]>,
) -> Result<()> {
    require!(
        published_commitment_root(&commitments)? == value,
        MiningError::InvalidProof
    );
    record_native_root(context, value)?;
    emit!(NativeLeavesRecorded {
        currency: *context.accounts.currency.address(),
        epoch: *context.accounts.epoch.address(),
        root: value,
        commitments
    });
    Ok(())
}

pub fn root_path_binding(
    currency: &NativeCurrency,
    currency_address: &Address,
    epoch_address: &Address,
    verification_address: &Address,
    proof: &NativeVerification,
    root_address: &Address,
    root_value: &[u8; 32],
    authority: &Address,
    position: u64,
    length: u64,
    path_hash: &[u8; 32],
    tip: u64,
    payee: Option<Address>,
) -> [u8; 32] {
    let authorization = tip_authorization_hash(
        currency,
        currency_address,
        epoch_address,
        proof.number,
        &proof.recipient,
        tip,
        payee,
    );
    solana_keccak_hasher::hashv(&[
        b"Coremine-native-root-path-v1",
        &authorization,
        verification_address.as_ref(),
        &proof.core.transcript,
        root_address.as_ref(),
        root_value,
        authority.as_ref(),
        &position.to_le_bytes(),
        &length.to_le_bytes(),
        path_hash,
    ])
    .to_bytes()
}

pub fn begin_native_root_path(
    context: &mut Context<BeginNativeRootPathAccountConstraints>,
    binding: [u8; 32],
    position: u64,
    length: u64,
    path_hash: [u8; 32],
    tip: u64,
    payee: Option<Address>,
) -> Result<()> {
    let a = &mut context.accounts;
    require_advance(a.currency.address(), &a.instructions)?;
    require!(
        length <= 24 && position >> length == 0,
        MiningError::InvalidProof
    );
    require!(
        tip <= a.currency.epoch_budget && (tip > 0 || payee.is_none()),
        MiningError::TipAboveMaximum
    );
    require!(
        a.root.currency == *a.currency.address()
            && a.root.epoch == *a.epoch.address()
            && a.root.registered == 1,
        MiningError::CommitmentMissing
    );
    let fingerprint = verified_work(
        &a.currency,
        &a.epoch,
        &a.verification,
        a.currency.address(),
        a.epoch.address(),
    )?;
    require!(
        binding
            == root_path_binding(
                &a.currency,
                a.currency.address(),
                a.epoch.address(),
                a.verification.address(),
                &a.verification,
                a.root.address(),
                &a.root.value,
                a.payer.address(),
                position,
                length,
                &path_hash,
                tip,
                payee
            ),
        MiningError::WrongDomain
    );
    let p = &mut a.membership;
    p.currency = *a.currency.address();
    p.epoch = *a.epoch.address();
    p.verification = *a.verification.address();
    p.recipient = a.verification.recipient;
    p.authority = *a.payer.address();
    p.root = *a.root.address();
    p.root_value = a.root.value;
    p.commitment = root_work_commitment(&fingerprint, tip, payee);
    p.binding = binding;
    p.path_hash = path_hash;
    p.position = position;
    p.length = length;
    p.tip = tip;
    p.payee = payee.unwrap_or_default();
    p.payee_present = u8::from(payee.is_some());
    p.expires = a.epoch.proof_deadline;
    p.bump = context.bumps.membership;
    if length == 0 {
        require!(
            path_hash == solana_keccak_hasher::hash(&[]).to_bytes()
                && commitment_leaf(&p.commitment) == p.root_value,
            MiningError::InvalidProof
        );
        p.ready = 1;
    }
    Ok(())
}

pub fn write_native_root_path(
    context: &mut Context<WriteNativeRootPathAccountConstraints>,
    expected_cursor: u64,
    siblings: Vec<[u8; 32]>,
) -> Result<()> {
    let a = &mut context.accounts;
    require_advance(a.currency.address(), &a.instructions)?;
    let p = &mut a.membership;
    require!(
        p.currency == *a.currency.address(),
        MiningError::WrongDomain
    );
    require!(now()? < p.expires && p.ready == 0, MiningError::WrongWindow);
    require!(
        expected_cursor == p.cursor && !siblings.is_empty() && siblings.len() <= 8,
        MiningError::InvalidLength
    );
    let end = p
        .cursor
        .checked_add(siblings.len() as u64)
        .ok_or(MiningError::IntegerOverflow)?;
    require!(end <= p.length, MiningError::InvalidLength);
    let start = p.cursor as usize;
    p.siblings[start..end as usize].copy_from_slice(&siblings);
    p.cursor = end;
    if end == p.length {
        let bytes: Vec<u8> = p.siblings[..end as usize]
            .iter()
            .flat_map(|s| s.iter().copied())
            .collect();
        require!(
            solana_keccak_hasher::hash(&bytes).to_bytes() == p.path_hash
                && commitment_root_from_path(
                    &p.commitment,
                    p.position,
                    &p.siblings[..end as usize]
                )? == p.root_value,
            MiningError::InvalidProof
        );
        p.ready = 1;
    }
    Ok(())
}

pub(crate) fn checked_root_membership(
    p: &NativeRootPath,
    proof: &NativeVerification,
    proof_address: &Address,
    currency: &Address,
    epoch: &Address,
    value: &[u8; 32],
) -> Result<()> {
    require!(
        p.currency == *currency
            && p.epoch == *epoch
            && p.verification == *proof_address
            && p.recipient == proof.recipient
            && p.ready == 1
            && p.cursor == p.length
            && p.commitment == *value
            && now()? < p.expires,
        MiningError::CommitmentMissing
    );
    Ok(())
}

pub fn close_native_root_path(
    context: &mut Context<CloseNativeRootPathAccountConstraints>,
) -> Result<()> {
    require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    require!(
        context.accounts.membership.currency == *context.accounts.currency.address(),
        MiningError::WrongDomain
    );
    require!(
        now()? >= context.accounts.membership.expires,
        MiningError::NotFinal
    );
    Ok(())
}
pub fn close_native_root(context: &mut Context<CloseNativeRootAccountConstraints>) -> Result<()> {
    require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    require!(
        context.accounts.root.currency == *context.accounts.currency.address(),
        MiningError::WrongDomain
    );
    require!(
        now()? >= context.accounts.root.expires,
        MiningError::NotFinal
    );
    Ok(())
}

#[derive(Accounts)]
#[instruction(value:[u8;32])]
pub struct RecordNativeRootAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(init_if_needed,payer=payer,seeds=[b"native-root",epoch.address().as_ref(),&value],bump)]
    pub root: Account<NativeRoot>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime instructions only.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
#[instruction(binding:[u8;32])]
pub struct BeginNativeRootPathAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(seeds=[b"native-root",epoch.address().as_ref(),&root.value],bump=root.bump)]
    pub root: Account<NativeRoot>,
    #[account(seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,
    #[account(init,payer=payer,seeds=[ROOT_PATH_SEED,verification.address().as_ref(),payer.address().as_ref(),&binding],bump)]
    pub membership: Account<NativeRootPath>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime instructions only.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
pub struct WriteNativeRootPathAccountConstraints {
    #[account(address=membership.authority)]
    pub authority: Signer,
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[ROOT_PATH_SEED,membership.verification.as_ref(),authority.address().as_ref(),&membership.binding],bump=membership.bump)]
    pub membership: Account<NativeRootPath>,
    /// CHECK: canonical runtime instructions only.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
pub struct CloseNativeRootPathAccountConstraints {
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,close=refund,seeds=[ROOT_PATH_SEED,membership.verification.as_ref(),membership.authority.as_ref(),&membership.binding],bump=membership.bump)]
    pub membership: Account<NativeRootPath>,
    /// CHECK: immutable original rent payer only.
    #[account(mut,address=membership.authority)]
    pub refund: UncheckedAccount,
    /// CHECK: canonical runtime instructions only.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
pub struct CloseNativeRootAccountConstraints {
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,close=refund,seeds=[b"native-root",root.epoch.as_ref(),&root.value],bump=root.bump)]
    pub root: Account<NativeRoot>,
    /// CHECK: immutable original rent payer only.
    #[account(mut,address=root.rent_recipient)]
    pub refund: UncheckedAccount,
    /// CHECK: canonical runtime instructions only.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}

pub fn admit_native_root_proof(
    context: &mut Context<AdmitNativeRootProofAccountConstraints>,
) -> Result<()> {
    let a = &mut context.accounts;
    require_advance(a.currency.address(), &a.instructions)?;
    let fingerprint = verified_work(
        &a.currency,
        &a.epoch,
        &a.verification,
        a.currency.address(),
        a.epoch.address(),
    )?;
    checked_root_membership(
        &a.membership,
        &a.verification,
        a.verification.address(),
        a.currency.address(),
        a.epoch.address(),
        &root_work_commitment(&fingerprint, 0, None),
    )?;
    super::native::register_claim(
        *a.currency.address(),
        &mut a.epoch,
        &a.verification,
        &mut a.claim,
        *a.payer.address(),
        context.bumps.claim,
        1,
    )
}
pub fn admit_native_root_tip(
    context: &mut Context<AdmitNativeRootTipAccountConstraints>,
    tip: u64,
    payee: Option<Address>,
) -> Result<()> {
    let a = &mut context.accounts;
    require_advance(a.currency.address(), &a.instructions)?;
    require!(
        tip > 0 && tip <= a.currency.epoch_budget,
        MiningError::TipAboveMaximum
    );
    require!(
        a.payer.address() == &a.verification.recipient
            || a.recipient_authority
                .as_ref()
                .is_some_and(|s| s.address() == &a.verification.recipient)
            || super::tip::precompile_authorized(
                &a.instructions,
                &a.verification.recipient,
                &tip_authorization_hash(
                    &a.currency,
                    a.currency.address(),
                    a.epoch.address(),
                    a.epoch.number,
                    &a.verification.recipient,
                    tip,
                    payee
                )
            ),
        MiningError::TipNotAuthorized
    );
    super::tip::complete_tip_admission(
        super::tip::TipAdmission {
            currency: &a.currency,
            epoch: &mut a.epoch,
            verification: &a.verification,
            commitment: super::tip::TipCommitmentEvidence::Root(&a.membership),
            claim: &mut a.claim,
            terms: &mut a.tip_terms,
            payer: &a.payer,
            claim_bump: context.bumps.claim,
            terms_bump: context.bumps.tip_terms,
        },
        tip,
        payee,
        *a.payer.address(),
    )
}
#[derive(Accounts)]
pub struct AdmitNativeRootProofAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,
    #[account(seeds=[ROOT_PATH_SEED,verification.address().as_ref(),membership.authority.as_ref(),&membership.binding],bump=membership.bump)]
    pub membership: Account<NativeRootPath>,
    #[account(init_if_needed,payer=payer,seeds=[b"native-claim",epoch.address().as_ref(),verification.recipient.as_ref()],bump)]
    pub claim: Account<NativeClaim>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime instructions only.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
pub struct AdmitNativeRootTipAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,
    #[account(seeds=[ROOT_PATH_SEED,verification.address().as_ref(),membership.authority.as_ref(),&membership.binding],bump=membership.bump)]
    pub membership: Account<NativeRootPath>,
    #[account(init_if_needed,payer=payer,seeds=[b"native-claim",epoch.address().as_ref(),verification.recipient.as_ref()],bump)]
    pub claim: Account<NativeClaim>,
    #[account(init,payer=payer,seeds=[super::tip::TIP_SEED,claim.address().as_ref()],bump)]
    pub tip_terms: Account<NativeTip>,
    #[account(address=verification.recipient)]
    pub recipient_authority: Option<Signer>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime instructions only.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
