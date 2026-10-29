//! Resume interrupted control/close pipelines before a command can observe stale authority.
use crate::economy::{
    clock::Timeline,
    journal::{
        events::{EconomicEvent, Finalized, HaltReason},
        ledger::BookStatus,
    },
    owner::{Economy, EconomyError},
};

impl Economy {
    fn recover_winddown_settlements(&mut self) -> Result<(), EconomyError> {
        if !self.state().winddown.active {
            return Ok(());
        }
        let settled: Vec<_> = self
            .state()
            .books
            .iter()
            .filter_map(|(id, book)| match book.status {
                BookStatus::Settled { .. } => Some((*id, book.credit)),
                BookStatus::Accepted | BookStatus::Finalized { .. } | BookStatus::Voided { .. } => {
                    None
                }
            })
            .collect();
        for (book, units) in settled {
            self.emit(EconomicEvent::Finalized(Finalized {
                book,
                epoch: self.state().clock.open_epoch,
                units,
            }))?;
        }
        self.harvest()
    }

    pub(super) fn recover_controls(&mut self) -> Result<(), EconomyError> {
        if !self.state().halts.faults.is_empty()
            && !self.state().winddown.active
            && self
                .state()
                .halt
                .is_none_or(|halt| halt.reason != HaltReason::Security)
        {
            self.halt_now(HaltReason::Security)?;
        }
        self.begin_due_winddown()?;
        self.recover_winddown_settlements()?;
        let incomplete_close = self.state().clock.last_hour.is_some_and(|last| {
            Timeline::ends_epoch(last.hour)
                && Timeline::epoch_of_hour(last.hour) == Some(self.state().clock.open_epoch)
        });
        if incomplete_close {
            self.harvest()?;
            self.close_epoch()?;
        }
        self.service_winddown()?;
        self.finish_winddown()?;
        self.activate_due_policy()
    }
}
