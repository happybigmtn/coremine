//! Lightning and Golden Wealth Baccarat's side of the adapter contract (ticket 20): the
//! wager-ledger family of every target, quote requests on the public unseen composition and
//! the table's `validate_book` hook.
use super::rules::{Bet, Rules, Table};
use crate::economy::{
    adapter::TargetLimits,
    admission::Wager,
    quote::{
        shoe::ShoeState,
        types::{Leg, QuoteRequest, TableState, Target},
        validate::InvalidBook,
        QuoteError,
    },
    units::Cents,
};
use std::collections::BTreeMap;

/// The wager-ledger family of a target.
#[must_use]
pub fn family(bet: Bet) -> &'static str {
    match bet {
        Bet::Player => "Player",
        Bet::Banker => "Banker",
        Bet::Tie => "Tie",
        Bet::PlayerPair => "PlayerPair",
        Bet::BankerPair => "BankerPair",
    }
}

fn bet_of(family_name: &str) -> Option<Bet> {
    Bet::ALL.into_iter().find(|bet| family(*bet) == family_name)
}

/// The table state a quote conditions on: the public unseen composition (face-down burns
/// stay unseen).
///
/// # Errors
///
/// A card outside the 52 identities, which the table never deals.
pub fn table_state(table: &Table) -> Result<TableState, QuoteError> {
    let cards = table.unseen_cards().map(|card| (card.rank, card.suit));
    let shoe = ShoeState::from_cards(cards).ok_or_else(|| {
        QuoteError::InvalidBook(InvalidBook::Rule(
            "the shoe holds a card outside the 52 identities".into(),
        ))
    })?;
    Ok(TableState::Shoe { shoe })
}

/// The book of `stakes` (target, cents) at `table` as a quote request.
///
/// # Errors
///
/// See [`table_state`].
pub fn request(table: &Table, stakes: &BTreeMap<Bet, i64>) -> Result<QuoteRequest, QuoteError> {
    Ok(QuoteRequest {
        game: table.rules.game,
        legs: stakes
            .iter()
            .map(|(bet, stake)| Leg::new(family(*bet), Target::None, Cents(*stake)))
            .collect(),
        table: table_state(table)?,
    })
}

/// One target at `table`, for its live stake limit.
///
/// # Errors
///
/// See [`table_state`].
pub fn wager(table: &Table, bet: Bet) -> Result<Wager, QuoteError> {
    Ok(Wager {
        game: table.rules.game,
        family: family(bet).into(),
        target: Target::None,
        table: table_state(table)?,
    })
}

/// The table's own settlement rules (what `settle_book` checks): whole CHIP stakes from
/// 1 CHIP, each target's maximum (Player and Banker 2,000, Tie 250, each Pair 500 CHIP),
/// every target at most once. The 20% fee is ⌊stake/5⌋, exact on a whole CHIP.
#[must_use]
pub fn rules(rules: &'static Rules) -> TargetLimits<impl Fn(&str, Target) -> Option<Cents>> {
    TargetLimits {
        game: rules.game,
        quantum: Cents(100),
        table_limit: Cents(Bet::ALL.into_iter().map(|bet| rules.max(bet)).sum()),
        limit_of: move |family_name: &str, target: Target| {
            let bet = bet_of(family_name).filter(|_| target == Target::None)?;
            Some(Cents(rules.max(bet)))
        },
    }
}
