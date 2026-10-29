//! A dealt coup as the protocol shows it (ADR BA-0002): every card lands face down in the
//! crate's deal order, then the cards are turned Player first; the outcome in public cards
//! with the totals the crate scores; each target's return from the crate's own settlement.
use super::{roster, shoe::public};
use crate::{protocol::PublicBook, seat::Step};
use craps_terminal::baccarat::rules::{payout, score, Bet, Card, Hand, Settlement, Winner};
use serde_json::{json, Value};

/// Placeholder pacing (seam S3; Baccarat's measured cadence replaces it): when each of the
/// first four cards lands, then when each is turned, after the Commit.
const LANDINGS_MS: [u64; 4] = [600, 1_000, 1_400, 1_800];
const TURNS_MS: [u64; 4] = [2_400, 2_800, 3_200, 3_600];
/// A third card lands at the next slot and is turned this long after it.
const THIRD_FIRST_MS: u64 = 4_200;
const THIRD_TURN_MS: u64 = 600;
const THIRD_GAP_MS: u64 = 1_200;
/// The Result after the last card is turned.
pub const RESULT_AFTER_LAST_MS: u64 = 600;

/// The placeholder cadence the table publishes, marked as such.
#[must_use]
pub fn cadence() -> Value {
    json!({
        "placeholder": true,
        "normal": {
            "landings_ms": LANDINGS_MS,
            "turns_ms": TURNS_MS,
            "third_card_ms": THIRD_FIRST_MS,
            "result_after_last_ms": RESULT_AFTER_LAST_MS,
        },
    })
}

/// A card's place: its spot and its index there.
type Place = (&'static str, u32, Card);

fn spot_cards(spot: &'static str, cards: &[Card]) -> Vec<Place> {
    cards
        .iter()
        .zip(0..)
        .map(|(card, index)| (spot, index, *card))
        .collect()
}

/// The card steps of `hand`, in the order they are revealed: the first four land face down
/// (Player, Banker, Player, Banker, the crate's deal order) and are turned Player first; each
/// third card (Player's, then Banker's) lands face down and is turned. Returns the steps and
/// the offset of the last turn.
#[must_use]
pub fn card_steps(hand: &Hand) -> (Vec<Step>, u64) {
    let player = spot_cards("player", &hand.player);
    let banker = spot_cards("banker", &hand.banker);
    let mut steps = Vec::new();
    let first: Vec<Place> = [player.first(), banker.first(), player.get(1), banker.get(1)]
        .into_iter()
        .flatten()
        .copied()
        .collect();
    for ((spot, index, _), at) in first.iter().zip(LANDINGS_MS) {
        steps.push(dealt(spot, *index, at));
    }
    let turn_order = [player.first(), player.get(1), banker.first(), banker.get(1)];
    let mut last = 0;
    for (place, at) in turn_order.into_iter().flatten().zip(TURNS_MS) {
        steps.extend(turned(place, at));
        last = at;
    }
    let mut at = THIRD_FIRST_MS;
    for place in [player.get(2), banker.get(2)].into_iter().flatten() {
        steps.push(dealt(place.0, place.1, at));
        steps.extend(turned(place, at + THIRD_TURN_MS));
        last = at + THIRD_TURN_MS;
        at += THIRD_GAP_MS;
    }
    (steps, last)
}

fn dealt(spot: &str, index: u32, offset_ms: u64) -> Step {
    Step::Dealt {
        spot: spot.into(),
        index,
        card: None,
        offset_ms,
    }
}

fn turned(place: &Place, offset_ms: u64) -> Option<Step> {
    Some(Step::Turned {
        spot: place.0.into(),
        index: place.1,
        card: public(place.2)?,
        offset_ms,
    })
}

fn cards(cards: &[Card]) -> Vec<Value> {
    cards
        .iter()
        .filter_map(|card| public(*card))
        .map(|card| json!(card))
        .collect()
}

fn wins(bet: Bet, hand: &Hand) -> bool {
    payout(bet, hand, false).0 .0 > 0
}

/// The coup's public form (ADR BA-0002): its cards; the crate's `score` of each spot and of
/// each card's prefix in turn order (the running totals); the crate's winner and natural
/// (`Hand::natural`); the pairs as the crate's own `payout` settles them. No rule is
/// re-derived here.
#[must_use]
pub fn outcome(hand: &Hand, mode: &str, shoe: u32, coup: usize) -> Value {
    let (p, b) = (&hand.player, &hand.banker);
    let turns = [("player", 0), ("player", 1), ("banker", 0), ("banker", 1)]
        .into_iter()
        .chain((p.len() > 2).then_some(("player", 2)))
        .chain((b.len() > 2).then_some(("banker", 2)));
    let running: Vec<Value> = turns
        .filter_map(|(spot, index)| {
            let of = if spot == "player" { p } else { b };
            let prefix = of.get(..=index)?;
            Some(json!({"spot": spot, "index": index, "total": score(prefix)}))
        })
        .collect();
    let winner = match hand.winner {
        Winner::Player => "player",
        Winner::Banker => "banker",
        Winner::Tie => "tie",
    };
    json!({
        "mode": mode,
        "shoe": shoe,
        "coup": coup,
        "player": cards(p),
        "banker": cards(b),
        "totals": {"player": score(p), "banker": score(b)},
        "running": running,
        "winner": winner,
        "natural": hand.natural,
        "pairs": {
            "player": wins(Bet::PlayerPair, hand),
            "banker": wins(Bet::BankerPair, hand),
        },
    })
}

/// Each staked target's gross return, read from the crate's settlement of the coup.
#[must_use]
pub fn returns(settlements: &[Settlement]) -> PublicBook {
    settlements
        .iter()
        .map(|s| (roster::target_id(s.bet).to_owned(), s.gross))
        .collect()
}
