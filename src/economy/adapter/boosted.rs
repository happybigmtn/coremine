//! One acknowledged Boosted deal, and replay of the same owned right after restart.
use super::{
    next_draw, NativeBalances, NativeRecovery, NativeRecoveryStage, Payable, Play, Wallet,
};
use crate::{
    boosted_baccarat::rules::continuation::{PreparedContinuation, Variant},
    economy::{
        boosted_continuation::BoostedContinuation,
        journal::ledger::BookStatus,
        owner::{BookRequest, Commitment, EconomyError, Payout},
        quote::types::QuoteRequest,
        units::{BookId, Cents},
    },
};

/// A validated original local Boosted receipt and its private shoe continuation.
#[derive(Clone, Debug)]
pub struct BoostedReceipt {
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
    pub fn play_recoverable_boosted(
        &self,
        request: QuoteRequest,
        prepared: PreparedContinuation,
        rules: &impl crate::economy::quote::validate::ValidateBook,
    ) -> Result<Play<PreparedContinuation>, EconomyError> {
        let committed = self.accept_boosted(request, &prepared, rules)?;
        let book = match committed {
            Commitment::Refused(reason) => return Ok(Play::Refused(reason)),
            Commitment::Accepted(book) => book,
        };
        let gross = self.economy().boosted_gross(self.account, book)?;
        match self.resume_boosted(book) {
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

    fn accept_boosted(
        &self,
        request: QuoteRequest,
        prepared: &PreparedContinuation,
        rules: &impl crate::economy::quote::validate::ValidateBook,
    ) -> Result<Commitment, EconomyError> {
        let mut owner = self.economy_mut();
        let draw_key = next_draw(&owner, request.game)?;
        let quote = owner.quotes().quote(&request)?;
        owner.commit_boosted(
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

    /// Discovers the oldest unfinished right before the latest completed Boosted reveal.
    /// # Errors
    /// An uncertain durable append requires strict reopen.
    pub fn boosted_recovery(&self, variant: Variant) -> Result<NativeRecovery, EconomyError> {
        let owner = self.economy();
        owner.ensure_ready()?;
        let mut latest = NativeRecovery::None;
        for (book, record) in &owner.state().books {
            if record.account != self.account || record.table != variant.game() {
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

    fn boosted_receipt(
        &self,
        book: BookId,
        plan: &BoostedContinuation,
        payout: Payout,
    ) -> Result<BoostedReceipt, EconomyError> {
        Ok(BoostedReceipt {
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
    pub fn resume_boosted(&self, book: BookId) -> Result<BoostedReceipt, EconomyError> {
        let (plan, payout) = self.economy_mut().resume_boosted(self.account, book)?;
        self.boosted_receipt(book, &plan, payout)
    }

    /// Reads a completed receipt without advancing the clock or emitting economic events.
    /// # Errors
    /// Foreign, opaque, unfinished or invalid book, or uncertain durable append.
    pub fn finalized_boosted_receipt(&self, book: BookId) -> Result<BoostedReceipt, EconomyError> {
        let (plan, payout) = self.economy().finalized_boosted(self.account, book)?;
        self.boosted_receipt(book, &plan, payout)
    }

    /// Acknowledges a validated free shoe transition before any cards become visible.
    /// # Errors
    /// Pending paid rights, stale shoe, invalid identity or an uncertain private write.
    pub fn acknowledge_boosted_free(
        &self,
        prepared: PreparedContinuation,
    ) -> Result<(), EconomyError> {
        self.economy_mut()
            .acknowledge_boosted_free(self.account, prepared)
    }

    /// Reads the latest private free transition without money movement or clock advancement.
    /// # Errors
    /// Pending paid rights, invalid progress or an uncertain write requiring strict reopen.
    pub fn boosted_free_progress(
        &self,
        variant: Variant,
    ) -> Result<Option<PreparedContinuation>, EconomyError> {
        self.economy().latest_boosted_free(self.account, variant)
    }

    /// Reads the balances immediately around the original settlement.
    /// # Errors
    /// Invalid, foreign, opaque or unsettled book, or uncertain durable append.
    pub fn boosted_receipt_balances(&self, book: BookId) -> Result<NativeBalances, EconomyError> {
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
    if let Some(plan) = &record.boosted_continuation {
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
