//! Atomic decision/debit projection for source-bound classic Blackjack rights.
use crate::economy::{
    blackjack_continuation::invalid,
    journal::{
        events::BlackjackDecision,
        ledger::{BookStatus, DomainError, LedgerState},
    },
    units::Cents,
};
impl LedgerState {
    pub(crate) fn decide_blackjack(&mut self, e: &BlackjackDecision) -> Result<(), DomainError> {
        let mut record = self.blackjack_action_record(e)?;
        let plan = record
            .blackjack_continuation
            .as_ref()
            .ok_or_else(|| invalid(e.book, "opaque Blackjack decision"))?;
        let added = plan.added(&record.blackjack_actions)?;
        let amount = added
            .checked_sub(record.added_stake)
            .ok_or(DomainError::Overflow)?;
        let view = self.blackjack_debit(e.book, &record, amount)?;
        record.added_stake = added;
        self.accounts.insert(record.account, view);
        self.books.insert(e.book, record);
        Ok(())
    }
    fn blackjack_action_record(
        &self,
        e: &BlackjackDecision,
    ) -> Result<crate::economy::journal::ledger::BookRecord, DomainError> {
        let mut record = self.book(e.book)?.clone();
        accepted(e.book, record.status)?;
        let plan = record
            .blackjack_continuation
            .as_ref()
            .ok_or_else(|| invalid(e.book, "opaque Blackjack decision"))?;
        plan.validate_record(self.atomic_per_chip, e.book, &record)?;
        revision(e, record.blackjack_actions.len())?;
        record.blackjack_actions.push(e.action);
        plan.table(&record.blackjack_actions)?;
        Ok(record)
    }
    fn blackjack_debit(
        &self,
        book: crate::economy::units::BookId,
        r: &crate::economy::journal::ledger::BookRecord,
        amount: Cents,
    ) -> Result<crate::economy::journal::ledger::AccountView, DomainError> {
        use crate::economy::journal::ledger::{add, take};
        if amount.0 < 0 || add(r.added_stake, amount)? > r.max_contingent_stake {
            return Err(DomainError::ContingentStakeExceeded {
                book,
                limit: r.max_contingent_stake,
            });
        }
        let mut view = self.account(r.account);
        view.available = take("available balance", view.available, amount)?;
        view.locked = add(view.locked, amount)?;
        view.debited = add(view.debited, amount)?;
        Ok(view)
    }
}

fn accepted(book: crate::economy::units::BookId, status: BookStatus) -> Result<(), DomainError> {
    match status {
        BookStatus::Accepted => Ok(()),
        BookStatus::Settled { .. } | BookStatus::Finalized { .. } | BookStatus::Voided { .. } => {
            Err(invalid(book, "Blackjack decision after closed right"))
        }
    }
}
fn revision(e: &BlackjackDecision, length: usize) -> Result<(), DomainError> {
    if usize::try_from(e.revision).ok() != length.checked_add(1) {
        return Err(invalid(
            e.book,
            "stale or duplicated Blackjack decision revision",
        ));
    }
    Ok(())
}
