//! Dream Catcher's side of the adapter contract (tickets 18 and 23): the wager-ledger
//! instance of each number and the table's `validate_book` hook.
use super::rules::{Bet, STAKE_QUANTUM};
use crate::economy::{
    adapter::TargetLimits,
    quote::types::{GameId, Leg, QuoteRequest, TableState, Target},
    units::Cents,
};
use std::collections::BTreeMap;

/// The wager-ledger family of a number.
#[must_use]
pub fn family(bet: Bet) -> &'static str {
    match bet {
        Bet::One => "One",
        Bet::Two => "Two",
        Bet::Five => "Five",
        Bet::Ten => "Ten",
        Bet::Twenty => "Twenty",
        Bet::Forty => "Forty",
    }
}

/// The book of `stakes` (number, cents) as a quote request.
#[must_use]
pub fn request(stakes: &BTreeMap<Bet, i64>) -> QuoteRequest {
    QuoteRequest {
        game: GameId::DreamCatcher,
        legs: stakes
            .iter()
            .map(|(bet, stake)| Leg::new(family(*bet), Target::None, Cents(*stake)))
            .collect(),
        table: TableState::Stateless,
    }
}

/// The table's own settlement rules: the $0.10 step and minimum and each number's maximum.
/// The table has no maximum of its own, so the whole-book maximum is every number's
/// maximum together, which no valid book exceeds.
#[must_use]
pub fn rules() -> TargetLimits<impl Fn(&str, Target) -> Option<Cents>> {
    TargetLimits {
        game: GameId::DreamCatcher,
        quantum: Cents(STAKE_QUANTUM),
        table_limit: Cents(Bet::ALL.iter().map(|bet| bet.limit()).sum()),
        limit_of: |name: &str, target: Target| {
            Bet::ALL
                .into_iter()
                .find(|bet| target == Target::None && family(*bet) == name)
                .map(|bet| Cents(bet.limit()))
        },
    }
}
