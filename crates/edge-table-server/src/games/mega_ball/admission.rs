//! Admission of a would-be book (grill Q29–Q34, F21, F22): a purchase or a reprice is
//! checked in one order and refused with the first rule that binds:
//!
//! 1. the table's rules, `bundle_rules().validate_book` on the would-be book (card count, one
//!    price, an offered price, then the round stake), in the crate's own words;
//! 2. the balance;
//! 3. the house: the seat wallet's `preview` then `preflight`, as the terminal's
//!    `quote_ui::candidate_refusal`, in the economy's words.
//!
//! Nothing here reserves or journals: `preview` and `preflight` only read.
//!
//! Every quote request the slot builds comes from [`request`], which refuses a count above
//! `MAX_CARDS` before the economy allocates one leg per card (MB-28).
use super::book::stake;
use crate::{protocol::Refusal, seat::TableSeat};
use craps_terminal::{
    economy::{
        adapter::refusal_reason,
        admission::Verdict,
        journal::events::RefusalReason,
        quote::{
            types::QuoteRequest,
            validate::{InvalidBook, ValidateBook},
            QuoteError,
        },
        units::LOCAL_CURRENCY_SYMBOL,
    },
    mega_ball::{
        economy,
        rules::{round_stake_limit_message, MAX_CARDS, MAX_ROUND_STAKE},
    },
    presentation::restate_amounts,
};

/// The rule name and text of the card limit.
pub const CARD_LIMIT: &str = "card_limit";
/// The rule name of the round stake limit (the economy's A7).
pub const ROUND_STAKE: &str = "table_limit";
/// The house's shared balance refusal (American Roulette's book model says the same).
pub const BALANCE: &str = "insufficient_balance";
pub const BALANCE_TEXT: &str = "Insufficient balance";

/// Who answers step 3.
pub enum House {
    /// The seat's wallet: the economy's own admission on the local ledger.
    Seat,
    /// A server-built fixture (books the ledger cannot admit yet, CR-MB1): the answer the
    /// fixture gives for `(cards, price)`.
    Fixture(Box<dyn Fn(usize, i64) -> Result<(), Refusal>>),
}

/// The round stake limit's refusal, restated in the table's unit (`unit_symbol`) as the
/// terminal does.
fn round_stake(unit_symbol: &str) -> Refusal {
    Refusal::new(
        ROUND_STAKE,
        restate_amounts(&round_stake_limit_message()).replace(LOCAL_CURRENCY_SYMBOL, unit_symbol),
        Some(MAX_ROUND_STAKE),
    )
}

/// The slot's one constructor of a quote request: `cards` cards at `price`, or, above the rule
/// crate's `MAX_CARDS`, the card limit in the crate's own words, read from its validator on a
/// book one card over the limit, so no request larger than that is ever built (MB-28).
///
/// # Errors
/// `card_limit` when `cards` exceeds `MAX_CARDS`.
pub fn request(cards: usize, price: i64) -> Result<QuoteRequest, Refusal> {
    let built = economy::request(cards.min(MAX_CARDS + 1), price);
    if cards <= MAX_CARDS {
        return Ok(built);
    }
    let text = match economy::bundle_rules().validate_book(&built) {
        Err(InvalidBook::Rule(text)) => text,
        other => format!("a round holds at most {MAX_CARDS} cards ({other:?})"),
    };
    Err(Refusal::new(CARD_LIMIT, text, None))
}

/// The request for `cards` cards at `price` when the table's rules admit that book (card
/// count, an offered price, the round stake), else `None`: the only books a bundle quote asks
/// the ledger about, so no book the ledger's validator rejects reaches it (codex-3c00698b).
#[must_use]
pub fn table_request(cards: usize, price: i64) -> Option<QuoteRequest> {
    let built = request(cards, price).ok()?;
    economy::bundle_rules()
        .validate_book(&built)
        .is_ok()
        .then_some(built)
}

/// Step 1: the table's rules on `cards` cards at `price`.
///
/// # Errors
/// The card limit, then the first rule `validate_book` returns.
pub fn table_rules(cards: usize, price: i64, unit_symbol: &str) -> Result<(), Refusal> {
    match economy::bundle_rules().validate_book(&request(cards, price)?) {
        Ok(()) => Ok(()),
        Err(InvalidBook::AboveTableMaximum { .. }) => Err(round_stake(unit_symbol)),
        Err(InvalidBook::PriceNotOffered { price, .. }) => Err(Refusal::new(
            "chip_unavailable",
            format!("{} is not a card price at this table", price.0),
            None,
        )),
        Err(InvalidBook::Rule(text)) if cards == 0 => Err(Refusal::new("stake_step", text, None)),
        Err(other) => Err(Refusal::new("invalid_book", other.to_string(), None)),
    }
}

/// Step 2: whether `spendable` covers `cards` cards at `price`.
///
/// # Errors
/// The balance refusal.
pub fn balance(cards: usize, price: i64, spendable: i64) -> Result<(), Refusal> {
    if stake(cards, price) > spendable {
        return Err(Refusal::new(BALANCE, BALANCE_TEXT, None));
    }
    Ok(())
}

/// The economy's words for a refusal of `cards` cards at `price`: the rule's name, and, at
/// A6 for a book whose shared cap can bind, the law it lacks (`economy::refusal_text`),
/// without the terminal's status-line framing.
#[must_use]
pub fn refusal_words(reason: RefusalReason, cards: usize, price: i64) -> String {
    let name = refusal_reason(reason);
    if economy::refusal_text(reason, cards, price).contains(economy::SHARED_CAP_GAP) {
        format!("{name}: {}", economy::SHARED_CAP_GAP)
    } else {
        name.into()
    }
}

fn invalid(error: &QuoteError, unit_symbol: &str) -> Refusal {
    match error {
        QuoteError::InvalidBook(InvalidBook::AboveTableMaximum { .. }) => round_stake(unit_symbol),
        _ => Refusal::new("invalid_book", error.to_string(), None),
    }
}

/// Step 3 through the seat: the wallet's `preview` then `preflight` under `bundle_rules`, at
/// the command's economic time.
///
/// # Errors
/// The economy's refusal (A1–A6), or an economy error.
pub fn seat_house(
    seat: &TableSeat,
    cards: usize,
    price: i64,
    unit_symbol: &str,
) -> Result<(), Refusal> {
    let wallet = seat.wallet();
    // The house judges at the command's economic time: the boundaries the clock has passed
    // are caught up first, as the listing probe does, so an expired hour's A2 refuses
    // nothing (codex-791bcae3 finding 2).
    wallet
        .tick()
        .map_err(|error| Refusal::new("economy_error", format!("Economy error: {error}"), None))?;
    let request = request(cards, price)?;
    let rules = economy::bundle_rules();
    let quote = wallet
        .preview(&request, &rules)
        .map_err(|e| invalid(&e, unit_symbol))?;
    match wallet
        .preflight(&quote, &rules)
        .map_err(|error| Refusal::new("economy_error", format!("Economy error: {error}"), None))?
    {
        Verdict::Accept(_) => Ok(()),
        Verdict::Refuse { reason, live_limit } => Err(Refusal::new(
            &crate::seat::rule_name(reason),
            refusal_words(reason, cards, price),
            live_limit.map(|cents| cents.0),
        )),
    }
}

/// What the table still lets the book take at `price`, in the table unit's atomic units, and
/// the rule of whichever binds first: the card limit, the round stake limit, the balance.
#[must_use]
pub fn room(held: usize, price: i64, spendable: i64) -> (i64, &'static str) {
    let total = stake(held, price);
    [
        (stake(MAX_CARDS.saturating_sub(held), price), CARD_LIMIT),
        (MAX_ROUND_STAKE - total, ROUND_STAKE),
        (spendable - total, BALANCE),
    ]
    .into_iter()
    .min_by_key(|(room, _)| *room)
    .map_or((0, CARD_LIMIT), |(room, rule)| (room.max(0), rule))
}
