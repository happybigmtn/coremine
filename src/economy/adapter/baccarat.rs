//! One acknowledged Baccarat deal, and replay of the same owned right after restart.
use super::{
    next_draw, NativeBalances, NativeRecovery, NativeRecoveryStage, Payable, Play, Wallet,
};
use crate::{
    baccarat::rules::continuation::PreparedContinuation,
    economy::{
        baccarat_continuation::BaccaratContinuation,
        journal::ledger::BookStatus,
        owner::{BookRequest, Commitment, EconomyError, Payout},
        quote::types::{GameId, QuoteRequest},
        units::{BookId, Cents},
    },
};

/// A validated original local Baccarat receipt and its private shoe continuation.
#[derive(Clone, Debug)]
pub struct BaccaratReceipt {
    pub book: BookId,
    pub request: QuoteRequest,
    pub transition: PreparedContinuation,
    pub gross: Cents,
    pub payout: Payout,
    pub round: u64,
}

fn recovery_stage(status: BookStatus) -> Option<NativeRecoveryStage> {
    match status {
        BookStatus::Accepted => Some(NativeRecoveryStage::Accepted),
        BookStatus::Settled { .. } => Some(NativeRecoveryStage::Settled),
        BookStatus::Finalized { .. } => Some(NativeRecoveryStage::Finalized),
        BookStatus::Voided { .. } => None,
    }
}

impl Wallet {
    /// Commits the exact staged deal with its debit before installing it at the table.
    /// # Errors
    /// Ordinary admission, invalid prepared shoe or an uncertain acceptance append.
    pub fn play_recoverable_baccarat(
        &self,
        request: QuoteRequest,
        prepared: PreparedContinuation,
        rules: &crate::baccarat::economy::BookRules,
    ) -> Result<Play<PreparedContinuation>, EconomyError> {
        let committed = self.accept_baccarat(request, &prepared, rules)?;
        let book = match committed {
            Commitment::Refused(reason) => return Ok(Play::Refused(reason)),
            Commitment::Accepted(book) => book,
        };
        let gross = self.economy().baccarat_gross(self.account, book)?;
        match self.resume_baccarat(book) {
            Ok(receipt) => Ok(Play::Settled {
                book,
                outcome: prepared,
                gross: receipt.gross,
                payout: receipt.payout,
            }),
            Err(error) => Ok(Play::Unsettled {
                outcome: prepared,
                payable: Payable {
                    book,
                    gross,
                    carry: None,
                    error,
                },
            }),
        }
    }

    fn accept_baccarat(
        &self,
        request: QuoteRequest,
        prepared: &PreparedContinuation,
        rules: &crate::baccarat::economy::BookRules,
    ) -> Result<Commitment, EconomyError> {
        let mut owner = self.economy_mut();
        let draw_key = next_draw(&owner, request.game)?;
        let quote = owner.quotes().quote(&request)?;
        owner.commit_baccarat(
            BookRequest {
                account: self.account,
                request,
                quote,
                draw_key,
                run: None,
            },
            prepared.clone(),
            rules,
        )
    }

    /// Discovers the oldest unfinished right before the latest completed Baccarat reveal.
    /// # Errors
    /// An uncertain durable append requires strict reopen.
    pub fn baccarat_recovery(&self) -> Result<NativeRecovery, EconomyError> {
        let owner = self.economy();
        owner.ensure_ready()?;
        let mut latest = NativeRecovery::None;
        for (book, record) in &owner.state().books {
            if record.account != self.account || record.table != GameId::Baccarat {
                continue;
            }
            let Some(stage) = recovery_stage(record.status) else {
                continue;
            };
            let recovery = recovery_for(*book, record, stage);
            if stage != NativeRecoveryStage::Finalized {
                return Ok(recovery);
            }
            latest = recovery;
        }
        Ok(latest)
    }

    fn baccarat_receipt(
        &self,
        book: BookId,
        plan: &BaccaratContinuation,
        payout: Payout,
    ) -> Result<BaccaratReceipt, EconomyError> {
        Ok(BaccaratReceipt {
            book,
            request: plan.request().clone(),
            transition: plan.transition().clone(),
            gross: plan.gross()?,
            payout,
            round: self.native_round_number(book)?,
        })
    }

    /// Finishes only the missing financial tail of this seat's original accepted deal.
    /// # Errors
    /// Foreign or opaque book, invalid continuation, clock or durable append failure.
    pub fn resume_baccarat(&self, book: BookId) -> Result<BaccaratReceipt, EconomyError> {
        let (plan, payout) = self.economy_mut().resume_baccarat(self.account, book)?;
        self.baccarat_receipt(book, &plan, payout)
    }

    /// Reads a completed receipt without advancing the clock or emitting economic events.
    /// # Errors
    /// Foreign, opaque, unfinished or invalid book, or uncertain durable append.
    pub fn finalized_baccarat_receipt(
        &self,
        book: BookId,
    ) -> Result<BaccaratReceipt, EconomyError> {
        let (plan, payout) = self.economy().finalized_baccarat(self.account, book)?;
        self.baccarat_receipt(book, &plan, payout)
    }

    /// Restores the latest completed original receipt on every independent Baccarat shoe.
    /// # Errors
    /// Invalid identity, opaque contract or uncertain durable append.
    pub fn baccarat_completed_seats(&self) -> Result<Vec<BaccaratReceipt>, EconomyError> {
        let books = {
            let owner = self.economy();
            owner.ensure_ready()?;
            let mut seats = std::collections::BTreeMap::new();
            for (book, record) in &owner.state().books {
                if record.account == self.account {
                    if let Some(plan) = &record.baccarat_continuation {
                        if let BookStatus::Finalized { .. } = record.status {
                            seats.insert(plan.transition().before().seat(), *book);
                        }
                    }
                }
            }
            let mut books: Vec<_> = seats.into_values().collect();
            books.sort();
            books
        };
        books
            .into_iter()
            .map(|book| self.finalized_baccarat_receipt(book))
            .collect()
    }

    /// Acknowledges a validated free shoe transition before any cards become visible.
    /// # Errors
    /// Pending paid rights, stale shoe, invalid identity or an uncertain private write.
    pub fn acknowledge_baccarat_free(
        &self,
        prepared: PreparedContinuation,
    ) -> Result<(), EconomyError> {
        self.economy_mut()
            .acknowledge_baccarat_free(self.account, prepared)
    }

    /// Reads the latest private free transition without money movement or clock advancement.
    /// # Errors
    /// Pending paid rights, invalid progress or an uncertain write requiring strict reopen.
    pub fn baccarat_free_progress(
        &self,
    ) -> Result<(Vec<PreparedContinuation>, Option<u8>), EconomyError> {
        self.economy().latest_baccarat_free(self.account)
    }

    /// Reads the balances immediately around the original settlement.
    /// # Errors
    /// Invalid, foreign, opaque or unsettled book, or uncertain durable append.
    pub fn baccarat_receipt_balances(&self, book: BookId) -> Result<NativeBalances, EconomyError> {
        let (before_credit, after_credit) = self
            .economy()
            .native_settlement_balances(self.account, book)?;
        Ok(NativeBalances {
            before_credit,
            after_credit,
        })
    }
}

fn recovery_for(
    book: BookId,
    record: &crate::economy::journal::ledger::BookRecord,
    stage: NativeRecoveryStage,
) -> NativeRecovery {
    if let Some(plan) = &record.baccarat_continuation {
        return NativeRecovery::Recoverable {
            book,
            request: plan.request().clone(),
            stage,
        };
    }
    if stage == NativeRecoveryStage::Finalized {
        NativeRecovery::None
    } else {
        NativeRecovery::OpaqueUnresolved { book }
    }
}
