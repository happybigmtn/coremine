//! LB-12: the table notes' figures, so the browser's notes page holds no rule number. The
//! seam's `TableInfo` has no game-specific field (CR-LB6), so the slot serves them inside its
//! own `game_state` (ADR LB-0001, amended): every `game_state` this table publishes carries the
//! same `notes` object beside `charged` and `late_shoe`, so the snapshot's game state always has
//! them, between coups and during one.
//!
//! Each figure is read from the rule crate, not restated: the limits, fee, profit cap and
//! selection model from `Rules`; what a winning target returns from the crate's own `pay` on a
//! constructed winning round; each scope's largest compound charge from the crate's own
//! `Round::multiplier`. No Tie maximum is served: the rules set none and neither the code nor
//! ECONOMY names one (guide-copy.md, decision 2), so the notes state none.
use super::{
    refusals::{LATE_SHOE_CARDS, PAIR_SHARE_DIVISOR, STAKE_QUANTUM},
    roster::{target_id, words},
    shoe::DECKS,
    Game,
};
use crate::game::Availability;
use craps_terminal::baccarat::rules::{Card, Hand, Winner};
use craps_terminal::boosted_baccarat::rules::{pay, Bet, LightningCard, Round};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The most cards one hand holds: two, and at most one third card (the crate's
/// `Round::validate` admits 2..=3 per side).
const HAND_MOST: u8 = 3;

/// Which dealt cards can charge `bet`, in the words' key the browser maps to its sentence.
fn scope(bet: Bet) -> &'static str {
    match bet {
        Bet::Player | Bet::Banker => "hand",
        Bet::Tie => "both_hands",
        Bet::PlayerPair | Bet::BankerPair => "first_two",
    }
}

const fn card(rank: u8, suit: u8) -> Card {
    Card { rank, suit }
}

fn round(player: Vec<Card>, banker: Vec<Card>, winner: Winner, lit: &[(Card, u16)]) -> Round {
    Round {
        hand: Hand {
            player,
            banker,
            winner,
            natural: false,
        },
        lightning: lit
            .iter()
            .map(|&(card, multiplier)| LightningCard { card, multiplier })
            .collect(),
    }
}

/// A round `bet` wins, with `charge` on exactly one card of its scope.
fn winning(bet: Bet, charge: u16) -> Round {
    let winner = match bet {
        Bet::Banker | Bet::BankerPair => Winner::Banker,
        Bet::Tie => Winner::Tie,
        Bet::Player | Bet::PlayerPair => Winner::Player,
    };
    // Pairs share a rank in different suits; the main hands do not pair.
    let (player, banker) = match bet {
        Bet::PlayerPair | Bet::BankerPair => {
            (vec![card(7, 0), card(7, 3)], vec![card(7, 1), card(7, 2)])
        }
        _ => (vec![card(2, 0), card(3, 0)], vec![card(4, 1), card(5, 1)]),
    };
    let lit = match bet {
        Bet::Banker | Bet::BankerPair => banker[0],
        _ => player[0],
    };
    let charges = if charge > 1 {
        vec![(lit, charge)]
    } else {
        Vec::new()
    };
    round(player, banker, winner, &charges)
}

/// What a winning `bet` of one stake quantum returns: its returned stake and its profit at a
/// charge of 1, from the crate's `pay` (a charge of 2 doubles the profit alone).
fn returns(game: &Game, bet: Bet) -> (i64, i64) {
    let book = BTreeMap::from([(bet, STAKE_QUANTUM)]);
    let gross = |charge| pay(&book, &winning(bet, charge), game.rules)[0].gross;
    let (plain, charged) = (gross(1), gross(2));
    let profit = charged - plain;
    (plain - profit, profit)
}

/// The largest compound charge `bet`'s scope can reach, or `None` for Tie (unverified).
fn max_charge(game: &Game, bet: Bet) -> Option<i64> {
    let top = game
        .rules
        .model
        .multiplier_weights
        .iter()
        .filter(|&&(_, weight)| weight > 0)
        .map(|&(charge, _)| charge)
        .max()?;
    let hand = |suit| {
        (1..=HAND_MOST)
            .map(|rank| card(rank, suit))
            .collect::<Vec<_>>()
    };
    let round = match bet {
        Bet::Tie => return None,
        // Every card of the hand charged at the top charge.
        Bet::Player | Bet::Banker => {
            let side = if bet == Bet::Player { hand(0) } else { hand(1) };
            let lit: Vec<_> = side.iter().map(|&c| (c, top)).collect();
            let (player, banker) = if bet == Bet::Player {
                (side, hand(1))
            } else {
                (hand(0), side)
            };
            round(player, banker, Winner::Tie, &lit)
        }
        // A Pair of two copies of one charged card: the shoe holds several of each.
        Bet::PlayerPair | Bet::BankerPair => {
            let twin = card(7, 0);
            let pair = vec![twin, twin];
            let (player, banker) = if bet == Bet::PlayerPair {
                (pair, hand(1))
            } else {
                (hand(1), pair)
            };
            round(player, banker, Winner::Tie, &[(twin, top)])
        }
    };
    Some(round.multiplier(bet))
}

/// The `notes` object every `game_state` of `game`'s table carries.
#[must_use]
pub fn served(game: &'static Game) -> Value {
    let rules = game.rules;
    let targets: Vec<Value> = Bet::ALL
        .into_iter()
        .map(|bet| {
            let (principal, profit) = returns(game, bet);
            json!({
                "id": target_id(bet),
                "name": words(game, bet).map_or(bet.name(), |w| w.name),
                "limit": rules.max(bet),
                "principal": principal,
                "profit": profit,
                "scope": scope(bet),
                "max_charge": max_charge(game, bet),
            })
        })
        .collect();
    let weights = |pairs: Vec<(u64, u32)>| -> Value {
        Value::Array(pairs.into_iter().map(|(v, w)| json!([v, w])).collect())
    };
    json!({
        "fee_divisor": rules.fee_divisor,
        "stake_quantum": STAKE_QUANTUM,
        "shoe_decks": DECKS,
        "profit_cap": rules.profit_cap,
        "late_shoe": {"cards": LATE_SHOE_CARDS, "pair_share_divisor": PAIR_SHARE_DIVISOR},
        "selection": {
            "model": rules.model.id,
            "counts": weights(rules.model.count_weights.iter().map(|&(c, w)| (c as u64, w)).collect()),
            "charges": weights(rules.model.multiplier_weights.iter().map(|&(m, w)| (u64::from(m), w)).collect()),
        },
        "runs": Availability::runs(game.id).reason,
        "targets": targets,
    })
}
