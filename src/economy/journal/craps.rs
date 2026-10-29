//! Typed native roll metadata sequences existing money events without a second journal.
use crate::{
    craps::continuation::{invalid, projection, Finish, Intent, Record},
    economy::{
        journal::{
            events::EconomicEvent,
            ledger::{DomainError, LedgerState},
        },
        units::AccountId,
    },
};
impl LedgerState {
    /// Applies an event; incomplete native rolls admit only their exact next financial event.
    /// # Errors
    /// The original ledger error, or an unauthenticated/out-of-order Craps operation.
    pub fn apply(&mut self, event: &EconomicEvent) -> Result<(), DomainError> {
        if let Some(account) = self
            .craps
            .iter()
            .find_map(|(id, r)| r.pending.as_ref().map(|_| *id))
        {
            return self.apply_craps_next(account, event);
        }
        if let EconomicEvent::CrapsStarted(intent) = event {
            return self.start_craps(intent);
        }
        if let EconomicEvent::CrapsFinished(_) = event {
            return Err(invalid("Craps finish without intent"));
        }
        self.guard_craps_books(event)?;
        self.apply_craps_base(event)
    }
    fn start_craps(&mut self, intent: &Intent) -> Result<(), DomainError> {
        intent.validate(self)?;
        let pending = projection(self, intent)?;
        let record = Record {
            source: intent.source,
            revision: intent.revision,
            after: intent.before.clone(),
            disclosure: pending.disclosure.clone(),
            pending: Some(pending),
        };
        self.craps.insert(intent.account, record);
        Ok(())
    }
    fn apply_craps_next(
        &mut self,
        account: AccountId,
        event: &EconomicEvent,
    ) -> Result<(), DomainError> {
        let record = self
            .craps
            .get(&account)
            .ok_or_else(|| invalid("Craps roll disappeared"))?;
        if record.source != crate::craps::continuation::source()? {
            return Err(invalid(
                "incomplete Craps roll requires its original source",
            ));
        }
        let pending = record
            .pending
            .as_ref()
            .ok_or_else(|| invalid("Craps pending disappeared"))?;
        if pending.cursor == pending.events.len() {
            return self.finish_craps(
                Finish {
                    account,
                    revision: record.revision,
                },
                event,
            );
        }
        self.apply_craps_money(account, event)
    }
    fn apply_craps_money(
        &mut self,
        account: AccountId,
        event: &EconomicEvent,
    ) -> Result<(), DomainError> {
        let pending = self
            .craps
            .get(&account)
            .and_then(|r| r.pending.as_ref())
            .ok_or_else(|| invalid("Craps pending missing"))?;
        if pending.events.get(pending.cursor) != Some(event) {
            return Err(invalid("Craps roll must resume exact next event"));
        }
        self.apply_craps_base(event)?;
        self.advance_craps_cursor(account);
        Ok(())
    }
    fn advance_craps_cursor(&mut self, account: AccountId) {
        if let Some(record) = self.craps.get_mut(&account) {
            if let Some(pending) = &mut record.pending {
                pending.cursor += 1;
            }
        }
    }
    fn finish_craps(&mut self, finish: Finish, event: &EconomicEvent) -> Result<(), DomainError> {
        if event != &EconomicEvent::CrapsFinished(finish) {
            return Err(invalid("Craps finish differs"));
        }
        let record = self
            .craps
            .get_mut(&finish.account)
            .ok_or_else(|| invalid("Craps record missing"))?;
        let pending = record
            .pending
            .take()
            .ok_or_else(|| invalid("Craps pending missing"))?;
        record.after = pending.after;
        record.disclosure = pending.disclosure;
        Ok(())
    }
    fn guard_craps_books(&self, event: &EconomicEvent) -> Result<(), DomainError> {
        if let EconomicEvent::Accepted(e) = event {
            if e.table == crate::economy::quote::types::GameId::Craps
                && self.craps.contains_key(&e.account)
            {
                return Err(invalid("native Craps acceptance requires owned roll"));
            }
        }
        let Some(book) = affected_book(event) else {
            return Ok(());
        };
        for record in self.craps.values() {
            record.check_mutation(book, event)?;
        }
        Ok(())
    }
}
fn affected_book(event: &EconomicEvent) -> Option<crate::economy::units::BookId> {
    match event {
        EconomicEvent::StakeAdded(e) => Some(e.book),
        EconomicEvent::ContractAdvanced(e) => Some(e.book),
        EconomicEvent::Voided(e) => Some(e.book),
        EconomicEvent::Settled(e) => Some(e.book),
        EconomicEvent::CrapsStarted(_)
        | EconomicEvent::CrapsFinished(_)
        | EconomicEvent::Deposited(_)
        | EconomicEvent::Withdrawn(_)
        | EconomicEvent::Accepted(_)
        | EconomicEvent::Refused(_)
        | EconomicEvent::BlackjackDecision(_)
        | EconomicEvent::Finalized(_)
        | EconomicEvent::CarryBooked(_)
        | EconomicEvent::CarryForfeited(_)
        | EconomicEvent::QueuePaid(_)
        | EconomicEvent::CapitalEvent(_)
        | EconomicEvent::CouponIssued(_)
        | EconomicEvent::HourClosed(_)
        | EconomicEvent::EpochClosed(_)
        | EconomicEvent::CostPaid(_)
        | EconomicEvent::Claimed(_)
        | EconomicEvent::Swept(_)
        | EconomicEvent::SolDonated(_)
        | EconomicEvent::PolicyActivated(_)
        | EconomicEvent::PolicyPublished(_)
        | EconomicEvent::AdmissionHalted(_)
        | EconomicEvent::AdmissionResumed(_)
        | EconomicEvent::FaultReported(_)
        | EconomicEvent::WindDownAnnounced(_)
        | EconomicEvent::WindDownStarted(_)
        | EconomicEvent::WindDownPaid(_)
        | EconomicEvent::WindDownCompleted(_) => None,
    }
}
impl Record {
    fn holds(&self, book: crate::economy::units::BookId) -> bool {
        self.after
            .held
            .values()
            .any(|h| h.book == book || h.odds.is_some_and(|(id, _)| id == book))
    }
    fn check_mutation(
        &self,
        book: crate::economy::units::BookId,
        event: &EconomicEvent,
    ) -> Result<(), DomainError> {
        if self.holds(book) {
            return Err(invalid("typed Craps chance requires owned roll"));
        }
        if let Some(gross) = self.after.payables.get(&book) {
            if let EconomicEvent::Settled(e) = event {
                if e.gross == *gross {
                    return Ok(());
                }
            }
            return Err(invalid("Craps known payable must settle exact amount"));
        }
        Ok(())
    }
}
