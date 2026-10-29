//! Distribution claims (ECONOMY §3.10 "Claims"): pull-only, into the account's available
//! CHIPS, at any time, never expiring and with no protocol minimum.
use crate::economy::{
    journal::events::{ClaimSource, Claimed, EconomicEvent},
    owner::{Economy, EconomyError},
    units::{AccountId, Cents},
};

impl Economy {
    /// Claims `amount` of the account's distribution credits into its available CHIPS and
    /// journals `claimed` with source distribution.
    ///
    /// # Errors
    ///
    /// An unknown account, a non-positive amount, an amount above what the account can
    /// claim (nothing is journaled), the clock behind a closed boundary, or a refused event.
    pub fn claim(&mut self, account: AccountId, amount: Cents) -> Result<(), EconomyError> {
        self.catch_up()?;
        if amount.0 <= 0 {
            return Err(EconomyError::NonPositiveAmount("claim"));
        }
        let claimable = self.edge(account)?.claimable;
        if amount > claimable {
            return Err(EconomyError::ClaimExceedsCredits {
                account,
                requested: amount,
                claimable,
            });
        }
        self.emit(EconomicEvent::Claimed(Claimed {
            account,
            amount,
            source: ClaimSource::Distribution,
        }))
    }
}
