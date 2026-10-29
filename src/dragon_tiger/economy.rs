//! Dragon Tiger's side of the adapter contract (ticket 19): the wager-ledger family of every
//! target, the remaining-shoe quote request and the table's `validate_book` hook.
use super::rules::{Bet, STAKE_QUANTUM};
use crate::economy::{
    adapter::TargetLimits,
    quote::{
        shoe::ShoeState,
        types::{GameId, Leg, QuoteRequest, TableState, Target},
    },
    units::Cents,
};

/// The wager-ledger family of a target (every Dragon Tiger target has no instance).
#[must_use]
pub fn family(bet: Bet) -> &'static str {
    match bet {
        Bet::Dragon => "Dragon",
        Bet::Tiger => "Tiger",
        Bet::Tie => "Tie",
        Bet::SuitedTie => "SuitedTie",
    }
}

/// The book `stakes` as a quote request on the remaining shoe `shoe`. A mixed main and tie
/// book is one request: its legs share the same two cards.
pub fn request<'a>(
    stakes: impl IntoIterator<Item = (&'a Bet, &'a i64)>,
    shoe: ShoeState,
) -> QuoteRequest {
    QuoteRequest {
        game: GameId::DragonTiger,
        legs: stakes
            .into_iter()
            .map(|(bet, stake)| Leg::new(family(*bet), Target::None, Cents(*stake)))
            .collect(),
        table: TableState::Shoe { shoe },
    }
}

/// The table's own settlement rules: the $0.50 step and minimum and each target's maximum.
/// The table has no maximum over the whole book beyond the sum of its target maxima.
#[must_use]
pub fn rules() -> TargetLimits<impl Fn(&str, Target) -> Option<Cents>> {
    TargetLimits {
        game: GameId::DragonTiger,
        quantum: Cents(STAKE_QUANTUM),
        table_limit: Cents(Bet::ALL.into_iter().map(Bet::max).sum()),
        limit_of: |name: &str, target: Target| {
            Bet::ALL
                .into_iter()
                .find(|bet| family(*bet) == name && target == Target::None)
                .map(|bet| Cents(bet.max()))
        },
    }
}
