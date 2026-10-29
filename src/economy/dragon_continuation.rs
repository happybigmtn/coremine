//! Versioned local Dragon Tiger chance, committed with the funded acceptance.
//!
//! This is a local demonstration contract. The hash binds the private shoe to the
//! financial record; it does not establish external randomness or encrypted custody.
use crate::{
    dragon_tiger::{
        economy::family,
        rules::{continuation::PreparedContinuation, settle_book, Bet},
    },
    economy::{
        hash::Digest,
        journal::{
            events::Accepted,
            ledger::{BookRecord, BookStatus, DomainError, LedgerState},
        },
        quote::types::{GameId, Quote, QuoteRequest, TableState, Target},
        units::{AccountId, BookId, Cents, Epoch, Multiplier, SubAtomic},
    },
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const PROTOCOL_V1: &str = "edge-local-dragon-continuation-v1";
const PROTOCOL_V2: &str = "edge-local-dragon-continuation-v2";
// Exact acknowledged producers of the unchanged local Dragon law. These identities
// survive mechanical source repairs; historical contracts and seals are never rewritten.
const ACKNOWLEDGED_SCHEMA1_SOURCES: [&str; 2] = [
    "4dff2cb80df4f1b7e09960e77414b4cfbac58e17b4b5c4d79076d30a11dd9cd2",
    "749504e739e74c3f071ae17cd7baef8175b3c457c32cb001854aa011487603f9",
];
const ACKNOWLEDGED_SCHEMA2_SOURCES: [&str; 2] = [
    "67414a1f6f2d6ade7ccc2e621802d4def016e0065918a1db46b52af86672fd88",
    "2725de66ebf76e9a9bcc9d5161653b1b07a9fcc91e1076b4752118c2805fc42d",
];

fn invalid(book: BookId, detail: &'static str) -> DomainError {
    DomainError::NativeDraw { book, detail }
}

fn producer_hashes() -> [Digest; 4] {
    let sources: [&[u8]; 4] = [
        include_bytes!("../../Cargo.lock"),
        include_bytes!("../dragon_tiger/rules.rs"),
        include_bytes!("../dragon_tiger/rules/continuation.rs"),
        include_bytes!("../dragon_tiger/economy.rs"),
    ];
    sources.map(Digest::of_bytes)
}

fn source_identity(book: BookId) -> Result<Digest, DomainError> {
    Digest::of_json(&(PROTOCOL_V2, producer_hashes()))
        .map_err(|_| invalid(book, "Dragon source identity"))
}

fn legacy_source_matches(source: Digest) -> bool {
    ACKNOWLEDGED_SCHEMA1_SOURCES.contains(&source.to_hex().as_str())
}

fn protocol(schema: u16, book: BookId) -> Result<&'static str, DomainError> {
    match schema {
        1 => Ok(PROTOCOL_V1),
        2 => Ok(PROTOCOL_V2),
        _ => Err(invalid(book, "unsupported Dragon schema")),
    }
}

/// The exact local deal and shoe transition, never a fresh independent draw plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DragonContinuation {
    schema: u16,
    source: Digest,
    atomic_per_chip: u64,
    account: AccountId,
    book: BookId,
    epoch: Epoch,
    multiplier: Multiplier,
    quote: Quote,
    request: QuoteRequest,
    transition: PreparedContinuation,
    predecessor: Option<Digest>,
    seal: Digest,
}

impl DragonContinuation {
    pub(crate) fn bind(
        event: &Accepted,
        transition: PreparedContinuation,
        prior: Option<&Self>,
    ) -> Result<Self, DomainError> {
        let request = QuoteRequest::from_terms(&event.quote.terms)
            .map_err(|_| invalid(event.book, "invalid Dragon request"))?;
        let mut value = Self {
            schema: 2,
            source: source_identity(event.book)?,
            atomic_per_chip: 100,
            account: event.account,
            book: event.book,
            epoch: event.epoch,
            multiplier: event.multiplier,
            quote: event.quote.clone(),
            request,
            transition,
            predecessor: prior.map(|previous| previous.seal),
            seal: Digest::of_bytes(&[]),
        };
        value.seal = value.canonical_seal()?;
        value.validate_body()?;
        value.check_predecessor(prior)?;
        Ok(value)
    }

    fn canonical_seal(&self) -> Result<Digest, DomainError> {
        Digest::of_json(&(
            protocol(self.schema, self.book)?,
            self.schema,
            self.source,
            self.atomic_per_chip,
            self.account,
            self.book,
            self.epoch,
            self.multiplier,
            &self.quote,
            &self.request,
            &self.transition,
            self.predecessor,
        ))
        .map_err(|_| invalid(self.book, "invalid Dragon encoding"))
    }

    fn validate_body(&self) -> Result<(), DomainError> {
        let source_matches = match self.schema {
            1 => legacy_source_matches(self.source),
            2 => {
                self.source == source_identity(self.book)?
                    || ACKNOWLEDGED_SCHEMA2_SOURCES.contains(&self.source.to_hex().as_str())
            }
            _ => return Err(invalid(self.book, "unsupported Dragon schema")),
        };
        if !source_matches || (self.atomic_per_chip, self.seal) != (100, self.canonical_seal()?) {
            return Err(invalid(
                self.book,
                "unsupported or inconsistent Dragon contract",
            ));
        }
        self.transition
            .validate()
            .map_err(|_| invalid(self.book, "invalid Dragon shoe transition"))?;
        let request = QuoteRequest::from_terms(&self.quote.terms)
            .map_err(|_| invalid(self.book, "invalid Dragon quote request"))?;
        let sealed = Quote::seal(self.quote.terms.clone())
            .map_err(|_| invalid(self.book, "invalid Dragon quote seal"))?;
        let quoted = (
            &self.quote,
            &request,
            request.game,
            self.quote.terms.model_id.as_str(),
            self.quote.terms.max_contingent_stake,
            &request.table,
        );
        let expected = (
            &sealed,
            &self.request,
            GameId::DragonTiger,
            "captured:dragon-tiger",
            Cents::ZERO,
            &TableState::Shoe {
                shoe: self.transition.quote_shoe(),
            },
        );
        if quoted != expected {
            return Err(invalid(
                self.book,
                "Dragon quote differs from the accepted shoe",
            ));
        }
        self.gross()?;
        Ok(())
    }

    pub(crate) fn check_predecessor(&self, prior: Option<&Self>) -> Result<(), DomainError> {
        if self.predecessor != prior.map(|previous| previous.seal) {
            return Err(invalid(self.book, "Dragon predecessor differs"));
        }
        if let Some(previous) = prior {
            if previous.account != self.account || previous.book >= self.book {
                return Err(invalid(self.book, "Dragon session owner or book differs"));
            }
            self.transition
                .follows(&previous.transition)
                .map_err(|_| invalid(self.book, "Dragon session fork or stale revision"))?;
        }
        Ok(())
    }

    pub(crate) fn validate_accept(
        &self,
        state: &LedgerState,
        event: &Accepted,
    ) -> Result<(), DomainError> {
        self.validate_body()?;
        let accepted = (
            state.atomic_per_chip,
            event.draw_plan.is_some() || event.baccarat_continuation.is_some(),
            invalid_extra_contract(event),
            event.table,
            event.book,
            event.account,
            event.epoch,
            event.multiplier,
            &event.quote,
        );
        let expected = (
            100,
            false,
            false,
            GameId::DragonTiger,
            self.book,
            self.account,
            self.epoch,
            self.multiplier,
            &self.quote,
        );
        if accepted != expected {
            return Err(invalid(event.book, "Dragon acceptance identity differs"));
        }
        for record in state.books.values() {
            if record.account == event.account
                && record.table == GameId::DragonTiger
                && matches!(
                    record.status,
                    BookStatus::Accepted | BookStatus::Settled { .. }
                )
            {
                return Err(invalid(
                    event.book,
                    "an unresolved Dragon right already exists",
                ));
            }
        }
        self.check_predecessor(latest(state, event.account))
    }

    pub(crate) fn validate_record(
        &self,
        unit: u64,
        book: BookId,
        record: &BookRecord,
    ) -> Result<(), DomainError> {
        self.validate_body()?;
        let terms = &self.quote.terms;
        let identity = (
            unit,
            record.draw_plan.is_some() || record.baccarat_continuation.is_some(),
            other_continuation(record),
            book,
            record.account,
            record.table,
            record.quote_id,
            record.epoch,
            record.multiplier,
        );
        let expected = (
            100,
            false,
            false,
            self.book,
            self.account,
            GameId::DragonTiger,
            self.quote.id,
            self.epoch,
            self.multiplier,
        );
        if identity != expected {
            return Err(invalid(book, "Dragon restored financial identity differs"));
        }
        let (credit_floor, credit_dust) = SubAtomic::floor_of(terms.credit)?;
        let financial = (
            record.stake,
            record.fees,
            record.max_profit,
            record.credit,
            record.raw_cost,
            record.max_contingent_stake,
            record.added_stake,
            record.credit_floor,
            record.credit_dust,
            record.contract,
            record.carry_booked,
        );
        let expected = (
            terms.stake,
            terms.fees,
            terms.max_profit,
            terms.credit,
            terms.pricing.cost(),
            Cents::ZERO,
            Cents::ZERO,
            credit_floor,
            credit_dust,
            None,
            false,
        );
        if financial != expected {
            return Err(invalid(book, "Dragon restored financial terms differ"));
        }
        self.validate_status(record)?;
        Ok(())
    }

    fn validate_status(&self, record: &BookRecord) -> Result<(), DomainError> {
        let (gross, units) = match record.status {
            BookStatus::Accepted => return Ok(()),
            BookStatus::Settled { gross, queued } => {
                self.validate_queue(record, gross, queued)?;
                (gross, record.credit)
            }
            BookStatus::Finalized { gross, units } => (gross, units),
            BookStatus::Voided { .. } => {
                return Err(invalid(
                    self.book,
                    "accepted Dragon chance cannot be voided",
                ));
            }
        };
        if (gross, units) != (self.gross()?, self.quote.terms.credit) {
            return Err(invalid(self.book, "Dragon restored settlement differs"));
        }
        Ok(())
    }

    fn validate_queue(
        &self,
        record: &BookRecord,
        gross: Cents,
        queued: Cents,
    ) -> Result<(), DomainError> {
        let profit = gross
            .checked_sub(record.principal()?)
            .ok_or(DomainError::Overflow)?
            .max(Cents::ZERO);
        if queued < Cents::ZERO || queued > profit {
            return Err(invalid(self.book, "Dragon restored queued profit differs"));
        }
        Ok(())
    }

    pub(crate) fn gross(&self) -> Result<Cents, DomainError> {
        let stakes = stakes(&self.request, self.book)?;
        let rows = settle_book(&stakes, self.transition.round())
            .map_err(|_| invalid(self.book, "invalid frozen Dragon book"))?;
        rows.into_iter().try_fold(Cents::ZERO, |sum, row| {
            sum.0
                .checked_add(row.gross)
                .map(Cents)
                .ok_or(DomainError::Overflow)
        })
    }

    pub(crate) fn request(&self) -> &QuoteRequest {
        &self.request
    }

    pub(crate) fn transition(&self) -> &PreparedContinuation {
        &self.transition
    }
}

pub(crate) fn latest(state: &LedgerState, account: AccountId) -> Option<&DragonContinuation> {
    state.books.values().rev().find_map(|record| {
        (record.account == account && record.table == GameId::DragonTiger)
            .then_some(record.dragon_continuation.as_ref())
            .flatten()
    })
}

pub(crate) fn stakes(
    request: &QuoteRequest,
    book: BookId,
) -> Result<BTreeMap<Bet, i64>, DomainError> {
    let mut stakes = BTreeMap::<Bet, i64>::new();
    for leg in &request.legs {
        let bet = Bet::ALL
            .into_iter()
            .find(|bet| family(*bet) == leg.family && leg.target == Target::None)
            .ok_or_else(|| invalid(book, "unknown frozen Dragon wager"))?;
        let amount = stakes.entry(bet).or_default();
        *amount = amount
            .checked_add(leg.stake.0)
            .ok_or(DomainError::Overflow)?;
    }
    Ok(stakes)
}

fn invalid_extra_contract(event: &Accepted) -> bool {
    event.run.is_some()
        || event.boosted_continuation.is_some()
        || event.blackjack_continuation.is_some()
}

fn other_continuation(record: &BookRecord) -> bool {
    record.run.is_some()
        || record.boosted_continuation.is_some()
        || record.blackjack_continuation.is_some()
}
