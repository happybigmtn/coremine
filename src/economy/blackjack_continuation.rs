//! Typed local classic Blackjack deal and acknowledged live-decision authority.
use crate::{
    blackjack::{
        economy::contingent,
        rules::{continuation::PreparedDeal, Decision, Phase, Table},
    },
    economy::{
        hash::Digest,
        journal::{
            events::Accepted,
            ledger::{BookRecord, BookStatus, DomainError, LedgerState},
        },
        quote::types::{GameId, Quote, QuoteRequest},
        units::{AccountId, BookId, CarryMultiplier, Cents, Epoch, Multiplier, SubAtomic},
    },
};
use serde::{Deserialize, Serialize};

pub(crate) fn invalid(book: BookId, detail: &'static str) -> DomainError {
    DomainError::NativeDraw { book, detail }
}
fn source() -> Result<Digest, DomainError> {
    let files: [&[u8]; 5] = [
        include_bytes!("../../Cargo.lock"),
        include_bytes!("../blackjack/rules.rs"),
        include_bytes!("../blackjack/rules/continuation.rs"),
        include_bytes!("../blackjack/economy.rs"),
        include_bytes!("../lightning_blackjack/rules.rs"),
    ];
    Digest::of_json(&files.map(Digest::of_bytes))
        .map_err(|_| invalid(BookId(0), "Blackjack source identity"))
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlackjackContinuation {
    version: u16,
    source: Digest,
    account: AccountId,
    book: BookId,
    epoch: Epoch,
    multiplier: Multiplier,
    quote: Quote,
    prepared: PreparedDeal,
    predecessor: Option<Digest>,
    seal: Digest,
}
impl BlackjackContinuation {
    pub(crate) fn bind(
        event: &Accepted,
        prepared: PreparedDeal,
        prior: Option<&BookRecord>,
    ) -> Result<Self, DomainError> {
        let predecessor = prior
            .and_then(|r| r.blackjack_continuation.as_ref())
            .map(|p| p.seal);
        let mut plan = Self {
            version: 1,
            source: source()?,
            account: event.account,
            book: event.book,
            epoch: event.epoch,
            multiplier: event.multiplier,
            quote: event.quote.clone(),
            prepared,
            predecessor,
            seal: Digest::of_bytes(&[]),
        };
        plan.seal = plan.seal()?;
        plan.validate_body()?;
        plan.check_predecessor(prior)?;
        Ok(plan)
    }
    fn seal(&self) -> Result<Digest, DomainError> {
        Digest::of_json(&(
            "edge-local-classic-blackjack-v1",
            self.version,
            self.source,
            self.account,
            self.book,
            self.epoch,
            self.multiplier,
            &self.quote,
            &self.prepared,
            self.predecessor,
        ))
        .map_err(|_| invalid(self.book, "Blackjack encoding"))
    }
    fn validate_body(&self) -> Result<(), DomainError> {
        let identity = (self.version, self.source, self.seal, &self.quote);
        let expected = (
            1,
            source()?,
            self.seal()?,
            &Quote::seal(self.quote.terms.clone())
                .map_err(|_| invalid(self.book, "Blackjack quote seal"))?,
        );
        if identity != expected {
            return Err(invalid(self.book, "Blackjack producer or encoding differs"));
        }
        self.validate_request()?;
        self.table(&[])?;
        Ok(())
    }
    fn validate_request(&self) -> Result<(), DomainError> {
        let request = QuoteRequest::from_terms(&self.quote.terms)
            .map_err(|_| invalid(self.book, "Blackjack accepted request"))?;
        let prepared = self
            .prepared
            .request()
            .map_err(|_| invalid(self.book, "Blackjack prepared request"))?;
        if request != prepared || request.game != self.prepared.variant().game() {
            return Err(invalid(
                self.book,
                "Blackjack quote differs from the original shoe/book",
            ));
        }
        Ok(())
    }
    pub(crate) fn check_predecessor(&self, prior: Option<&BookRecord>) -> Result<(), DomainError> {
        let previous = prior.and_then(|r| r.blackjack_continuation.as_ref());
        if self.predecessor != previous.map(|p| p.seal) {
            return Err(invalid(self.book, "Blackjack predecessor seal differs"));
        }
        match (prior, previous) {
            (None, Some(_)) => Err(invalid(self.book, "unbound Blackjack predecessor")),
            (Some(record), Some(plan)) => self
                .prepared
                .follows(&plan.prepared, &record.blackjack_actions)
                .map_err(|_| invalid(self.book, "Blackjack shoe or action chain differs")),
            (Some(_), None) | (None, None) => {
                if !self.prepared.is_initial() {
                    return Err(invalid(self.book, "unbound Blackjack past rounds"));
                }
                Ok(())
            }
        }
    }
    pub(crate) fn validate_accept(
        &self,
        state: &LedgerState,
        e: &Accepted,
    ) -> Result<(), DomainError> {
        self.validate_body()?;
        let identity = (
            state.atomic_per_chip,
            e.account,
            e.book,
            e.epoch,
            e.multiplier,
            e.table,
            &e.quote,
            e.run,
        );
        let expected = (
            100,
            self.account,
            self.book,
            self.epoch,
            self.multiplier,
            self.prepared.variant().game(),
            &self.quote,
            None,
        );
        if identity != expected || mixed(e) {
            return Err(invalid(e.book, "Blackjack acceptance identity differs"));
        }
        check_pending(state, self.account, self.book, e.table)?;
        self.check_predecessor(latest(state, self.account, e.table))
    }
    pub(crate) fn validate_record(
        &self,
        unit: u64,
        book: BookId,
        r: &BookRecord,
    ) -> Result<(), DomainError> {
        self.validate_body()?;
        let identity = (
            unit,
            book,
            r.account,
            r.table,
            r.quote_id,
            r.epoch,
            r.multiplier,
            r.run,
        );
        let expected = (
            100,
            self.book,
            self.account,
            self.prepared.variant().game(),
            self.quote.id,
            self.epoch,
            self.multiplier,
            None,
        );
        if identity != expected || mixed_record(r) {
            return Err(invalid(book, "Blackjack restored identity differs"));
        }
        self.check_financial(r)?;
        self.check_carry_flag(r)?;
        self.check_stage(r)
    }
    fn check_financial(&self, r: &BookRecord) -> Result<(), DomainError> {
        let t = &self.quote.terms;
        let (floor, dust) = SubAtomic::floor_of(t.credit)?;
        let actual = (
            r.stake,
            r.fees,
            r.max_profit,
            r.max_contingent_stake,
            r.raw_cost,
            r.credit,
            r.credit_floor,
            r.credit_dust,
            r.added_stake,
            r.contract,
        );
        let expected = (
            t.stake,
            t.fees,
            t.max_profit,
            t.max_contingent_stake,
            t.pricing.cost(),
            t.credit,
            floor,
            dust,
            self.added(&r.blackjack_actions)?,
            None,
        );
        if actual != expected {
            return Err(invalid(self.book, "Blackjack financial projection differs"));
        }
        Ok(())
    }
    fn check_stage(&self, r: &BookRecord) -> Result<(), DomainError> {
        match r.status {
            BookStatus::Accepted => {
                self.table(&r.blackjack_actions)?;
            }
            BookStatus::Settled { gross, .. } | BookStatus::Finalized { gross, .. } => {
                if Some(gross) != self.gross(&r.blackjack_actions)? {
                    return Err(invalid(self.book, "Blackjack settlement differs"));
                }
            }
            BookStatus::Voided { .. } => return Err(invalid(self.book, "Blackjack chance voided")),
        }
        Ok(())
    }
    pub(crate) fn table(&self, actions: &[Decision]) -> Result<Table, DomainError> {
        self.prepared
            .restore(actions)
            .map_err(|_| invalid(self.book, "unreachable Blackjack action"))
    }
    pub(crate) fn added(&self, actions: &[Decision]) -> Result<Cents, DomainError> {
        let mut added = 0_i64;
        for (index, action) in actions.iter().enumerate() {
            let table = self.table(&actions[..index])?;
            if let Some((amount, _)) = contingent(&table, *action) {
                added = added.checked_add(amount).ok_or(DomainError::Overflow)?;
            }
        }
        Ok(Cents(added))
    }
    pub(crate) fn gross(&self, actions: &[Decision]) -> Result<Option<Cents>, DomainError> {
        let table = self.table(actions)?;
        Ok((table.phase == Phase::Settled)
            .then(|| Cents(self.prepared.variant().gross(&table.settlements))))
    }
    pub(crate) fn earned(
        &self,
        actions: &[Decision],
    ) -> Result<Option<CarryMultiplier>, DomainError> {
        let table = self.table(actions)?;
        Ok(self.prepared.variant().earned(&table.settlements, &table))
    }
    fn check_carry_flag(&self, r: &BookRecord) -> Result<(), DomainError> {
        if !r.carry_booked {
            return Ok(());
        }
        match r.status {
            BookStatus::Finalized { .. } => {
                if self.earned(&r.blackjack_actions)?.is_none() {
                    return Err(invalid(self.book, "Blackjack booked an unearned carry"));
                }
                Ok(())
            }
            BookStatus::Accepted | BookStatus::Settled { .. } | BookStatus::Voided { .. } => Err(
                invalid(self.book, "Blackjack carry booked before finalization"),
            ),
        }
    }
    pub(crate) fn prepared(&self) -> &PreparedDeal {
        &self.prepared
    }
}
pub(crate) fn latest(state: &LedgerState, account: AccountId, game: GameId) -> Option<&BookRecord> {
    state
        .books
        .values()
        .rev()
        .find(|r| r.account == account && r.table == game)
}
fn check_pending(
    state: &LedgerState,
    account: AccountId,
    book: BookId,
    game: GameId,
) -> Result<(), DomainError> {
    for r in state
        .books
        .values()
        .filter(|r| r.account == account && r.table == game)
    {
        match r.status {
            BookStatus::Accepted | BookStatus::Settled { .. } => {
                return Err(invalid(book, "prior Blackjack right remains unfinished"));
            }
            BookStatus::Finalized { .. } | BookStatus::Voided { .. } => {}
        }
    }
    Ok(())
}
fn mixed(e: &Accepted) -> bool {
    e.draw_plan.is_some()
        || e.dragon_continuation.is_some()
        || e.baccarat_continuation.is_some()
        || e.boosted_continuation.is_some()
}
fn mixed_record(r: &BookRecord) -> bool {
    r.draw_plan.is_some()
        || r.dragon_continuation.is_some()
        || r.baccarat_continuation.is_some()
        || r.boosted_continuation.is_some()
}
