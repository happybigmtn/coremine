//! What each stage of a hand shows (BJ ADR 0002, grill Q98-Q100, Q239, G2, G13): the cards
//! in the crate's draw order with the hole card face down, the public game state, and the
//! outcome. Everything is read from the crate's table after the crate moved it; nothing here
//! decides a rule. The game state never holds the hole card or anything computed from it.
//!
//! The steps leave here unstamped (every offset 0): [`super::cadence::stamp`] times the
//! finished stage once its shoe steps are in place (BJ-08).
use super::{
    offers::{reason, HandIds},
    roster,
    statistics::{self, Family},
};
use crate::{cards::CardFamily, cards::PublicCard, protocol::PublicBook, seat::Step};
use craps_terminal::blackjack::{
    economy::contingent,
    rules::{score, Bet, Card, Decision, Hand, Money, Phase, Settlement, Table},
};
use serde_json::{json, Value};

/// Blackjack's crate numbers its suits clubs first (seam S3, `blackjack_cards.rs`).
pub const FAMILY: CardFamily = CardFamily::CLUBS_DIAMONDS_HEARTS_SPADES;

/// A crate card as the protocol carries it; the crate deals only ranks 1..=13 and suits
/// 0..4, so the fallback (an ace of clubs) is unreachable from a dealt card.
#[must_use]
pub fn public(card: Card) -> PublicCard {
    FAMILY
        .card(card.rank, card.suit)
        .or_else(|| FAMILY.card(1, 0))
        .unwrap_or_else(|| unreachable!("the ace of clubs is a card"))
}

fn dealt(spot: String, index: usize, card: Option<Card>) -> Step {
    Step::Dealt {
        spot,
        index: u32::try_from(index).unwrap_or(u32::MAX),
        card: card.map(public),
        offset_ms: 0,
    }
}

/// The deal's cards in the crate's two-pass order (`Table::deal`): each spot's first card,
/// the dealer's up card, each spot's second card, the dealer's hole card face down.
#[must_use]
pub fn deal(table: &Table, ids: &HandIds) -> Vec<Step> {
    let mut steps = Vec::new();
    for pass in 0..2 {
        for (seat, model) in table.seats.iter().enumerate() {
            if let (Some(hand), Some(id)) = (model.hands.first(), ids.target(seat, 0)) {
                steps.push(dealt(id, pass, hand.cards.get(pass).copied()));
            }
        }
        let card = (pass == 0).then(|| table.dealer.first().copied()).flatten();
        steps.push(dealt("dealer".into(), pass, card));
    }
    steps
}

/// The card a hit or a double drew: the last card of the hand at (`seat`, `hand`).
#[must_use]
pub fn drawn(table: &Table, ids: &HandIds, (seat, hand): (usize, usize)) -> Vec<Step> {
    let Some(model) = table.seats.get(seat).and_then(|s| s.hands.get(hand)) else {
        return Vec::new();
    };
    let (Some(id), Some(card)) = (ids.target(seat, hand), model.cards.last()) else {
        return Vec::new();
    };
    vec![dealt(id, model.cards.len() - 1, Some(*card))]
}

/// A split's cards (grill Q239's fallback): the moved card as the new hand's first, then the
/// parent's draw at its second place, then the new hand's draw. The fold replaces by index.
#[must_use]
pub fn split(table: &Table, ids: &HandIds, (seat, hand): (usize, usize)) -> Vec<Step> {
    let hands = table
        .seats
        .get(seat)
        .map(|s| s.hands.as_slice())
        .unwrap_or_default();
    let (Some(parent), Some(new)) = (hands.get(hand), hands.get(hand + 1)) else {
        return Vec::new();
    };
    let (Some(parent_id), Some(new_id)) = (ids.target(seat, hand), ids.target(seat, hand + 1))
    else {
        return Vec::new();
    };
    vec![
        dealt(new_id.clone(), 0, new.cards.first().copied()),
        dealt(parent_id, 1, parent.cards.get(1).copied()),
        dealt(new_id, 1, new.cards.get(1).copied()),
    ]
}

/// The dealer's completion as the table now holds it: the hole card turned, then each card
/// the dealer drew.
#[must_use]
pub fn dealer(table: &Table) -> Vec<Step> {
    let mut steps = Vec::new();
    if let Some(hole) = table.dealer.get(1) {
        steps.push(Step::Turned {
            spot: "dealer".into(),
            index: 1,
            card: public(*hole),
            offset_ms: 0,
        });
    }
    for (index, card) in table.dealer.iter().enumerate().skip(2) {
        steps.push(dealt("dealer".into(), index, Some(*card)));
    }
    steps
}

fn status(hand: &Hand) -> &'static str {
    let (total, _) = score(&hand.cards);
    if total > 21 {
        "bust"
    } else if total == 21 && hand.cards.len() == 2 && !hand.from_split {
        "natural"
    } else if total == 21 {
        "21"
    } else if hand.stood {
        "stood"
    } else {
        "playing"
    }
}

/// The figures to print for `cards` (grill Q4, G10): both totals while a soft hand is live
/// (`[7, 17]`, an ace up card `[1, 11]`), otherwise the one total `score()` gives. The
/// browser formats these; it never adds or subtracts an ace's ten.
#[must_use]
pub fn printed(cards: &[Card], live: bool) -> Vec<u8> {
    let (total, soft) = score(cards);
    if soft && live && total < 21 {
        vec![total - 10, total]
    } else {
        vec![total]
    }
}

fn totals(cards: &[Card], live: bool) -> serde_json::Map<String, Value> {
    let (total, soft) = score(cards);
    let mut fields = serde_json::Map::new();
    fields.insert("total".into(), json!(total));
    fields.insert("soft".into(), json!(soft));
    fields.insert("totals".into(), json!(printed(cards, live)));
    fields
}

/// The table's stage word (G13: `dealer` only once the hole card is turned, which the caller
/// guarantees by emitting the dealer's game state after `turned`).
fn stage_word(phase: Phase) -> &'static str {
    match phase {
        Phase::Betting | Phase::Opening => "betting",
        Phase::Insurance => "insurance",
        Phase::Player => "player",
        Phase::Dealer => "dealer",
        Phase::Settled => "settled",
    }
}

/// The side bet a settlement is for, if it is one (the crate labels them with `Bet::name`).
fn side_of(result: &Settlement) -> Option<Bet> {
    [Bet::PerfectPairs, Bet::TwentyOneThree]
        .into_iter()
        .find(|bet| result.hand.is_none() && result.label == bet.name())
}

/// The category ID of a side result (the statistics' words), `None` for a miss.
fn category(bet: Bet, result: &Settlement) -> Option<&'static str> {
    let family = match bet {
        Bet::PerfectPairs => Family::Pairs,
        _ => Family::Trio,
    };
    (result.gross > 0 && result.stake > 0)
        .then(|| statistics::category(family, result.gross / result.stake - 1))
        .flatten()
}

/// A side result as the game state and the outcome show it.
fn side_line(bet: Bet, result: &Settlement) -> Value {
    json!({
        "target": roster::target_id(result.seat, bet),
        "stake": result.stake,
        "category": category(bet, result),
        "result": if result.gross > 0 { "WIN" } else { "LOSS" },
        "gross": result.gross,
    })
}

/// How the game state reads the table.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// The hole card is still face down: the dealer shows the up card alone.
    pub hole_down: bool,
    /// The round's results, captured before the crate's `settle` zeroes the stakes (G2):
    /// the settled stage, its stakes read from them.
    pub settled: Option<&'a [Settlement]>,
    /// The shoe's number, from 1.
    pub shoe: u32,
}

/// The public game state (grill Q99, G2, G10, G13): per spot its hands in play order (ID,
/// stake, doubled, from split, totals and the printed figures, status), its side stakes from
/// the committed `book` with their results once public, and its insurance; the turn; the
/// stage; the dealer's public total, the up card's alone while the hole card is down; the
/// shoe's number; the cut card's reserve (`null`: the crate deals its shoe to the end).
#[must_use]
pub fn game_state(table: &Table, ids: &HandIds, book: &PublicBook, view: View<'_>) -> Value {
    let settled = view.settled;
    let hand_stake = |seat: usize, index: usize, live: Money| {
        settled.map_or(live, |results| {
            results
                .iter()
                .find(|r| r.seat == seat && r.hand == Some(index))
                .map_or(0, |r| r.stake)
        })
    };
    let spots: Vec<Value> = table
        .seats
        .iter()
        .enumerate()
        .filter(|(_, model)| !model.hands.is_empty())
        .map(|(seat, model)| {
            let main = book
                .get(&roster::target_id(seat, Bet::Main))
                .copied()
                .unwrap_or(0);
            let hands: Vec<Value> = model
                .hands
                .iter()
                .enumerate()
                .map(|(index, hand)| {
                    let status = status(hand);
                    let live = status == "playing" && settled.is_none();
                    let mut fields = totals(&hand.cards, live);
                    let stake = hand_stake(seat, index, hand.stake);
                    fields.insert("id".into(), json!(ids.target(seat, index)));
                    fields.insert("index".into(), json!(index));
                    fields.insert("stood".into(), json!(hand.stood));
                    fields.insert("stake".into(), json!(stake));
                    // A double doubles a two-card hand's stake, the spot's Main (a split
                    // hand stakes the Main too), and ends the hand, so it never splits.
                    fields.insert("doubled".into(), json!(main > 0 && stake == main * 2));
                    fields.insert("from_split".into(), json!(hand.from_split));
                    fields.insert("status".into(), json!(status));
                    Value::Object(fields)
                })
                .collect();
            let side = |bet| {
                book.get(&roster::target_id(seat, bet))
                    .copied()
                    .unwrap_or(0)
            };
            let sides: Vec<Value> = table
                .settlements
                .iter()
                .filter(|result| result.seat == seat)
                .filter_map(|result| side_of(result).map(|bet| side_line(bet, result)))
                .collect();
            let insurance = settled.map_or(model.insurance, |results| {
                results
                    .iter()
                    .filter(|r| r.seat == seat && r.hand.is_none() && side_of(r).is_none())
                    .map(|r| r.stake)
                    .sum()
            });
            json!({
                "spot": roster::spot(seat),
                "hands": hands,
                "perfect_pairs": side(Bet::PerfectPairs),
                "twenty_one_three": side(Bet::TwentyOneThree),
                "sides": sides,
                "insurance": insurance,
            })
        })
        .collect();
    let dealer = if view.hole_down {
        totals(&table.dealer[..table.dealer.len().min(1)], true)
    } else {
        totals(&table.dealer, false)
    };
    let mut state = json!({
        "stage": if settled.is_some() { "settled" } else { stage_word(table.phase) },
        "turn": table.turn.and_then(|(seat, hand)| ids.target(seat, hand)),
        "spots": spots,
        "dealer": dealer,
        "shoe": view.shoe,
        "cut_reserve": null,
    });
    if let Some(fields) = state.as_object_mut() {
        if table.phase == Phase::Insurance && settled.is_none() {
            fields.insert("insurance".into(), insurance_question(table));
        }
        if settled.is_none() {
            fields.insert("unavailable".into(), unavailable(table, ids));
        }
    }
    state
}

/// The decisions of the stage the crate refuses now, each with its reason (grill Q102's
/// fallback: the seam's offers carry only a funding reason): double and split on the hand
/// in turn, insurance at the question.
fn unavailable(table: &Table, ids: &HandIds) -> Value {
    let (decisions, target): (&[(Decision, &str)], Option<String>) = match table.phase {
        Phase::Player => (
            &[(Decision::Double, "double"), (Decision::Split, "split")],
            table.turn.and_then(|(seat, hand)| ids.target(seat, hand)),
        ),
        Phase::Insurance => (&[(Decision::Insure, "insurance")], None),
        _ => (&[], None),
    };
    decisions
        .iter()
        .filter_map(|&(decision, action)| {
            let why = reason(table, decision, None)?;
            let mut line = json!({ "action": action, "reason": why });
            if let (Some(fields), Some(target)) = (line.as_object_mut(), target.as_ref()) {
                fields.insert("target".into(), json!(target));
            }
            Some(line)
        })
        .collect()
}

/// An amount in atomic hundredths as the table prints it: `0.25`, `1,500.00`.
#[must_use]
pub fn money(amount: Money) -> String {
    let sign = if amount < 0 { "-" } else { "" };
    let amount = amount.unsigned_abs();
    let whole = (amount / 100).to_string();
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{sign}{grouped}.{:02}", amount % 100)
}

/// "spot 1", "spots 1 and 3", "spots 1, 3 and 5".
fn spots_words(spots: &[usize]) -> String {
    let numbers: Vec<String> = spots.iter().map(|seat| (seat + 1).to_string()).collect();
    match numbers.as_slice() {
        [one] => format!("spot {one}"),
        [rest @ .., last] => format!("spots {} and {last}", rest.join(", ")),
        [] => String::new(),
    }
}

/// The insurance question explained (grill Q30, Q40): the spots it insures and its whole
/// stake (the crate's `contingent`), and, when the player holds a natural, what insuring it
/// means.
fn insurance_question(table: &Table) -> Value {
    let spots: Vec<usize> = table
        .seats
        .iter()
        .enumerate()
        .filter(|(_, seat)| !seat.hands.is_empty())
        .map(|(seat, _)| seat)
        .collect();
    let stake = contingent(table, Decision::Insure).map_or(0, |(stake, _)| stake);
    let natural = table
        .seats
        .iter()
        .flat_map(|seat| &seat.hands)
        .any(|hand| status(hand) == "natural");
    let words = spots_words(&spots);
    let line = format!("Insures {words}: +{}", money(stake));
    json!({
        "spots": spots.iter().map(|seat| roster::spot(*seat)).collect::<Vec<_>>(),
        "stake": stake,
        "line": line,
        "natural": natural
            .then_some("A natural that takes insurance is paid 1:1 whatever the dealer has"),
    })
}

/// The wire word of a hand's result: the crate's own label for a hand (grill Q25 maps it by
/// kind; the statistics read these words).
fn result_word(label: &str) -> &'static str {
    match label {
        "BLACKJACK" => "BLACKJACK",
        "WIN" => "WIN",
        "PUSH" => "PUSH",
        "BUST" => "BUST",
        _ => "LOSS",
    }
}

/// A card's ASCII label, as `Card::parse` reads it (`AS`, `10H`, `KD`).
fn ascii(card: Card) -> String {
    let rank = match card.rank {
        1 => "A".to_owned(),
        11 => "J".to_owned(),
        12 => "Q".to_owned(),
        13 => "K".to_owned(),
        n => n.to_string(),
    };
    let suit = ["C", "D", "H", "S"]
        .get(usize::from(card.suit))
        .unwrap_or(&"C");
    format!("{rank}{suit}")
}

/// The settled round's public outcome (grill Q107, the statistics' `PublicRound`) and each
/// target's gross return (Q108): a Main returns its hands' gross plus its spot's insurance;
/// a side bet its own.
#[must_use]
pub fn outcome(
    table: &Table,
    ids: &HandIds,
    book: &PublicBook,
    results: &[Settlement],
) -> (Value, PublicBook) {
    let mut returns = PublicBook::new();
    let mut hands = Vec::new();
    let mut sides = Vec::new();
    let mut insurance = Vec::new();
    for result in results {
        let side = side_of(result);
        *returns
            .entry(roster::target_id(result.seat, side.unwrap_or(Bet::Main)))
            .or_default() += result.gross;
        if let Some(bet) = side {
            sides.push(side_line(bet, result));
            continue;
        }
        let Some(index) = result.hand else {
            insurance.push(json!({
                "spot": roster::spot(result.seat),
                "result": if result.gross > 0 { "WIN" } else { "LOSS" },
                "stake": result.stake,
                "gross": result.gross,
            }));
            continue;
        };
        let main = book
            .get(&roster::target_id(result.seat, Bet::Main))
            .copied()
            .unwrap_or(0);
        let hand = table
            .seats
            .get(result.seat)
            .and_then(|s| s.hands.get(index));
        hands.push(json!({
            "id": ids.target(result.seat, index),
            "result": result_word(&result.label),
            "total": hand.map_or(0, |h| score(&h.cards).0),
            "stake": result.stake,
            "gross": result.gross,
            "doubled": main > 0 && result.stake == main * 2,
            "from_split": hand.is_some_and(|h| h.from_split),
        }));
    }
    returns.retain(|_, gross| *gross != 0);
    let gross: Money = results.iter().map(|r| r.gross).sum();
    let staked: Money = results.iter().map(|r| r.stake).sum();
    let (total, _) = score(&table.dealer);
    let outcome = json!({
        "dealer": {
            "cards": table.dealer.iter().map(|card| ascii(*card)).collect::<Vec<_>>(),
            "total": total,
            "natural": total == 21 && table.dealer.len() == 2,
            "bust": total > 21,
        },
        "hands": hands,
        "sides": sides,
        "insurance": insurance,
        "gross": gross,
        "net": gross - staked,
        "round": table.round,
    });
    (outcome, returns)
}
