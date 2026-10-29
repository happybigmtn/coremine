//! Local/testnet wind-down, reserved pending books and §3.9's final seniority.
use crate::economy::{
    journal::{
        events::{Admission, CapitalEvent, CapitalKind, HaltReason},
        ledger::{add, take, BookStatus, DomainError, LedgerState},
        split::{repay, step_index, Split},
    },
    quote::policy::Profile,
    units::{Cents, Epoch, Tranche},
};
use serde::{Deserialize, Serialize};

/// Thirty-day prospective notice, counted in economic epochs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindDownNotice {
    pub published_epoch: Epoch,
    pub effective_epoch: Epoch,
}

/// The effective close pins A; book reserves remain derived from unresolved books.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindDownStarted {
    pub epoch: Epoch,
    pub achieved: Cents,
    pub reserve: Cents,
    pub effective_hour: Tranche,
    pub finalization_epoch: Epoch,
}

/// Cash remaining after senior lenders and the final split. The donor has a lifetime K0 cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindDownPaid {
    pub donor: Cents,
    pub treasury: Cents,
    pub fund_return: Cents,
}

/// The last operating hour has been paid; only fully funded participant rights remain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindDownCompleted {
    pub hour: Tranche,
    pub treasury: Cents,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindDown {
    pub notice: Option<WindDownNotice>,
    pub active: bool,
    pub started_epoch: Option<Epoch>,
    pub effective_hour: Option<Tranche>,
    pub finalization_epoch: Option<Epoch>,
    pub frozen_achieved: Cents,
    pub donor_paid: Cents,
    pub paid: bool,
    pub completed: Option<Tranche>,
    pub last_resolution_hour: Option<Tranche>,
}

impl WindDown {
    pub(crate) fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

impl LedgerState {
    /// Financial finalization and the last accepted resolution must precede completion.
    #[must_use]
    pub fn winddown_can_complete(&self) -> bool {
        self.winddown.active
            && self.winddown.completed.is_none()
            && self.winddown.started_epoch != Some(self.clock.open_epoch)
            && self.winddown_books_resolved()
            && self.queue_debt().is_ok_and(|debt| debt == Cents::ZERO)
            && self
                .winddown
                .last_resolution_hour
                .is_none_or(|h| self.current_hour() > h)
    }

    fn winddown_books_resolved(&self) -> bool {
        self.exposure.carries.is_empty()
            && self.exposure.redeeming.is_empty()
            && self.exposure.pending_awards.is_empty()
            && self.books.values().all(|book| match book.status {
                BookStatus::Accepted | BookStatus::Settled { .. } => false,
                BookStatus::Finalized { .. } | BookStatus::Voided { .. } => true,
            })
    }

    pub(crate) fn complete_winddown(&mut self, e: WindDownCompleted) -> Result<(), DomainError> {
        if !self.winddown_can_complete()
            || e.hour != self.current_hour()
            || e.treasury != self.custody.treasury
        {
            return Err(DomainError::Policy(
                "wind-down completion precedes final operating hour",
            ));
        }
        self.winddown.completed = Some(e.hour);
        Ok(())
    }

    pub(crate) fn settle_winddown(
        &mut self,
        e: &crate::economy::journal::events::Settled,
    ) -> Result<(), DomainError> {
        self.settle(e)?;
        self.track_winddown_resolution();
        Ok(())
    }

    pub(crate) fn void_winddown(
        &mut self,
        e: &crate::economy::journal::events::Voided,
    ) -> Result<(), DomainError> {
        self.void(e)?;
        self.track_winddown_resolution();
        Ok(())
    }

    fn track_winddown_resolution(&mut self) {
        if self.winddown.active {
            self.winddown.last_resolution_hour = Some(self.current_hour());
        }
    }

    pub(crate) fn admission_blocked(
        &self,
        account: crate::economy::units::AccountId,
        terms: &crate::economy::quote::types::QuoteTerms,
    ) -> bool {
        if self.redeems_reserved_carry(account, terms) {
            return false;
        }
        if self.halt.is_some() || !self.halts.faults.is_empty() || self.winddown.active {
            return true;
        }
        self.winddown.notice.is_some()
            && terms.legs.iter().any(|leg| match leg.horizon {
                crate::economy::quote::types::Horizon::ResolvedLife
                | crate::economy::quote::types::Horizon::CarryAcrossRounds => true,
                crate::economy::quote::types::Horizon::SingleDraw
                | crate::economy::quote::types::Horizon::RollWindow { .. } => false,
            })
    }
    /// Replay cannot repay a junior lender, or spend a book's reserve as loan principal.
    pub(crate) fn check_winddown_capital(&self, e: &CapitalEvent) -> Result<(), DomainError> {
        if !self.winddown.active {
            return Ok(());
        }
        match e.kind {
            CapitalKind::NoteRepay { .. }
            | CapitalKind::FundRepay
            | CapitalKind::TreasuryRepay
            | CapitalKind::StandbyRepay
            | CapitalKind::OperatorQueueRepay => {
                let expected = self.winddown_split()?.repayments.first().copied();
                if !expected.is_some_and(|first| first.kind == e.kind && first.amount == e.amount) {
                    return Err(DomainError::Policy(
                        "repayment violates wind-down reserve or seniority",
                    ));
                }
            }
            CapitalKind::GenesisFloor => {
                return Err(DomainError::Policy("A is frozen in wind-down"))
            }
            CapitalKind::Donation
            | CapitalKind::FundPrefund
            | CapitalKind::FundRefill
            | CapitalKind::FundLend
            | CapitalKind::TreasuryPrefund
            | CapitalKind::TreasuryAdvance
            | CapitalKind::NoteDeposit { .. }
            | CapitalKind::StandbyLend
            | CapitalKind::OperatorQueueAdvance
            | CapitalKind::OperatorCostSubsidy => {}
        }
        Ok(())
    }
    /// Accepted books and funded successor chains remain unavailable to cash recipients.
    ///
    /// # Errors
    /// Overflow in the aggregate reservation.
    pub fn winddown_reserve(&self) -> Result<Cents, DomainError> {
        self.exposure.open_total()
    }

    pub(crate) fn check_winddown_notice(&self, e: WindDownNotice) -> Result<(), DomainError> {
        let earliest = self
            .clock
            .open_epoch
            .0
            .checked_add(30)
            .ok_or(DomainError::Overflow)?;
        if self.genesis.profile == Profile::Mainnet
            || self.winddown.notice.is_some()
            || self.winddown.active
        {
            return Err(DomainError::Policy(
                "wind-down unavailable or already announced",
            ));
        }
        if e.published_epoch != self.clock.open_epoch || e.effective_epoch.0 < earliest {
            return Err(DomainError::Policy(
                "wind-down requires thirty epochs notice",
            ));
        }
        Ok(())
    }

    pub(crate) fn announce_winddown(&mut self, e: WindDownNotice) -> Result<(), DomainError> {
        self.check_winddown_notice(e)?;
        self.winddown.notice = Some(e);
        Ok(())
    }

    /// Whether notice has elapsed at this boundary, or admission stopped for over 30 days.
    #[must_use]
    pub fn winddown_due(&self) -> bool {
        if self.genesis.profile == Profile::Mainnet {
            return false;
        }
        let now = self.current_hour().0;
        let noticed = self
            .winddown
            .notice
            .is_some_and(|n| now >= u64::from(n.effective_epoch.0) * 24);
        let stopped = self
            .halts
            .started
            .is_some_and(|start| now.saturating_sub(start.0) > 720);
        !self.winddown.active && (noticed || stopped)
    }

    pub(crate) fn start_winddown(&mut self, e: WindDownStarted) -> Result<(), DomainError> {
        if self.genesis.profile == Profile::Mainnet || !self.winddown_due() {
            return Err(DomainError::Policy("wind-down is not effective"));
        }
        self.check_winddown_start(e)?;
        self.winddown.active = true;
        self.winddown.started_epoch = Some(e.epoch);
        self.winddown.effective_hour = Some(e.effective_hour);
        self.winddown.finalization_epoch = Some(e.finalization_epoch);
        self.winddown.frozen_achieved = e.achieved;
        self.halt = Some(Admission {
            reason: HaltReason::StopAdmission,
            until: None,
        });
        Ok(())
    }

    fn check_winddown_start(&self, e: WindDownStarted) -> Result<(), DomainError> {
        if e.epoch != self.clock.open_epoch
            || e.achieved != self.model.achieved
            || e.reserve != self.winddown_reserve()?
            || self.queue_debt()?.0 != 0
        {
            return Err(DomainError::Policy(
                "wind-down state differs from the effective close",
            ));
        }
        if e.effective_hour != self.current_hour()
            || Some(e.finalization_epoch.0) != e.epoch.0.checked_add(1)
        {
            return Err(DomainError::Policy(
                "wind-down timing differs from the effective close",
            ));
        }
        Ok(())
    }

    pub(crate) fn winddown_split(&self) -> Result<Split, DomainError> {
        let inputs = self.close_inputs()?;
        if inputs.queue.0 > 0 {
            return super::split::daily_split_with_genesis_stake(&inputs, self.genesis_stake()?);
        }
        let reserve = self.winddown_reserve()?;
        let available = Cents(inputs.house_cash.0.saturating_sub(reserve.0).max(0));
        let (repayments, cash_left) = repay(available, &inputs.owed)?;
        let initial = self.winddown.started_epoch == Some(self.clock.open_epoch);
        let protected = add(self.model.donated_floor, self.custody.retained)?;
        let x = if initial {
            Cents(cash_left.0.saturating_sub(protected.0).max(0))
        } else {
            Cents::ZERO
        };
        let holders = Cents(x.0 / 2);
        let (index, carry) = step_index(holders, inputs.carry, inputs.supply, inputs.index)?
            .ok_or(DomainError::Overflow)?;
        Ok(Split {
            achieved: self.winddown.frozen_achieved,
            floor: add(self.winddown.frozen_achieved, self.custody.retained)?,
            repayments,
            distributable: x,
            treasury_part: Cents(x.0 - holders.0),
            holder_part: holders,
            retained: Cents::ZERO,
            index,
            carry,
        })
    }

    /// Derive a final payout without spending reserved profit or unpaid senior debt.
    ///
    /// # Errors
    /// Refuses an economy not winding down; checked arithmetic may overflow.
    pub fn winddown_payment(&self) -> Result<WindDownPaid, DomainError> {
        if !self.winddown.active {
            return Err(DomainError::Policy("wind-down is not active"));
        }
        if self.winddown.started_epoch == Some(self.clock.open_epoch) {
            return Err(DomainError::Policy(
                "final split precedes wind-down payouts",
            ));
        }
        let available = Cents(
            self.custody
                .house_cash
                .0
                .saturating_sub(self.winddown_reserve()?.0)
                .max(0),
        );
        let free = if self.owes_capital() || self.queue_debt()?.0 > 0 {
            Cents::ZERO
        } else {
            available
        };
        let cap_left = take(
            "donor cap",
            self.model.donated_floor,
            self.winddown.donor_paid,
        )?;
        let donor = cap_left.min(free);
        let treasury = take("free cash", free, donor)?;
        let fund_return = if self.custody.advances.fund.0 == 0 {
            self.custody.queue_fund
        } else {
            Cents::ZERO
        };
        Ok(WindDownPaid {
            donor,
            treasury,
            fund_return,
        })
    }

    pub(crate) fn pay_winddown(&mut self, e: WindDownPaid) -> Result<(), DomainError> {
        if e != self.winddown_payment()? {
            return Err(DomainError::Policy("incorrect wind-down payout"));
        }
        let mut custody = self.custody;
        custody.house_cash = take("house cash", custody.house_cash, add(e.donor, e.treasury)?)?;
        custody.queue_fund = take("queue fund", custody.queue_fund, e.fund_return)?;
        custody.external_out = add(custody.external_out, add(e.donor, e.fund_return)?)?;
        custody.treasury = add(custody.treasury, e.treasury)?;
        custody.retained = custody.retained.min(Cents(
            custody
                .house_cash
                .0
                .saturating_sub(self.winddown_reserve()?.0)
                .max(0),
        ));
        let donor_paid = add(self.winddown.donor_paid, e.donor)?;
        self.custody = custody;
        self.winddown.donor_paid = donor_paid;
        self.winddown.paid = true;
        Ok(())
    }
}
