//! Owner authority for a continuing local Boosted shoe, separate from fresh draw plans.
use super::{BookRequest, Commitment, Economy, EconomyError, Payout};
use crate::{
    boosted_baccarat::rules::continuation::PreparedContinuation,
    economy::{
        admission,
        boosted_continuation::BoostedContinuation,
        journal::ledger::{BookStatus, DomainError},
        units::{AccountId, BookId, Cents},
    },
};

impl Economy {
    pub(crate) fn boosted_gross(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<Cents, EconomyError> {
        Ok(self.boosted_plan(account, book)?.gross()?)
    }

    pub(crate) fn commit_boosted(
        &mut self,
        book: BookRequest,
        transition: PreparedContinuation,
        rules: &impl crate::economy::quote::validate::ValidateBook,
    ) -> Result<Commitment, EconomyError> {
        self.ensure_native_unit()?;
        self.check_boosted_free_before(book.account, &transition)?;
        transition.validate().map_err(|_| DomainError::NativeDraw {
            book: BookId(0),
            detail: "invalid prepared Boosted transition",
        })?;
        self.commit_as_planned_funded(
            book,
            Cents::ZERO,
            Some(super::native::ChanceContract::Boosted(Box::new(transition))),
            |state, quotes, book| admission::decide(state, quotes, book, Some(rules)),
        )
    }

    pub(super) fn boosted_plan(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<&BoostedContinuation, EconomyError> {
        self.ensure_ready()?;
        self.known(account)?;
        let record = self.record(book)?;
        if record.account != account {
            return Err(EconomyError::ForeignNativeBook(book));
        }
        let plan = record
            .boosted_continuation
            .as_ref()
            .ok_or(EconomyError::OpaqueNativeBook(book))?;
        plan.validate_record(self.state().atomic_per_chip, book, record)?;
        Ok(plan)
    }

    pub(crate) fn resume_boosted(
        &mut self,
        account: AccountId,
        book: BookId,
    ) -> Result<(BoostedContinuation, Payout), EconomyError> {
        let plan = self.boosted_plan(account, book)?.clone();
        let payout = self.resume_settlement(book, plan.gross()?, None)?;
        Ok((plan, payout))
    }

    pub(crate) fn finalized_boosted(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<(BoostedContinuation, Payout), EconomyError> {
        let plan = self.boosted_plan(account, book)?.clone();
        match self.record(book)?.status {
            BookStatus::Finalized { .. } => {}
            BookStatus::Accepted | BookStatus::Settled { .. } | BookStatus::Voided { .. } => {
                return Err(EconomyError::SettlementMismatch(book));
            }
        }
        let payout = self.settlement_payout(book, plan.gross()?, None)?;
        Ok((plan, payout))
    }
}
