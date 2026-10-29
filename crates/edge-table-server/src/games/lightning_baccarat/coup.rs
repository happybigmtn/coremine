//! The coup's public shape (ADR LB-0001): the charged cards as `game_state` after the
//! commit, the cards in seam S3's convention for this family of tables (each lands face down
//! in the crate's deal order, Player, Banker, Player, Banker, then is turned Player first; a
//! third card lands and is turned), and one outcome that repeats the whole coup, with each
//! target's return from the crate's own `pay`. Nothing here decides a rule: the hand, the
//! charges and the money are the crate's; this file only writes them as public facts.
//!
//! The offsets are the session rate's cadence ([`super::cadence`]: the measured Normal or EDGE's
//! Turbo), for the coup's shape.
use super::{
    cadence::{Cadence, Shape, Timeline},
    roster::target_id,
    shoe::public,
};
use crate::{protocol::PublicBook, seat::Step};
use craps_terminal::baccarat::rules::{score, Card, Hand, Winner};
use craps_terminal::boosted_baccarat::rules::{pay, Bet, Round, Rules};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Where the coup is at its table: the shoe's number from 1 and the coup's number in it
/// from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub shoe: u32,
    pub coup: u32,
}

fn card(card: Card) -> Value {
    public(card).map_or(Value::Null, |card| json!(card))
}

/// The charged cards and their charges, as public cards.
#[must_use]
pub fn charged(round: &Round) -> Value {
    Value::Array(
        round
            .lightning
            .iter()
            .map(|lit| json!({ "card": card(lit.card), "charge": lit.multiplier }))
            .collect(),
    )
}

/// `game_state.state`: the charged cards (empty during betting), the late-shoe flag and the
/// table notes' figures ([`super::notes`]), the same on every state.
#[must_use]
pub fn state(charged: &Value, late_shoe: bool, notes: &Value) -> Value {
    json!({ "charged": charged, "late_shoe": late_shoe, "notes": notes })
}

fn winner(winner: Winner) -> &'static str {
    match winner {
        Winner::Player => "player",
        Winner::Banker => "banker",
        Winner::Tie => "tie",
    }
}

/// A card's place at the table: its spot, its index there and the card.
type Spot = (&'static str, u32, Card);

fn spot_cards(spot: &'static str, cards: &[Card]) -> Vec<Spot> {
    cards
        .iter()
        .zip(0..)
        .map(|(card, index)| (spot, index, *card))
        .collect()
}

/// The coup's cards in the crate's deal order (`deal`: Player, Banker, Player, Banker, then
/// Player's third and Banker's third when drawn).
#[must_use]
pub fn deal_order(hand: &Hand) -> Vec<(&'static str, u32, Card)> {
    let player = spot_cards("player", &hand.player);
    let banker = spot_cards("banker", &hand.banker);
    [
        player.first(),
        banker.first(),
        player.get(1),
        banker.get(1),
        player.get(2),
        banker.get(2),
    ]
    .into_iter()
    .flatten()
    .copied()
    .collect()
}

/// What of `round` its timing reads: the charged-card count and which dealt cards match.
#[must_use]
pub fn shape(round: &Round) -> Shape {
    let lit = |card: &Card| round.lightning.iter().any(|lit| lit.card == *card);
    let hand = &round.hand;
    let first_four = [
        hand.player.first(),
        hand.player.get(1),
        hand.banker.first(),
        hand.banker.get(1),
    ];
    Shape {
        charged: round.lightning.len(),
        first_four_match: first_four.into_iter().flatten().any(lit),
        thirds: [hand.player.get(2), hand.banker.get(2)]
            .into_iter()
            .flatten()
            .map(lit)
            .collect(),
    }
}

/// The card steps of `hand` in the order they are revealed, at `timeline`'s beats: the four
/// land P1, B1, P2, B2 and turn P1, P2, B1, B2; each third card lands, then turns.
#[must_use]
pub fn card_steps(hand: &Hand, timeline: &Timeline) -> Vec<Step> {
    let player = spot_cards("player", &hand.player);
    let banker = spot_cards("banker", &hand.banker);
    let dealt = |(spot, index, _): &Spot, offset_ms: u64| Step::Dealt {
        spot: (*spot).into(),
        index: *index,
        card: None,
        offset_ms,
    };
    let turned = |(spot, index, face): &Spot, offset_ms: u64| {
        public(*face).map(|card| Step::Turned {
            spot: (*spot).into(),
            index: *index,
            card,
            offset_ms,
        })
    };
    let mut steps = Vec::new();
    let first = [player.first(), banker.first(), player.get(1), banker.get(1)];
    for (place, at) in first.into_iter().flatten().zip(timeline.landings) {
        steps.push(dealt(place, at));
    }
    let turns = [player.first(), player.get(1), banker.first(), banker.get(1)];
    for (place, at) in turns.into_iter().flatten().zip(timeline.turns) {
        steps.extend(turned(place, at));
    }
    let thirds = [player.get(2), banker.get(2)].into_iter().flatten();
    for (place, (lands, turns)) in thirds.zip(&timeline.thirds) {
        steps.push(dealt(place, *lands));
        steps.extend(turned(place, *turns));
    }
    steps
}

/// The outcome of `round` at `place` (ADR LB-0001): both hands in public cards, the totals,
/// the running totals after each turn, the winner, whether it was a natural, the charged cards, the arcs (each dealt card a
/// charged card matches, with its charge) and every target's compound charge, winning or
/// not.
#[must_use]
pub fn outcome(round: &Round, place: Place) -> Value {
    let hand = &round.hand;
    let cards = |cards: &[Card]| -> Vec<Value> { cards.iter().copied().map(card).collect() };
    let arcs: Vec<Value> = deal_order(hand)
        .into_iter()
        .filter_map(|(spot, index, dealt)| {
            let lit = round.lightning.iter().find(|lit| lit.card == dealt)?;
            Some(json!({ "spot": spot, "index": index, "charge": lit.multiplier }))
        })
        .collect();
    // After each turn, in turn order (P1, P2, B1, B2, then each third card), the crate's
    // score of the cards that spot has turned so far: a hand's total can show before its
    // third card (seam S3's convention for this family).
    let running: Vec<Value> = [("player", 0), ("player", 1), ("banker", 0), ("banker", 1)]
        .into_iter()
        .chain((hand.player.len() > 2).then_some(("player", 2)))
        .chain((hand.banker.len() > 2).then_some(("banker", 2)))
        .filter_map(|(spot, index)| {
            let of = if spot == "player" {
                &hand.player
            } else {
                &hand.banker
            };
            let prefix = of.get(..=index)?;
            Some(json!({ "spot": spot, "index": index, "total": score(prefix) }))
        })
        .collect();
    let charges = charges_of(round);
    json!({
        "shoe": place.shoe,
        "coup": place.coup,
        "player": cards(&hand.player),
        "banker": cards(&hand.banker),
        "totals": { "player": score(&hand.player), "banker": score(&hand.banker) },
        "running": running,
        "winner": winner(hand.winner),
        "natural": hand.natural,
        "charged": charged(round),
        "arcs": arcs,
        "charges": charges,
        "compound": compound(round),
    })
}

/// Every target's compound charge on `round`, the crate's `Round::multiplier`.
fn charges_of(round: &Round) -> Map<String, Value> {
    Bet::ALL
        .into_iter()
        .map(|bet| (target_id(bet), json!(round.multiplier(bet))))
        .collect()
}

/// The compound charges as the arcs land (spec story 32; Codex ca58a537): one snapshot per
/// compound beat, in order. The `opening` beat follows the fourth turn when one of the first
/// four cards matches; each matching third card is a `third` beat at its turn. A snapshot is
/// the crate's own multiplier over the cards turned by then; the last is `charges`.
fn compound(round: &Round) -> Vec<Value> {
    let hand = &round.hand;
    let matches = |card: &Card| round.lightning.iter().any(|lit| lit.card == *card);
    let upto = |player: usize, banker: usize| Round {
        hand: Hand {
            player: hand.player.iter().take(player).copied().collect(),
            banker: hand.banker.iter().take(banker).copied().collect(),
            ..hand.clone()
        },
        lightning: round.lightning.clone(),
    };
    let mut snapshots = Vec::new();
    let opening = hand.player.iter().take(2).chain(hand.banker.iter().take(2));
    if opening.clone().any(matches) {
        snapshots.push(json!({ "beat": "opening", "charges": charges_of(&upto(2, 2)) }));
    }
    if hand.player.get(2).is_some_and(matches) {
        snapshots.push(json!({
            "beat": "third", "spot": "player", "index": 2,
            "charges": charges_of(&upto(3, 2)),
        }));
    }
    if hand.banker.get(2).is_some_and(matches) {
        snapshots.push(json!({
            "beat": "third", "spot": "banker", "index": 2,
            "charges": charges_of(&upto(3, 3)),
        }));
    }
    snapshots
}

/// Each target's gross return on `round`, from the crate's `pay`.
#[must_use]
pub fn returns(book: &BTreeMap<Bet, i64>, round: &Round, rules: &Rules) -> PublicBook {
    pay(book, round, rules)
        .into_iter()
        .map(|settlement| (target_id(settlement.bet), settlement.gross))
        .collect()
}

/// The reveal of a drawn coup between `accepted` and `settled`: the charged cards (with the
/// late-shoe flag the coup was dealt under), the cards, then the outcome, at `cadence`'s beats
/// for the coup's shape. Returns the steps and the timeline.
#[must_use]
pub fn reveal(
    book: &BTreeMap<Bet, i64>,
    round: &Round,
    rules: &Rules,
    place: Place,
    late_shoe: bool,
    cadence: &Cadence,
    notes: &Value,
) -> (Vec<Step>, Timeline) {
    let timeline = cadence.timeline(&shape(round));
    let mut steps = vec![Step::GameState {
        state: state(&charged(round), late_shoe, notes),
        offset_ms: Some(timeline.charged),
    }];
    steps.extend(card_steps(&round.hand, &timeline));
    steps.push(Step::Outcome {
        outcome: outcome(round, place),
        returns: returns(book, round, rules),
        offset_ms: timeline.result,
    });
    (steps, timeline)
}

/// The step at collection that clears the charges, `after_ms` after the commit.
#[must_use]
pub fn collected(late_shoe: bool, after_ms: u64, notes: &Value) -> Step {
    Step::GameState {
        state: state(&Value::Array(Vec::new()), late_shoe, notes),
        offset_ms: Some(after_ms),
    }
}
