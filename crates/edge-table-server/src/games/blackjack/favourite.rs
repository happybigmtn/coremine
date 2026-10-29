//! What a Blackjack favourite shows (BJ-18; grill Q218, ADR 0001): the fewest of the table's
//! chips that make up its book and the targets it covers, in roster order, as displayed words.
//! The module's `describe_book` delegates here; the favourites store and drawer are shared.
use crate::{
    favourites::BookFacts,
    protocol::{PublicBook, Refusal},
};
use craps_terminal::blackjack::rules::{CHIPS, SEATS};

/// The three targets at a spot, in roster order, with their displayed suffix.
const FAMILIES: [(&str, &str); 3] = [
    ("main", ""),
    ("perfect-pairs", " PAIRS"),
    ("21-plus-3", " TRIO"),
];

/// The roster: `(target ID, displayed words)` for every target, in roster order.
fn roster() -> impl Iterator<Item = (String, String)> {
    (1..=SEATS).flat_map(|spot| {
        FAMILIES
            .iter()
            .map(move |(id, word)| (format!("hand-{spot}.{id}"), format!("Spot {spot}{word}")))
    })
}

/// The fewest chips that make up `stake`, largest first; a remainder under the smallest chip
/// counts one more.
fn chips(stake: i64) -> u32 {
    let (count, left) = CHIPS
        .iter()
        .rev()
        .fold((0_i64, stake.max(0)), |(count, left), chip| {
            (count + left / chip, left % chip)
        });
    u32::try_from(count + i64::from(left > 0)).unwrap_or(u32::MAX)
}

/// The favourite's facts for `book`.
///
/// # Errors
/// `unknown_target` for an ID that is not one of the fifteen roster targets, naming it.
pub fn facts(book: &PublicBook) -> Result<BookFacts, Refusal> {
    if let Some(unknown) = book
        .keys()
        .find(|id| !roster().any(|(target, _)| target == **id))
    {
        return Err(Refusal::new(
            "unknown_target",
            format!("{unknown} is not a target at this table"),
            None,
        ));
    }
    let numbers = roster()
        .filter(|(target, _)| book.get(target).is_some_and(|stake| *stake > 0))
        .map(|(_, words)| words)
        .collect();
    Ok(BookFacts {
        chips: book.values().map(|stake| chips(*stake)).sum(),
        numbers,
    })
}
