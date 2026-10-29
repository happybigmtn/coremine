//! Versioned local boosted Baccarat chance, committed with the funded acceptance.
//!
//! This is a local demonstration contract. The hash binds the private shoe to the
//! financial record; it does not establish external randomness or encrypted custody.
use crate::{
    boosted_baccarat::{
        economy::family,
        rules::{
            continuation::{PreparedContinuation, Variant},
            settle_book, Bet,
        },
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

const PROTOCOL: &str = "edge-local-boosted_baccarat-continuation-v1";

fn invalid(book: BookId, detail: &'static str) -> DomainError {
    DomainError::NativeDraw { book, detail }
}

pub(crate) fn producer_hashes() -> [Digest; 6] {
    let sources: [&[u8]; 6] = [
        include_bytes!("../../Cargo.lock"),
        include_bytes!("../boosted_baccarat/rules.rs"),
        include_bytes!("../boosted_baccarat/rules/continuation.rs"),
        include_bytes!("../boosted_baccarat/economy.rs"),
        include_bytes!("../lightning_baccarat/rules.rs"),
        include_bytes!("../golden_wealth_baccarat/rules.rs"),
    ];
    sources.map(Digest::of_bytes)
}

fn source_identity(book: BookId) -> Result<Digest, DomainError> {
    Digest::of_json(&(PROTOCOL, producer_hashes()))
        .map_err(|_| invalid(book, "Boosted source identity"))
}

/// The exact local deal and shoe transition, never a fresh independent draw plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoostedContinuation {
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

impl BoostedContinuation {
    pub(crate) fn bind(
        event: &Accepted,
        transition: PreparedContinuation,
        prior: Option<&Self>,
    ) -> Result<Self, DomainError> {
        let request = bound_request(&event.quote, &transition, event.book)?;
        let mut value = Self {
            schema: 1,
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
            PROTOCOL,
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
        .map_err(|_| invalid(self.book, "invalid Boosted encoding"))
    }

    fn validate_identity(&self) -> Result<(), DomainError> {
        if self.schema != 1
            || self.source != source_identity(self.book)?
            || (self.atomic_per_chip, self.seal) != (100, self.canonical_seal()?)
        {
            return Err(invalid(self.book, "Unsupported Boosted contract"));
        }
        Ok(())
    }

    fn validate_body(&self) -> Result<(), DomainError> {
        self.validate_identity()?;
        self.transition
            .validate()
            .map_err(|_| invalid(self.book, "invalid Boosted shoe transition"))?;
        let request = bound_request(&self.quote, &self.transition, self.book)?;
        let sealed = Quote::seal(self.quote.terms.clone())
            .map_err(|_| invalid(self.book, "invalid Boosted quote seal"))?;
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
            self.transition.before().variant().game(),
            self.transition.before().variant().rules().model.id,
            Cents::ZERO,
            &TableState::Shoe {
                shoe: self.transition.quote_shoe(),
            },
        );
        if quoted != expected {
            return Err(invalid(
                self.book,
                "Boosted quote differs from the accepted shoe",
            ));
        }
        self.gross()?;
        Ok(())
    }

    pub(crate) fn check_predecessor(&self, prior: Option<&Self>) -> Result<(), DomainError> {
        if self.predecessor != prior.map(|previous| previous.seal) {
            return Err(invalid(self.book, "Boosted predecessor differs"));
        }
        if let Some(previous) = prior {
            if previous.account != self.account || previous.book >= self.book {
                return Err(invalid(self.book, "Boosted session owner or book differs"));
            }
            self.transition
                .follows(&previous.transition)
                .map_err(|_| invalid(self.book, "Boosted session fork or stale revision"))?;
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
            mixed_chance(
                event.draw_plan.is_some(),
                event.dragon_continuation.is_some(),
                event.baccarat_continuation.is_some(),
            ),
            event.run.is_some() || event.blackjack_continuation.is_some(),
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
            self.transition.before().variant().game(),
            self.book,
            self.account,
            self.epoch,
            self.multiplier,
            &self.quote,
        );
        if accepted != expected {
            return Err(invalid(event.book, "Boosted acceptance identity differs"));
        }
        for record in state.books.values() {
            if unresolved_for(record, event.account, event.table) {
                return Err(invalid(
                    event.book,
                    "an unresolved Boosted right already exists",
                ));
            }
        }
        self.check_predecessor(latest(
            state,
            event.account,
            self.transition.before().variant(),
        ))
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
            mixed_chance(
                record.draw_plan.is_some(),
                record.dragon_continuation.is_some(),
                record.baccarat_continuation.is_some(),
            ),
            record.run.is_some() || record.blackjack_continuation.is_some(),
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
            self.transition.before().variant().game(),
            self.quote.id,
            self.epoch,
            self.multiplier,
        );
        if identity != expected {
            return Err(invalid(book, "Boosted restored financial identity differs"));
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
            return Err(invalid(book, "Boosted restored financial terms differ"));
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
                    "accepted Boosted chance cannot be voided",
                ));
            }
        };
        if (gross, units) != (self.gross()?, self.quote.terms.credit) {
            return Err(invalid(self.book, "Boosted restored settlement differs"));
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
            return Err(invalid(self.book, "Boosted restored queued profit differs"));
        }
        Ok(())
    }

    pub(crate) fn gross(&self) -> Result<Cents, DomainError> {
        let stakes = stakes(&self.request, self.book)?;
        let settlements = settle_book(
            &stakes,
            self.transition.round(),
            self.transition.before().variant().rules(),
        )
        .map_err(|_| invalid(self.book, "invalid boosted settlement"))?;
        settlements
            .into_iter()
            .try_fold(Cents::ZERO, |sum, settlement| {
                sum.checked_add(Cents(settlement.gross))
                    .ok_or(DomainError::Overflow)
            })
    }

    pub(crate) fn account(&self) -> AccountId {
        self.account
    }

    pub(crate) fn request(&self) -> &QuoteRequest {
        &self.request
    }

    pub(crate) fn transition(&self) -> &PreparedContinuation {
        &self.transition
    }
}

pub(crate) fn latest(
    state: &LedgerState,
    account: AccountId,
    variant: Variant,
) -> Option<&BoostedContinuation> {
    state.books.values().rev().find_map(|record| {
        (record.account == account && record.table == variant.game())
            .then_some(record.boosted_continuation.as_ref())
            .flatten()
            .filter(|plan| plan.transition.before().variant() == variant)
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
            .ok_or_else(|| invalid(book, "unknown frozen Boosted wager"))?;
        let amount = stakes.entry(bet).or_default();
        *amount = amount
            .checked_add(leg.stake.0)
            .ok_or(DomainError::Overflow)?;
    }
    Ok(stakes)
}

fn bound_request(
    quote: &Quote,
    transition: &PreparedContinuation,
    book: BookId,
) -> Result<QuoteRequest, DomainError> {
    let request = QuoteRequest::from_terms(&quote.terms)
        .map_err(|_| invalid(book, "invalid boosted request"))?;
    if (request.game, &request.table)
        != (
            transition.before().variant().game(),
            &TableState::Shoe {
                shoe: transition.quote_shoe(),
            },
        )
    {
        return Err(invalid(book, "boosted request domain or shoe differs"));
    }
    Ok(request)
}
fn unresolved_for(record: &BookRecord, account: AccountId, game: GameId) -> bool {
    let unresolved = match record.status {
        BookStatus::Accepted | BookStatus::Settled { .. } => true,
        BookStatus::Finalized { .. } | BookStatus::Voided { .. } => false,
    };
    record.account == account && record.table == game && unresolved
}
fn mixed_chance(draw: bool, dragon: bool, baccarat: bool) -> bool {
    draw || dragon || baccarat
}
