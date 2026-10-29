//! Owner authority for a continuing local Baccarat shoe, separate from fresh draw plans.
use super::{BookRequest, Commitment, Economy, EconomyError, Payout};
use crate::{
    baccarat::rules::continuation::PreparedContinuation,
    economy::{
        admission,
        baccarat_continuation::BaccaratContinuation,
        journal::ledger::{BookStatus, DomainError},
        quote::types::GameId,
        units::{AccountId, BookId, Cents},
    },
};

impl Economy {
    pub(crate) fn baccarat_gross(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<Cents, EconomyError> {
        Ok(self.baccarat_plan(account, book)?.gross()?)
    }

    pub(crate) fn commit_baccarat(
        &mut self,
        book: BookRequest,
        transition: PreparedContinuation,
        rules: &crate::baccarat::economy::BookRules,
    ) -> Result<Commitment, EconomyError> {
        self.ensure_native_unit()?;
        self.check_baccarat_free_before(book.account, &transition)?;
        transition.validate().map_err(|_| DomainError::NativeDraw {
            book: BookId(0),
            detail: "invalid prepared Baccarat transition",
        })?;
        self.commit_as_planned_funded(
            book,
            Cents::ZERO,
            Some(super::native::ChanceContract::Baccarat(Box::new(
                transition,
            ))),
            |state, quotes, book| admission::decide(state, quotes, book, Some(rules)),
        )
    }

    pub(super) fn baccarat_plan(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<&BaccaratContinuation, EconomyError> {
        self.ensure_ready()?;
        self.known(account)?;
        let record = self.record(book)?;
        if record.account != account || record.table != GameId::Baccarat {
            return Err(EconomyError::ForeignNativeBook(book));
        }
        let plan = record
            .baccarat_continuation
            .as_ref()
            .ok_or(EconomyError::OpaqueNativeBook(book))?;
        plan.validate_record(self.state().atomic_per_chip, book, record)?;
        Ok(plan)
    }

    pub(crate) fn resume_baccarat(
        &mut self,
        account: AccountId,
        book: BookId,
    ) -> Result<(BaccaratContinuation, Payout), EconomyError> {
        let plan = self.baccarat_plan(account, book)?.clone();
        let payout = self.resume_settlement(book, plan.gross()?, None)?;
        Ok((plan, payout))
    }

    pub(crate) fn finalized_baccarat(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<(BaccaratContinuation, Payout), EconomyError> {
        let plan = self.baccarat_plan(account, book)?.clone();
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
