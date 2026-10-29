//! One acknowledged Dragon deal, and replay of the same owned right after restart.
use super::{
    next_draw, NativeBalances, NativeRecovery, NativeRecoveryStage, Payable, Play, Wallet,
};
use crate::{
    dragon_tiger::rules::continuation::PreparedContinuation,
    economy::{
        dragon_continuation::DragonContinuation,
        journal::ledger::BookStatus,
        owner::{BookRequest, Commitment, EconomyError, Payout},
        quote::types::{GameId, QuoteRequest},
        units::{BookId, Cents},
    },
};

/// A validated original local Dragon receipt and its private shoe continuation.
#[derive(Clone, Debug)]
pub struct DragonReceipt {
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
    pub fn play_recoverable_dragon(
        &self,
        request: QuoteRequest,
        prepared: PreparedContinuation,
    ) -> Result<Play<PreparedContinuation>, EconomyError> {
        let committed = {
            let mut owner = self.economy_mut();
            let draw_key = next_draw(&owner, request.game)?;
            let quote = owner.quotes().quote(&request)?;
            owner.commit_dragon(
                BookRequest {
                    account: self.account,
                    request,
                    quote,
                    draw_key,
                    run: None,
                },
                prepared.clone(),
            )?
        };
        let book = match committed {
            Commitment::Refused(reason) => return Ok(Play::Refused(reason)),
            Commitment::Accepted(book) => book,
        };
        let gross = self.economy().dragon_gross(self.account, book)?;
        match self.resume_dragon(book) {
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

    /// Discovers the oldest unfinished right before the latest completed Dragon reveal.
    /// # Errors
    /// An uncertain durable append requires strict reopen.
    pub fn dragon_recovery(&self) -> Result<NativeRecovery, EconomyError> {
        let owner = self.economy();
        owner.ensure_ready()?;
        let mut latest = NativeRecovery::None;
        for (book, record) in &owner.state().books {
            if record.account != self.account || record.table != GameId::DragonTiger {
                continue;
            }
            let Some(stage) = recovery_stage(record.status) else {
                continue;
            };
            let recovery = record.dragon_continuation.as_ref().map_or_else(
                || {
                    if stage == NativeRecoveryStage::Finalized {
                        NativeRecovery::None
                    } else {
                        NativeRecovery::OpaqueUnresolved { book: *book }
                    }
                },
                |plan| NativeRecovery::Recoverable {
                    book: *book,
                    request: plan.request().clone(),
                    stage,
                },
            );
            if stage != NativeRecoveryStage::Finalized {
                return Ok(recovery);
            }
            latest = recovery;
        }
        Ok(latest)
    }

    fn dragon_receipt(
        &self,
        book: BookId,
        plan: &DragonContinuation,
        payout: Payout,
    ) -> Result<DragonReceipt, EconomyError> {
        Ok(DragonReceipt {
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
    pub fn resume_dragon(&self, book: BookId) -> Result<DragonReceipt, EconomyError> {
        let (plan, payout) = self.economy_mut().resume_dragon(self.account, book)?;
        self.dragon_receipt(book, &plan, payout)
    }

    /// Reads a completed receipt without advancing the clock or emitting economic events.
    /// # Errors
    /// Foreign, opaque, unfinished or invalid book, or uncertain durable append.
    pub fn finalized_dragon_receipt(&self, book: BookId) -> Result<DragonReceipt, EconomyError> {
        let (plan, payout) = self.economy().finalized_dragon(self.account, book)?;
        self.dragon_receipt(book, &plan, payout)
    }

    /// Acknowledges a validated free shoe transition before any cards become visible.
    /// # Errors
    /// Pending paid rights, stale shoe, invalid identity or an uncertain private write.
    pub fn acknowledge_dragon_free(
        &self,
        prepared: PreparedContinuation,
    ) -> Result<(), EconomyError> {
        self.economy_mut()
            .acknowledge_dragon_free(self.account, prepared)
    }

    /// Reads the latest private free transition without money movement or clock advancement.
    /// # Errors
    /// Pending paid rights, invalid progress or an uncertain write requiring strict reopen.
    pub fn dragon_free_progress(&self) -> Result<Option<PreparedContinuation>, EconomyError> {
        self.economy().latest_dragon_free(self.account)
    }

    /// Reads the balances immediately around the original settlement.
    /// # Errors
    /// Invalid, foreign, opaque or unsettled book, or uncertain durable append.
    pub fn dragon_receipt_balances(&self, book: BookId) -> Result<NativeBalances, EconomyError> {
        let (before_credit, after_credit) = self
            .economy()
            .native_settlement_balances(self.account, book)?;
        Ok(NativeBalances {
            before_credit,
            after_credit,
        })
    }
}
