//! `XXXtreme` Lightning Roulette's side of the adapter contract (ticket 18): the
//! wager-ledger instance of every roster target and the table's `validate_book` hook.
use super::rules::{Bet, STAKE_QUANTUM, TABLE_LIMIT};
use crate::economy::{
    adapter::TargetLimits,
    quote::types::{Atom, GameId, Leg, QuoteRequest, TableState, Target},
    units::Cents,
};

/// The wager-ledger family and instance of a roster target.
#[must_use]
pub fn wager(bet: Bet) -> (&'static str, Target) {
    match bet {
        Bet::Straight(n) => ("Straight", Target::number(n.into())),
        Bet::Split([a, b]) => (
            "Split",
            Target::Pair(Atom::Number(a.into()), Atom::Number(b.into())),
        ),
        Bet::Street(n) => ("Street", Target::number(n.into())),
        Bet::ZeroTrio(n) => ("ZeroTrio", Target::number(n.into())),
        Bet::Corner(n) => ("Corner", Target::number(n.into())),
        Bet::ZeroFour => ("ZeroFour", Target::None),
        Bet::Line(n) => ("Line", Target::number(n.into())),
        Bet::Column(n) => ("Column", Target::number(n.into())),
        Bet::Dozen(n) => ("Dozen", Target::number(n.into())),
        Bet::Red => ("Red", Target::None),
        Bet::Black => ("Black", Target::None),
        Bet::Even => ("Even", Target::None),
        Bet::Odd => ("Odd", Target::None),
        Bet::Low => ("Low", Target::None),
        Bet::High => ("High", Target::None),
    }
}

/// The book of `stakes` (target, cents) as a quote request.
pub fn request<'a>(stakes: impl IntoIterator<Item = (&'a Bet, &'a i64)>) -> QuoteRequest {
    QuoteRequest {
        game: GameId::XxxtremeLightningRoulette,
        legs: stakes
            .into_iter()
            .map(|(bet, stake)| {
                let (family, target) = wager(*bet);
                Leg::new(family, target, Cents(*stake))
            })
            .collect(),
        table: TableState::Stateless,
    }
}

/// The table's own settlement rules: the $0.10 step and minimum, each target's maximum and
/// the table maximum.
#[must_use]
pub fn rules() -> TargetLimits<impl Fn(&str, Target) -> Option<Cents>> {
    TargetLimits {
        game: GameId::XxxtremeLightningRoulette,
        quantum: Cents(STAKE_QUANTUM),
        table_limit: Cents(TABLE_LIMIT),
        limit_of: |family: &str, target: Target| {
            Bet::roster()
                .into_iter()
                .find(|bet| wager(*bet) == (family, target))
                .map(|bet| Cents(bet.limit()))
        },
    }
}
