//! Recipient-authorized helper keys.
//!
//! A reward's recipient is chosen by whoever begins the proof. Without a rule,
//! any key can begin and admit a proof naming any wallet as the recipient, so a
//! page that holds only a throwaway fee-paying key could mine to a wallet the
//! player never agreed to serve. `register_helper` is the recipient's own
//! signature naming one such key, with an expiry and a quota of claims. When the
//! fee payer is not the recipient, `begin_native_proof` and the untipped
//! admissions require that record; when the payer is the recipient nothing
//! changes and no record is needed.
//!
//! The record authorizes a payer for a recipient. It does not make the work
//! belong to the player: a key that holds both the helper and the recipient
//! (its own wallet) can still register itself. What the record removes is the
//! unsigned case, where a payer names a wallet that never signed for it.
use crate::{instructions::native::now, state::native::*, MiningError};
use anchor_lang::prelude::*;

/// The longest a helper authorization may last, in seconds (30 days).
pub const MAXIMUM_HELPER_SECONDS: u64 = 30 * 24 * 60 * 60;

/// The recipient signs: `helper` may begin up to `max_claims` proofs for it and
/// admit them until `expires` (unix seconds). Registering again replaces the
/// terms and resets the count; the recipient pays the account's rent and gets it
/// back with `revoke_helper`.
pub fn register_helper(
    context: &mut Context<RegisterHelperAccountConstraints>,
    helper: Address,
    expires: u64,
    max_claims: u64,
) -> Result<()> {
    let recipient = *context.accounts.recipient.address();
    require!(helper != recipient && helper != Address::default(), MiningError::WrongDomain);
    let time = now()?;
    require!(
        expires > time
            && expires
                .checked_sub(time)
                .is_some_and(|span| span <= MAXIMUM_HELPER_SECONDS)
            && max_claims > 0,
        MiningError::HelperTermsInvalid
    );
    let record = &mut context.accounts.record;
    record.currency = *context.accounts.currency.address();
    record.recipient = recipient;
    record.helper = helper;
    record.expires = expires;
    record.max_claims = max_claims;
    record.used = 0;
    record.bump = context.bumps.record;
    Ok(())
}

/// The recipient closes the record and takes its rent back.
pub fn revoke_helper(_context: &mut Context<RevokeHelperAccountConstraints>) -> Result<()> {
    Ok(())
}

/// Checks that `record` authorizes `payer` for `recipient` under `currency`
/// right now. A payer that is the recipient needs no record. `count` takes one
/// claim from the quota (beginning a proof); admission only checks the terms.
pub(crate) fn require_helper(
    record: Option<&mut Account<NativeHelper>>,
    currency: &Address,
    payer: &Address,
    recipient: &Address,
    count: bool,
) -> Result<()> {
    if payer == recipient {
        return Ok(());
    }
    let record = record.ok_or(MiningError::HelperNotAuthorized)?;
    require!(
        record.currency == *currency
            && record.recipient == *recipient
            && record.helper == *payer
            && Address::create_program_address(
                &[
                    b"native-helper",
                    currency.as_ref(),
                    recipient.as_ref(),
                    payer.as_ref(),
                    &[record.bump]
                ],
                &crate::ID
            )
            .is_ok_and(|address| address == *record.address()),
        MiningError::HelperNotAuthorized
    );
    require!(record.expires > now()?, MiningError::HelperExpired);
    if count {
        require!(record.used < record.max_claims, MiningError::HelperQuotaExhausted);
        record.used = record
            .used
            .checked_add(1)
            .ok_or(MiningError::IntegerOverflow)?;
    }
    Ok(())
}

#[derive(Accounts)]
#[instruction(helper: Address, expires: u64, max_claims: u64)]
pub struct RegisterHelperAccountConstraints {
    #[account(mut)]
    pub recipient: Signer,
    pub currency: Account<NativeCurrency>,
    #[account(init_if_needed,payer=recipient,seeds=[b"native-helper",currency.address().as_ref(),recipient.address().as_ref(),helper.as_ref()],bump)]
    pub record: Account<NativeHelper>,
    pub system_program: Program<System>,
}

#[derive(Accounts)]
pub struct RevokeHelperAccountConstraints {
    #[account(mut,address=record.recipient)]
    pub recipient: Signer,
    #[account(mut,close=recipient,seeds=[b"native-helper",record.currency.as_ref(),record.recipient.as_ref(),record.helper.as_ref()],bump=record.bump)]
    pub record: Account<NativeHelper>,
}
