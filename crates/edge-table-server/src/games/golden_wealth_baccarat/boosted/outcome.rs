//! The public coup: crate cards and scores, every target's compound charge, the charge
//! after each matching card turns (on every arc), which Pairs won, and gross returns read from the crate's settlement.
use super::roster;
use crate::{cards::PublicCard, protocol::PublicBook};
use craps_terminal::baccarat::rules::{score, Card, Winner};
use craps_terminal::boosted_baccarat::rules::{pay, Bet, Round, Rules};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The crate's suit order, as printed by `Card::label`.
pub use super::shoe::FAMILY;

/// A rule crate card in the public protocol. Only valid cards reach a dealt coup.
#[must_use]
pub fn public(card: Card) -> PublicCard {
    super::shoe::public(card).unwrap_or_else(|| unreachable!("the rule crate deals valid cards"))
}

fn charges(round: &Round) -> BTreeMap<&'static str, i64> {
    Bet::ALL
        .into_iter()
        .map(|bet| (roster::target_id(bet), round.multiplier(bet)))
        .collect()
}

/// Which Pairs won (Player, Banker), read from the crate's own `pay` on a book backing both
/// Pairs, so it holds whatever the seat backed: a Pair wins whichever hand wins (grill Q-H6).
#[must_use]
pub fn pair_wins(round: &Round, rules: &Rules) -> (bool, bool) {
    let both = BTreeMap::from([(Bet::PlayerPair, 1), (Bet::BankerPair, 1)]);
    let paid = pay(&both, round, rules);
    let won = |bet: Bet| paid.iter().any(|s| s.bet == bet && s.gross > s.stake);
    (won(Bet::PlayerPair), won(Bet::BankerPair))
}

fn pairs(round: &Round, rules: &Rules) -> Value {
    let (player, banker) = pair_wins(round, rules);
    json!({"player": player, "banker": banker})
}

/// Matching cards in turn order, including every occurrence of a repeated identity. The
/// partial round contains only cards already turned, so each target's running charge comes
/// from the same multiplier function that prices the complete round.
fn arcs(round: &Round) -> Vec<Value> {
    let mut prefix = round.clone();
    prefix.hand.player.clear();
    prefix.hand.banker.clear();
    let mut arcs = Vec::new();
    for (spot, index) in [
        ("player", 0),
        ("player", 1),
        ("banker", 0),
        ("banker", 1),
        ("player", 2),
        ("banker", 2),
    ] {
        let hand = if spot == "player" {
            &round.hand.player
        } else {
            &round.hand.banker
        };
        let Some(card) = hand.get(index) else {
            continue;
        };
        if spot == "player" {
            prefix.hand.player.push(*card);
        } else {
            prefix.hand.banker.push(*card);
        }
        if let Some(charged) = round.lightning.iter().find(|charged| charged.card == *card) {
            arcs.push(json!({
                "spot": spot,
                "index": index,
                "charge": charged.multiplier,
                "marks": charges(&prefix),
            }));
        }
    }
    arcs
}

/// The outcome and per-target gross returns for the committed book. The result carries
/// all public coup facts so receipts and statistics never reconstruct a dealt-card stream.
/// `capped` appears only when the supplied cap actually changes this book's settlement.
#[must_use]
pub fn outcome(
    round: &Round,
    book: &BTreeMap<Bet, i64>,
    rules: &Rules,
    shoe: u32,
    coup: usize,
) -> (Value, PublicBook) {
    let paid = pay(book, round, rules);
    let uncapped = Rules {
        profit_cap: i64::MAX,
        ..*rules
    };
    let capped = paid != pay(book, round, &uncapped);
    let returns: PublicBook = paid
        .iter()
        .map(|settlement| {
            (
                roster::target_id(settlement.bet).to_owned(),
                settlement.gross,
            )
        })
        .collect();
    let cards = |cards: &[Card]| cards.iter().copied().map(public).collect::<Vec<_>>();
    let winner = match round.hand.winner {
        Winner::Player => "player",
        Winner::Banker => "banker",
        Winner::Tie => "tie",
    };
    let charged: Vec<Value> = round
        .lightning
        .iter()
        .map(|charged| json!({"card": public(charged.card), "charge": charged.multiplier}))
        .collect();
    let mut value = json!({
        "shoe": shoe,
        "coup": coup,
        "player": cards(&round.hand.player),
        "banker": cards(&round.hand.banker),
        "totals": {"player": score(&round.hand.player), "banker": score(&round.hand.banker)},
        "winner": winner,
        "natural": round.hand.natural,
        "pairs": pairs(round, rules),
        "charged": charged,
        "arcs": arcs(round),
        "charges": charges(round),
        "returns": returns,
    });
    if capped {
        value["capped"] = json!(true);
    }
    (value, returns)
}
