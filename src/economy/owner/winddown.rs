//! Prospective local wind-down and continued servicing of accepted books.
use crate::economy::{
    journal::{
        events::{EconomicEvent, Swept},
        winddown::{WindDownCompleted, WindDownNotice, WindDownStarted},
    },
    owner::{Economy, EconomyError},
    units::Epoch,
};

impl Economy {
    pub(super) fn finish_winddown(&mut self) -> Result<(), EconomyError> {
        if self.state().winddown_can_complete() {
            self.emit(EconomicEvent::WindDownCompleted(WindDownCompleted {
                hour: self.state().current_hour(),
                treasury: self.state().custody.treasury,
            }))?;
        }
        // Marker before sweep makes either crash prefix restartable without recharging costs.
        if self.state().winddown.completed.is_some() && self.state().custody.treasury.0 > 0 {
            self.emit(EconomicEvent::Swept(Swept {
                amount: self.state().custody.treasury,
            }))?;
        }
        Ok(())
    }
    pub(super) fn notice_blocks(&self, book: &super::BookRequest) -> bool {
        if self.state().winddown.notice.is_none()
            || self
                .state()
                .redeems_reserved_carry(book.account, &book.quote.terms)
        {
            return false;
        }
        book.quote.terms.legs.iter().any(|leg| match leg.horizon {
            crate::economy::quote::types::Horizon::ResolvedLife
            | crate::economy::quote::types::Horizon::CarryAcrossRounds => true,
            crate::economy::quote::types::Horizon::SingleDraw
            | crate::economy::quote::types::Horizon::RollWindow { .. } => false,
        })
    }
    /// Announce a local/testnet wind-down at least thirty epochs in advance.
    ///
    /// # Errors
    /// Refuses mainnet, repeated notices, short notice, and boundary/journal failures.
    pub fn announce_winddown(&mut self, effective_epoch: Epoch) -> Result<(), EconomyError> {
        self.catch_up()?;
        let notice = WindDownNotice {
            published_epoch: self.state().clock.open_epoch,
            effective_epoch,
        };
        self.state().check_winddown_notice(notice)?;
        self.emit(EconomicEvent::WindDownAnnounced(notice))
    }

    pub(super) fn begin_due_winddown(&mut self) -> Result<(), EconomyError> {
        if self.state().winddown_due() {
            self.pay_operator_queue()?;
            self.emit(EconomicEvent::WindDownStarted(WindDownStarted {
                epoch: self.state().clock.open_epoch,
                achieved: self.state().model.achieved,
                reserve: self.state().winddown_reserve()?,
                effective_hour: self.state().current_hour(),
                finalization_epoch: Epoch(
                    self.state()
                        .clock
                        .open_epoch
                        .0
                        .checked_add(1)
                        .ok_or(crate::economy::journal::ledger::DomainError::Overflow)?,
                ),
            }))?;
        }
        Ok(())
    }

    pub(super) fn service_winddown(&mut self) -> Result<(), EconomyError> {
        if !self.state().winddown.active {
            return Ok(());
        }
        if self.state().winddown.started_epoch == Some(self.state().clock.open_epoch) {
            return Ok(());
        }
        self.repay_lenders()?;
        let payment = self.state().winddown_payment()?;
        if !self.state().winddown.paid
            || payment.donor.0 > 0
            || payment.treasury.0 > 0
            || payment.fund_return.0 > 0
        {
            self.emit(EconomicEvent::WindDownPaid(payment))?;
        }
        Ok(())
    }
}
