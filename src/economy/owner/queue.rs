//! The payout queue's commands (ECONOMY §3.5): harvest after every settlement and hour end,
//! the pull of a sealed tranche, and the queue view of §10.
use crate::economy::{
    journal::{
        events::{ClaimSource, Claimed, EconomicEvent, FundingSource, QueuePaid},
        queue::QueueView,
    },
    owner::{Economy, EconomyError},
    units::{AccountId, Cents, Tranche},
};

impl Economy {
    /// Pays the head of the queue from all house cash, oldest tranche first, one
    /// `queue_paid` per tranche; the head may be paid in part.
    pub(super) fn harvest(&mut self) -> Result<(), EconomyError> {
        self.harvest_as(FundingSource::Income)
    }

    /// [`Economy::harvest`] of cash that `source` just brought into the house.
    pub(super) fn harvest_as(&mut self, source: FundingSource) -> Result<(), EconomyError> {
        loop {
            let state = self.state();
            let house = state.custody.house_cash;
            let Some(head) = state.queue_state()?.head else {
                return Ok(());
            };
            if house.0 <= 0 {
                return Ok(());
            }
            let unpaid = state
                .tranches
                .get(&head)
                .copied()
                .unwrap_or_default()
                .unpaid()?;
            if unpaid.0 == 0 {
                // The funded head remains at the cursor until sealed. Cash cannot
                // pass it, and a zero payment would leave this loop unchanged.
                return Ok(());
            }
            self.emit(EconomicEvent::QueuePaid(QueuePaid {
                tranche: head,
                amount: house.min(unpaid),
                source,
            }))?;
        }
    }

    /// Pulls what has reached the account's entry in tranche `w` into its available CHIPS:
    /// `⌊owed·P_w/T_w⌋ − already claimed`, once the tranche is sealed. Returns the amount
    /// credited, 0 (and no event) when nothing new has reached the entry.
    ///
    /// # Errors
    ///
    /// An unknown account, no entry in `w`, a tranche whose hour has not ended, the clock
    /// behind a closed boundary, or a refused event.
    pub fn pull(&mut self, account: AccountId, w: Tranche) -> Result<Cents, EconomyError> {
        self.catch_up()?;
        self.known(account)?;
        let state = self.state();
        let entered = state
            .accounts
            .get(&account)
            .is_some_and(|view| view.queued.contains_key(&w));
        if !entered {
            return Err(EconomyError::NoQueueEntry {
                account,
                tranche: w,
            });
        }
        if !state.is_sealed(w) {
            return Err(EconomyError::TrancheOpen(w));
        }
        let amount = state.claimable(account, w)?;
        if amount.0 > 0 {
            self.emit(EconomicEvent::Claimed(Claimed {
                account,
                amount,
                source: ClaimSource::Tranche { tranche: w },
            }))?;
        }
        Ok(amount)
    }

    /// The queue view of ECONOMY §10 for `account` at the clock's instant.
    ///
    /// # Errors
    ///
    /// An unknown account, or overflow in the view's sums.
    pub fn queue_view(&self, account: AccountId) -> Result<QueueView, EconomyError> {
        self.known(account)?;
        Ok(self.state().queue_view(account, self.clock.now())?)
    }
}
