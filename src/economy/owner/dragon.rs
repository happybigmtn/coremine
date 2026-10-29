//! Owner authority for a continuing local Dragon shoe, separate from fresh draw plans.
use super::{BookRequest, Commitment, Economy, EconomyError, Payout};
use crate::{
    dragon_tiger::rules::continuation::PreparedContinuation,
    economy::{
        admission,
        dragon_continuation::DragonContinuation,
        journal::ledger::{BookStatus, DomainError},
        quote::types::GameId,
        units::{AccountId, BookId, Cents},
    },
};

impl Economy {
    pub(crate) fn dragon_gross(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<Cents, EconomyError> {
        Ok(self.dragon_plan(account, book)?.gross()?)
    }

    pub(crate) fn commit_dragon(
        &mut self,
        book: BookRequest,
        transition: PreparedContinuation,
    ) -> Result<Commitment, EconomyError> {
        self.ensure_native_unit()?;
        self.check_dragon_free_before(book.account, &transition)?;
        transition.validate().map_err(|_| DomainError::NativeDraw {
            book: BookId(0),
            detail: "invalid prepared Dragon transition",
        })?;
        let rules = crate::dragon_tiger::economy::rules();
        self.commit_as_planned_funded(
            book,
            Cents::ZERO,
            Some(super::native::ChanceContract::Dragon(Box::new(transition))),
            |state, quotes, book| admission::decide(state, quotes, book, Some(&rules)),
        )
    }

    pub(super) fn dragon_plan(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<&DragonContinuation, EconomyError> {
        self.ensure_ready()?;
        self.known(account)?;
        let record = self.record(book)?;
        if record.account != account || record.table != GameId::DragonTiger {
            return Err(EconomyError::ForeignNativeBook(book));
        }
        let plan = record
            .dragon_continuation
            .as_ref()
            .ok_or(EconomyError::OpaqueNativeBook(book))?;
        plan.validate_record(self.state().atomic_per_chip, book, record)?;
        Ok(plan)
    }

    pub(crate) fn resume_dragon(
        &mut self,
        account: AccountId,
        book: BookId,
    ) -> Result<(DragonContinuation, Payout), EconomyError> {
        let plan = self.dragon_plan(account, book)?.clone();
        let payout = self.resume_settlement(book, plan.gross()?, None)?;
        Ok((plan, payout))
    }

    pub(crate) fn finalized_dragon(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<(DragonContinuation, Payout), EconomyError> {
        let plan = self.dragon_plan(account, book)?.clone();
        if !matches!(self.record(book)?.status, BookStatus::Finalized { .. }) {
            return Err(EconomyError::SettlementMismatch(book));
        }
        let payout = self.settlement_payout(book, plan.gross()?, None)?;
        Ok((plan, payout))
    }
}
