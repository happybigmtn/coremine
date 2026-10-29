//! Resume recorded settlement stages without redrawing, paying or issuing EDGE twice.
use super::{Economy, EconomyError, Payout};
use crate::economy::{
    journal::{
        events::{CapitalKind, EconomicEvent, Finalized, FundingSource},
        ledger::BookStatus,
    },
    units::{BookId, CarryMultiplier, Cents},
};

fn capital_funding(kind: CapitalKind) -> Option<FundingSource> {
    match kind {
        CapitalKind::Donation => Some(FundingSource::Donation),
        CapitalKind::FundLend => Some(FundingSource::Fund),
        CapitalKind::TreasuryAdvance => Some(FundingSource::Treasury),
        CapitalKind::NoteDeposit { .. } => Some(FundingSource::Note),
        CapitalKind::StandbyLend => Some(FundingSource::Standby),
        CapitalKind::OperatorQueueAdvance => Some(FundingSource::Operator),
        CapitalKind::GenesisFloor
        | CapitalKind::FundPrefund
        | CapitalKind::FundRefill
        | CapitalKind::FundRepay
        | CapitalKind::TreasuryPrefund
        | CapitalKind::TreasuryRepay
        | CapitalKind::NoteRepay { .. }
        | CapitalKind::StandbyRepay
        | CapitalKind::OperatorQueueRepay
        | CapitalKind::OperatorCostSubsidy => None,
    }
}

impl Economy {
    /// Retries a preserved drawn payable, respecting any stages already durably recorded.
    /// # Errors
    /// Unknown/voided books, changed gross/carry, clock failures or uncertain log writes.
    pub fn resume_settlement(
        &mut self,
        book: BookId,
        gross: Cents,
        earned: Option<CarryMultiplier>,
    ) -> Result<Payout, EconomyError> {
        self.ensure_ready()?;
        let record = self
            .state()
            .books
            .get(&book)
            .ok_or(EconomyError::UnknownBook(book))?;
        match record.status {
            BookStatus::Accepted => return self.settle_carrying(book, gross, earned),
            BookStatus::Voided { .. } => {
                return Err(EconomyError::BookClosed {
                    book,
                    stage: record.status.name(),
                });
            }
            BookStatus::Settled { .. } | BookStatus::Finalized { .. } => {}
        }
        let payout = self.settlement_payout(book, gross, earned)?;
        // Finish the original open-epoch credit and cleanup before advancing clock time.
        self.catch_up()?;
        Ok(payout)
    }

    pub(super) fn settlement_payout(
        &self,
        book: BookId,
        gross: Cents,
        earned: Option<CarryMultiplier>,
    ) -> Result<Payout, EconomyError> {
        let receipt = self
            .history()?
            .iter()
            .find_map(|envelope| {
                if let EconomicEvent::Settled(receipt) = envelope.event {
                    (receipt.book == book).then_some(receipt)
                } else {
                    None
                }
            })
            .ok_or(EconomyError::SettlementMismatch(book))?;
        if receipt.gross != gross || receipt.earned_carry.map(|c| c.carry.multiplier) != earned {
            return Err(EconomyError::SettlementMismatch(book));
        }
        Ok(Payout {
            paid_now: receipt.paid_now,
            queued: receipt.queued,
        })
    }

    /// Complete a durable drawn prefix before another command or epoch can observe it.
    pub(super) fn recover_settled_books(&mut self) -> Result<(), EconomyError> {
        let pending: Vec<_> = self
            .state()
            .books
            .iter()
            .filter_map(|(book, record)| {
                matches!(record.status, BookStatus::Settled { .. })
                    .then_some((*book, record.credit))
            })
            .collect();
        for (book, units) in pending {
            self.emit(EconomicEvent::Finalized(Finalized {
                book,
                epoch: self.state().clock.open_epoch,
                units,
            }))?;
        }
        let cleanup = self.history.last().and_then(|envelope| {
            if let EconomicEvent::QueuePaid(payment) = envelope.event {
                // One harvest can span several tranches. Resume the original funding
                // source after any durable payment, including a backstop or donation.
                Some(payment.source)
            } else if let EconomicEvent::CapitalEvent(capital) = envelope.event {
                capital_funding(capital.kind)
            } else if matches!(
                envelope.event,
                EconomicEvent::Finalized(_) | EconomicEvent::CarryBooked(_)
            ) {
                Some(FundingSource::Income)
            } else {
                None
            }
        });
        if let Some(source) = cleanup {
            self.harvest_as(source)?;
        }
        Ok(())
    }
}
