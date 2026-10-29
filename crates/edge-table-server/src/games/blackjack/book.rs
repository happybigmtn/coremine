//! The book is the table's (BJ ADR 0004): an ordered placement list, validated by replaying
//! it through the crate's own `Table::place` on a scratch copy of the live table with the
//! identity's spendable. Every edit is a candidate list adopted only if the replay succeeds;
//! at commit the live table is staked the same way (cleared after a settled round, its
//! balance set, the list placed), exactly as the economy's continuation replays a round
//! (`rules/continuation.rs` `place_round`). Every crate refusal maps to one code.
use super::roster;
use crate::protocol::{PublicBook, Refusal};
use craps_terminal::{
    blackjack::{
        economy::Variant,
        rules::{Bet, Money, Phase, Table, CHIPS, SEATS},
    },
    economy::quote::types::{QuoteRequest, TableState},
};

/// A counted run: seat index, bet, chip denomination and count. Counts use the money
/// integer so an aggregate can be decomposed without narrowing its chip count.
pub type Placement = (usize, Bet, Money, i64);

/// Adds a run, merging only consecutive identical chips. A zero-count request remains a
/// placement so the native table still refuses its zero aggregate.
pub fn append(list: &mut Vec<Placement>, run: Placement) {
    if let Some(last) = list.last_mut() {
        if run.3 > 0 && last.3 > 0 && (last.0, last.1, last.2) == (run.0, run.1, run.2) {
            last.3 += run.3;
            return;
        }
    }
    list.push(run);
}

/// Canonical restored amounts use the table's denominations, largest first. Preserve
/// unrepresentable amounts for native validation rather than silently rounding them.
fn add_amount(list: &mut Vec<Placement>, seat: usize, bet: Bet, mut amount: Money) {
    if amount <= 0 {
        append(list, (seat, bet, amount, 1));
        return;
    }
    for chip in CHIPS.into_iter().rev() {
        let count = amount / chip;
        if count > 0 {
            append(list, (seat, bet, chip, count));
            amount %= chip;
        }
    }
    if amount > 0 {
        append(list, (seat, bet, amount, 1));
    }
}

/// The protocol's refusal of a crate placement message.
#[must_use]
pub fn refusal(message: &str, bet: Option<Bet>) -> Refusal {
    match message {
        "Minimum chip is $0.50" => Refusal::new("below_minimum", message, Some(roster::MINIMUM)),
        "Wager maximum exceeded" => Refusal::new(
            "target_limit",
            "That would pass the target's maximum",
            bet.map(Bet::maximum),
        ),
        "Insufficient demo funds" => {
            Refusal::new("insufficient_balance", "Insufficient balance", None)
        }
        "Place the hand's main wager before a side bet" => side_needs_main(),
        "Round committed; betting locked" | "Round committed" => bets_closed(),
        _ => Refusal::new("table_rule", message, None),
    }
}

#[must_use]
pub fn bets_closed() -> Refusal {
    Refusal::new(
        "bets_closed",
        "The hand is being played; wait for the result",
        None,
    )
}

#[must_use]
pub fn empty_book() -> Refusal {
    Refusal::new("empty_book", "Place a chip first", None)
}

/// The refusal of a target that is not on the roster.
#[must_use]
pub fn unknown_target(id: &str) -> Refusal {
    Refusal::new("unknown_target", format!("{id} is not on this table"), None)
}

/// `list` placed on a scratch table with `spendable`: the stakes the crate takes. The crate
/// keeps its table private (it is not `Clone`), and its placement rules read only the phase,
/// the seats' stakes and the balance, so a fresh table in betting checks a book exactly as
/// the live table made ready for it does.
///
/// # Errors
/// The crate's refusal of any placement.
pub fn scratch(spendable: Money, list: &[Placement]) -> Result<Table, Refusal> {
    let mut table = Table::new(0);
    table.balance = spendable;
    place(&mut table, list)?;
    Ok(table)
}

fn place(table: &mut Table, list: &[Placement]) -> Result<(), Refusal> {
    for &(seat, bet, chip, count) in list {
        table
            .place(seat, bet, chip * count)
            .map_err(|message| refusal(&message, Some(bet)))?;
    }
    Ok(())
}

/// Stakes the live table for a deal (ADR 0004), as the economy's continuation replays a
/// round (`place_round`): a settled round's hands cleared, the balance the identity's
/// `spendable`, the list placed. A refusal clears the stakes again (G3), which leaves the
/// table the same continuation.
///
/// # Errors
/// The crate's refusal of any placement.
pub fn stake_live(table: &mut Table, spendable: Money, list: &[Placement]) -> Result<(), Refusal> {
    // G3: the placement list is the sole book, including after a refused commit.
    if table.phase == Phase::Settled || table.active() != 0 {
        table.clear().map_err(|message| refusal(&message, None))?;
    }
    table.balance = spendable;
    let placed = place(table, list);
    if placed.is_err() {
        unstake(table);
    }
    placed
}

/// Takes a deal's stakes back off the live table after the economy refused it (G3).
pub fn unstake(table: &mut Table) {
    if table.betting() {
        let _ = table.clear();
    }
}

/// The quote request of the stakes on `staked` (a scratch table), on `live`'s unseen
/// composition: what the live table would ask with the same stakes on it.
#[must_use]
pub fn request(live: &Table, staked: &Table) -> QuoteRequest {
    on_live(live, Variant::Classic.request(staked))
}

/// `request`, built on a scratch table, conditioned on `live`'s unseen composition.
#[must_use]
pub fn on_live(live: &Table, mut request: QuoteRequest) -> QuoteRequest {
    request.table = TableState::Shoe {
        shoe: live.unseen(),
    };
    request
}

/// A side bet without its spot's Main (the crate's prerequisite), in EDGE's words.
#[must_use]
pub fn side_needs_main() -> Refusal {
    Refusal::new(
        "side_needs_main",
        "Place the spot's Main before a side bet",
        None,
    )
}

/// The list's stakes as a protocol book, keyed by target.
#[must_use]
pub fn public_book(list: &[Placement]) -> PublicBook {
    let mut book = PublicBook::new();
    for &(seat, bet, chip, count) in list {
        *book.entry(roster::target_id(seat, bet)).or_default() += chip * count;
    }
    book.retain(|_, stake| *stake != 0);
    book
}

/// A protocol book as a placement list, spot by spot with each Main before its side bets, so
/// a side bet always follows its Main. Each amount becomes table chips, largest first.
///
/// # Errors
/// A target that is not on the roster.
pub fn from_public(book: &PublicBook) -> Result<Vec<Placement>, Refusal> {
    let mut list = Vec::new();
    for id in book.keys() {
        roster::target(id).ok_or_else(|| unknown_target(id))?;
    }
    for seat in 0..SEATS {
        for bet in Bet::ALL {
            if let Some(&stake) = book.get(&roster::target_id(seat, bet)) {
                add_amount(&mut list, seat, bet, stake);
            }
        }
    }
    Ok(list)
}

/// Adds a favourite as chip runs while preserving the native refusal of its original
/// per-target aggregate additions (in particular, limit before balance on that target).
///
/// # Errors
/// An unknown target or the native refusal of the existing book or an added amount.
pub fn adding_public(
    spendable: Money,
    list: &[Placement],
    book: &PublicBook,
) -> Result<Vec<Placement>, Refusal> {
    let additions = from_public(book)?;
    let mut table = scratch(spendable, list)?;
    for seat in 0..SEATS {
        for bet in Bet::ALL {
            if let Some(&amount) = book.get(&roster::target_id(seat, bet)) {
                table
                    .place(seat, bet, amount)
                    .map_err(|message| refusal(&message, Some(bet)))?;
            }
        }
    }
    let mut next = list.to_vec();
    for run in additions {
        append(&mut next, run);
    }
    Ok(next)
}

/// The total stake of the list.
#[must_use]
pub fn total(list: &[Placement]) -> Money {
    list.iter().map(|(_, _, chip, count)| chip * count).sum()
}

/// The stake of target (`seat`, `bet`) in the list.
#[must_use]
pub fn stake(list: &[Placement], seat: usize, bet: Bet) -> Money {
    list.iter()
        .filter(|(s, b, _, _)| *s == seat && *b == bet)
        .map(|(_, _, chip, count)| chip * count)
        .sum()
}

/// The list without the latest chip on (`seat`, `bet`) (grill Q87); `None` when
/// the target holds nothing. The selected chip does not change placement history.
#[must_use]
pub fn remove(list: &[Placement], seat: usize, bet: Bet) -> Option<Vec<Placement>> {
    let at = list
        .iter()
        .rposition(|(s, b, _, _)| *s == seat && *b == bet)?;
    let mut next = list.to_vec();
    next[at].3 -= 1;
    if next[at].3 == 0 {
        next.remove(at);
        // Removing an intervening target can bring two identical runs together.
        if at > 0 && at < next.len() {
            let before = next[at - 1];
            let after = next[at];
            if (before.0, before.1, before.2) == (after.0, after.1, after.2) {
                next[at - 1].3 += after.3;
                next.remove(at);
            }
        }
    }
    Some(next)
}

/// The list doubled (grill Q83): each target's chips placed again in their original order,
/// capped at the native maximum. A capped addition uses denominations largest first.
/// Mains precede side bets, and replay checks the balance and limits.
#[must_use]
pub fn doubled(list: &[Placement]) -> Vec<Placement> {
    let mut next = list.to_vec();
    for seat in 0..SEATS {
        for bet in Bet::ALL {
            let held = stake(list, seat, bet);
            let added = held.min(bet.maximum() - held);
            if added > 0 {
                if added == held {
                    for &run in list.iter().filter(|(s, b, _, _)| *s == seat && *b == bet) {
                        append(&mut next, run);
                    }
                } else {
                    add_amount(&mut next, seat, bet, added);
                }
            }
        }
    }
    next
}
