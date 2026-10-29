//! The hand's public outcome (ADR DT-0002; spec "Public outcome"): one JSON value that
//! repeats the whole hand, so statistics, roads, receipts, the result plate and agents read
//! the outcome alone and never fold `dealt` events:
//!
//! `{shoe, hand, dragon, tiger, winner, settlement: [{target, stake, gross, kind}], total:
//! {stake, gross, net}}`.
//!
//! Every figure comes from the rule crate: the winner from `Round::outcome`, each row from
//! `settle_book` (`kind` from its `half_return` and gross), the totals as sums of those rows.
//! Cards are public cards, `{"rank": "9", "suit": "S"}`, in the shape of seam S3's
//! `PublicCard` (ADR 0004), through the shared card family (`CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS`,
//! the suit order `Card::label` prints).
use super::{
    book::Stakes,
    roads::{hand_number_refusal, Hand, Mark},
    roster::target_id,
};
use crate::{
    cards::{CardFamily, PublicCard},
    protocol::{PublicBook, Refusal},
};
use craps_terminal::baccarat::rules::Card;
use craps_terminal::dragon_tiger::rules::{settle_book, Round};
use serde_json::{json, Value};

/// The family Dragon Tiger's crate numbers its suits in.
const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;

fn invalid(reason: impl Into<String>) -> Refusal {
    Refusal::new("invalid_outcome", reason, None)
}

/// The public card of a crate card; `None` outside the deck.
fn public_card(card: Card) -> Option<Value> {
    serde_json::to_value(FAMILY.card(card.rank, card.suit)?).ok()
}

/// The crate card of a public card.
fn crate_card(value: &Value) -> Option<Card> {
    let card: PublicCard = serde_json::from_value(value.clone()).ok()?;
    Some(Card {
        rank: card.rank.number(),
        suit: FAMILY.suit_index(card.suit),
    })
}

/// The `winner` word of a mark.
fn winner(mark: Mark) -> &'static str {
    match mark {
        Mark::Dragon => "dragon",
        Mark::Tiger => "tiger",
        Mark::Tie => "tie",
        Mark::SuitedTie => "suited_tie",
    }
}

/// The public outcome of hand `hand` (from 1) of shoe `shoe`: `round` dealt against the
/// committed `book`.
///
/// # Errors
/// `invalid_outcome` for a hand numbered 0 or above 208, a card outside the deck or a stake the rules
/// would not settle (`settle_book`'s refusal).
pub fn public(shoe: u64, hand: u32, round: Round, book: &Stakes) -> Result<Value, Refusal> {
    if let Some(refusal) = hand_number_refusal(hand) {
        return Err(invalid(refusal));
    }
    let settlements = settle_book(book, round).map_err(invalid)?;
    let record = Hand {
        hand,
        shoe,
        dragon: round.dragon,
        tiger: round.tiger,
    };
    let rows: Vec<Value> = settlements
        .iter()
        .map(|row| {
            let kind = if row.half_return {
                "half_back"
            } else if row.gross > 0 {
                "win"
            } else {
                "lost"
            };
            json!({
                "target": target_id(row.bet),
                "stake": row.stake,
                "gross": row.gross,
                "kind": kind,
            })
        })
        .collect();
    let stake: i64 = settlements.iter().map(|row| row.stake).sum();
    let gross: i64 = settlements.iter().map(|row| row.gross).sum();
    let card = |card| public_card(card).ok_or_else(|| invalid("A card outside the deck"));
    Ok(json!({
        "shoe": shoe,
        "hand": hand,
        "dragon": card(round.dragon)?,
        "tiger": card(round.tiger)?,
        "winner": winner(record.mark()),
        "settlement": rows,
        "total": {"stake": stake, "gross": gross, "net": gross - stake},
    }))
}

/// The roads' record of a public outcome: its shoe, hand number and two cards. The outcome's
/// `winner` must be the one the rules give its cards; a value that disagrees is not read.
///
/// # Errors
/// Why the value is not a Dragon Tiger outcome: a missing or malformed field, a hand
/// numbered 0 or above 208, or a winner the cards do not give.
pub fn hand(value: &Value) -> Result<Hand, String> {
    let shoe = value["shoe"].as_u64().ok_or("no shoe number")?;
    let hand = value["hand"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| hand_number_refusal(*n).is_none())
        .ok_or("no hand number from 1 to 208")?;
    let dragon = crate_card(&value["dragon"]).ok_or("no Dragon card")?;
    let tiger = crate_card(&value["tiger"]).ok_or("no Tiger card")?;
    let record = Hand {
        hand,
        shoe,
        dragon,
        tiger,
    };
    if value["winner"] != winner(record.mark()) {
        return Err(format!(
            "hand {hand} of shoe {shoe}: the winner is not the cards' {}",
            winner(record.mark())
        ));
    }
    Ok(record)
}

/// Each target's gross return in a public outcome's settlement rows (`returns` of
/// `outcome_determined`).
#[must_use]
pub fn returns(outcome: &Value) -> PublicBook {
    outcome["settlement"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| Some((row["target"].as_str()?.to_owned(), row["gross"].as_i64()?)))
        .collect()
}
