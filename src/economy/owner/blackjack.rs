//! Classic live-hand authority; chance and action/debit revisions share the durable journal.
use crate::{
    blackjack::{
        economy::Variant,
        rules::{continuation::PreparedDeal, Decision, Table},
    },
    economy::{
        adapter::BlackjackRestore,
        admission,
        blackjack_continuation::{invalid, latest},
        journal::{
            events::{BlackjackDecision, EconomicEvent},
            ledger::BookStatus,
        },
        owner::{BookRequest, Commitment, Economy, EconomyError},
        units::{AccountId, BookId, Cents},
    },
};
impl Economy {
    pub(crate) fn prepare_blackjack(
        &self,
        account: AccountId,
        table: &Table,
        variant: Variant,
    ) -> Result<PreparedDeal, EconomyError> {
        self.ensure_native_unit()?;
        let prior = latest(self.state(), account, variant.game()).and_then(|r| {
            r.blackjack_continuation
                .as_ref()
                .map(|plan| (plan.prepared(), r.blackjack_actions.as_slice()))
        });
        PreparedDeal::prepare_variant(table, variant, prior)
            .map_err(|_| invalid(BookId(0), "Blackjack live table or shoe differs").into())
    }
    pub(crate) fn commit_blackjack(
        &mut self,
        book: BookRequest,
        prepared: PreparedDeal,
    ) -> Result<Commitment, EconomyError> {
        self.ensure_native_unit()?;
        let rules = prepared.variant().rules();
        self.commit_as_planned_funded(
            book,
            Cents::ZERO,
            Some(crate::economy::owner::native::ChanceContract::Blackjack(
                Box::new(prepared),
            )),
            |state, quotes, book| admission::decide(state, quotes, book, Some(&rules)),
        )
    }
    pub(crate) fn decide_blackjack(
        &mut self,
        account: AccountId,
        book: BookId,
        action: Decision,
    ) -> Result<(), EconomyError> {
        self.ensure_native_unit()?;
        self.catch_up()?;
        let r = self.record(book)?;
        if r.account != account {
            return Err(EconomyError::ForeignNativeBook(book));
        }
        let revision = u32::try_from(r.blackjack_actions.len())
            .ok()
            .and_then(|n| n.checked_add(1))
            .ok_or_else(|| invalid(book, "decision revision overflow"))?;
        self.emit(EconomicEvent::BlackjackDecision(BlackjackDecision {
            book,
            revision,
            action,
        }))
    }
    pub(crate) fn restore_blackjack(
        &mut self,
        account: AccountId,
        game: crate::economy::quote::types::GameId,
    ) -> Result<Option<BlackjackRestore>, EconomyError> {
        self.ensure_native_unit()?;
        let Some((book, record)) = self.blackjack_right(account, game)? else {
            return Ok(None);
        };
        let (table, gross) = self.blackjack_snapshot(book, &record)?;
        let paid_now = self.resume_blackjack_tail(book, gross)?;
        let plan = record
            .blackjack_continuation
            .as_ref()
            .ok_or(EconomyError::OpaqueNativeBook(book))?;
        Ok(Some(BlackjackRestore {
            book,
            table,
            paid_now,
            variant: plan.prepared().variant(),
            lightning: plan.prepared().lightning(),
        }))
    }
    fn blackjack_snapshot(
        &self,
        book: BookId,
        record: &crate::economy::journal::ledger::BookRecord,
    ) -> Result<(Table, Option<Cents>), EconomyError> {
        let plan = record
            .blackjack_continuation
            .as_ref()
            .ok_or(EconomyError::OpaqueNativeBook(book))?;
        plan.validate_record(self.state().atomic_per_chip, book, record)?;
        Ok((
            plan.table(&record.blackjack_actions)?,
            plan.gross(&record.blackjack_actions)?,
        ))
    }
    fn resume_blackjack_tail(
        &mut self,
        book: BookId,
        gross: Option<Cents>,
    ) -> Result<Option<i64>, EconomyError> {
        let record = self.record(book)?;
        let earned = record
            .blackjack_continuation
            .as_ref()
            .map(|plan| plan.earned(&record.blackjack_actions))
            .transpose()?
            .flatten();
        gross
            .map(|gross| {
                self.resume_settlement(book, gross, earned)
                    .map(|payout| payout.paid_now.0)
            })
            .transpose()
    }
    fn blackjack_right(
        &self,
        account: AccountId,
        game: crate::economy::quote::types::GameId,
    ) -> Result<Option<(BookId, crate::economy::journal::ledger::BookRecord)>, EconomyError> {
        self.ensure_ready()?;
        let mut latest = None;
        for (book, r) in self
            .state()
            .books
            .iter()
            .filter(|(_, r)| r.account == account && r.table == game)
        {
            match r.status {
                BookStatus::Accepted | BookStatus::Settled { .. } => {
                    return Ok(Some((*book, r.clone())));
                }
                BookStatus::Finalized { .. } => {
                    if r.blackjack_continuation.is_some() {
                        latest = Some((*book, r.clone()));
                    }
                }
                BookStatus::Voided { .. } => {}
            }
        }
        Ok(latest)
    }
}
