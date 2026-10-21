//! Claim settlement: the one place an admitted claim is collected. It checks
//! the claim against its epoch and route, computes the reward, enforces the
//! clock-bound and lifetime mining ceilings, updates the counters, mints
//! through the Token Gate and proves token conservation afterwards.
use super::{native::now, tip::TIPPED_CLAIM};
use crate::{emission::Schedule, lifecycle, state::native::*, MiningError};
use anchor_lang::{prelude::*, CpiContext, InstructionData};
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface};
use coremine_token_gate as gate;
use gate::instructions::__cpi_accounts_mintminedaccountconstraints::MintMinedAccountConstraints as MintMinedCpi;

/// The currency PDA's seed prefix.
pub const CURRENCY_SEED: &[u8] = b"native-currency";

/// The currency PDA's signer seeds, with which the Mine signs Gate CPIs.
pub(crate) struct CurrencySigner {
    founder: Address,
    identity: [u8; 32],
    bump: [u8; 1],
}
impl CurrencySigner {
    pub(crate) fn of(currency: &NativeCurrency) -> Self {
        CurrencySigner {
            founder: currency.founder,
            identity: currency.identity,
            bump: [currency.bump],
        }
    }
    pub(crate) fn seeds(&self) -> [&[u8]; 4] {
        [
            CURRENCY_SEED,
            self.founder.as_ref(),
            self.identity.as_ref(),
            self.bump.as_ref(),
        ]
    }
}

/// The accounts every collection writes.
pub(crate) struct Settlement<'a> {
    pub currency: &'a mut Account<NativeCurrency>,
    pub epoch: &'a mut Account<NativeEpoch>,
    pub claim: &'a mut Account<NativeClaim>,
    pub supply: &'a mut Account<gate::NativeSupply>,
    pub mint: &'a mut InterfaceAccount<Mint>,
    /// The reward recipient's canonical associated token account; the caller's
    /// account constraints bind its address.
    pub destination: &'a mut InterfaceAccount<TokenAccount>,
    pub token_program: &'a Interface<'static, TokenInterface>,
}

/// How the reward is split.
pub(crate) enum Route<'a> {
    /// An untipped claim: the recipient receives the whole reward.
    Whole,
    /// A tipped claim: its immutable terms, and the payee's token account
    /// when the tip is paid to someone other than the recipient.
    Tipped {
        terms: &'a mut Account<NativeTip>,
        payee: Option<&'a mut InterfaceAccount<TokenAccount>>,
    },
}

/// One collection's split, as `NativeTipCollected` reports it.
pub(crate) struct Settled {
    /// The reward less the paid tip. The recipient receives exactly this when
    /// the tip goes to a separate payee, and the whole reward otherwise.
    pub principal: u64,
    /// The tip, capped at the reward.
    pub tip_paid: u64,
}

/// Collects one admitted claim after its epoch's proof window.
pub(crate) fn settle(accounts: Settlement<'_>, route: Route<'_>) -> Result<Settled> {
    let Settlement {
        currency,
        epoch,
        claim,
        supply,
        mint,
        destination,
        token_program,
    } = accounts;
    // The admission kind each route collects, its terms, and whether the
    // terms (if any) are still unsettled.
    let (admitted, terms_match, unsettled, mut terms, payee) = match route {
        Route::Whole => (1, true, true, None, None),
        Route::Tipped { terms, payee } => (
            TIPPED_CLAIM,
            terms.currency == *currency.address()
                && terms.epoch == *epoch.address()
                && terms.recipient == claim.recipient
                && terms.claim == *claim.address(),
            terms.settled == 0,
            Some(terms),
            payee,
        ),
    };
    require!(
        epoch.currency == *currency.address()
            && claim.currency == *currency.address()
            && claim.epoch == *epoch.address()
            && claim.admitted == admitted
            && terms_match,
        MiningError::WrongDomain
    );
    let time = now()?;
    require!(
        lifecycle::is_final(epoch, time),
        MiningError::NotFinal
    );
    require!(
        claim.collected == 0 && unsettled,
        MiningError::DuplicateClaim
    );
    let reward = epoch
        .budget
        .checked_div(epoch.count)
        .ok_or(MiningError::InvalidConfiguration)?;
    // The split: what the recipient's account receives, and the payee's
    // account and share when the tip goes to someone else.
    let (principal, tip_paid, recipient_amount, mut payee) = match &terms {
        None => (reward, 0, reward, None),
        Some(terms) => {
            let paid = terms.tip.min(reward);
            let principal = reward
                .checked_sub(paid)
                .ok_or(MiningError::IntegerOverflow)?;
            // Both accounts are bound by their canonical associated token
            // address, never by the current owner field, which a classic SPL
            // Token holder can re-point. The recipient's address is checked by
            // the account constraints, the payee's here.
            if terms.paid_to == claim.recipient {
                require!(payee.is_none(), MiningError::InvalidTipRoute);
                (principal, paid, reward, None)
            } else {
                let account = payee.ok_or(MiningError::InvalidTipRoute)?;
                require!(
                    *account.address()
                        == anchor_spl::associated_token::get_associated_token_address_with_program_id(
                            &terms.paid_to,
                            mint.address(),
                            token_program.address()
                        ),
                    MiningError::InvalidTipRoute
                );
                (principal, paid, principal, Some(account))
            }
        }
    };
    let supply_before = mint.supply();
    let recipient_before = destination.amount();
    let payee_before = payee.as_ref().map(|account| account.amount()).unwrap_or(0);
    let after = currency
        .mined_total
        .checked_add(reward)
        .ok_or(MiningError::SupplyExceeded)?;
    require!(
        after <= Schedule::of(currency).mined_ceiling(time)? && after <= currency.mined_lifetime,
        MiningError::SupplyExceeded
    );
    currency.mined_total = after;
    claim.collected = 1;
    if let Some(terms) = terms.as_mut() {
        terms.settled = 1;
    }
    epoch.collected_count = epoch
        .collected_count
        .checked_add(1)
        .ok_or(MiningError::IntegerOverflow)?;
    mint_mined(currency, supply, mint, destination, token_program, recipient_amount)?;
    if terms.is_none() && recipient_amount == 0 {
        // An untipped collection always reloads its token accounts.
        mint.revalidate_after_cpi()?;
        destination.revalidate_after_cpi()?;
    }
    if let Some(account) = payee.as_mut() {
        mint_mined(currency, supply, mint, account, token_program, tip_paid)?;
    }
    require!(
        supply.mined_total == currency.mined_total
            && mint.supply().checked_sub(supply_before) == Some(reward)
            && destination.amount().checked_sub(recipient_before) == Some(recipient_amount)
            && payee
                .as_ref()
                .is_none_or(|account| account.amount().checked_sub(payee_before) == Some(tip_paid)),
        MiningError::TokenConservation
    );
    Ok(Settled {
        principal,
        tip_paid,
    })
}

/// Mints `amount` mined units to `destination` through the Gate, signed by the
/// currency PDA; nothing when the amount is zero.
fn mint_mined(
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
    let signer = CurrencySigner::of(currency);
    let seeds = signer.seeds();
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
