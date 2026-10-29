//! Public coup facts and settlement are projections of the Rust rule crate (GW-02).
use craps_terminal::baccarat::rules::{deal, score, Card};
use craps_terminal::boosted_baccarat::rules::{pay, Bet, LightningCard, Round, Rules, Table};
use craps_terminal::golden_wealth_baccarat::rules::RULES;
use edge_table_server::{
    games::golden_wealth_baccarat::boosted::{
        outcome::{outcome, public},
        roster,
    },
    protocol::PublicBook,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn book() -> BTreeMap<Bet, i64> {
    Bet::ALL
        .into_iter()
        .map(|bet| (bet, RULES.max(bet)))
        .collect()
}

fn returns(book: &BTreeMap<Bet, i64>, round: &Round, rules: &Rules) -> PublicBook {
    pay(book, round, rules)
        .into_iter()
        .map(|settlement| {
            (
                roster::target_id(settlement.bet).to_owned(),
                settlement.gross,
            )
        })
        .collect()
}

fn charges(round: &Round) -> Value {
    json!(Bet::ALL
        .into_iter()
        .map(|bet| (roster::target_id(bet), round.multiplier(bet)))
        .collect::<BTreeMap<_, _>>())
}

fn arcs(round: &Round) -> Vec<Value> {
    let mut prefix = round.clone();
    prefix.hand.player.clear();
    prefix.hand.banker.clear();
    let mut expected = Vec::new();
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
            expected.push(json!({"spot": spot, "index": index, "charge": charged.multiplier, "marks": charges(&prefix)}));
        }
    }
    expected
}

/// Which Pairs the crate's own `pay` wins on a book backing both Pairs (grill Q-H6).
fn pairs(round: &Round) -> Value {
    let both = BTreeMap::from([(Bet::PlayerPair, 100), (Bet::BankerPair, 100)]);
    let won = |bet: Bet| {
        pay(&both, round, &RULES)
            .iter()
            .any(|s| s.bet == bet && s.gross > s.stake)
    };
    json!({"player": won(Bet::PlayerPair), "banker": won(Bet::BankerPair)})
}

#[test]
fn one_thousand_seeded_coups_report_only_the_crates_cards_marks_and_pay() {
    let book = book();
    let uncapped = Rules {
        profit_cap: i64::MAX,
        ..RULES
    };
    let mut arc_count = 0;
    let mut lengths = [0_usize; 3];
    for seed in 0..10 {
        let mut table = Table::new(seed, &RULES);
        for coup in 1..=100 {
            let round = table.next_round();
            let (value, paid) = outcome(&round, &book, &RULES, 7, coup);
            let expected = returns(&book, &round, &RULES);
            assert_eq!(paid, expected);
            assert_eq!(value["returns"], json!(expected));
            assert_eq!(value["shoe"], 7);
            assert_eq!(value["coup"], coup);
            assert_eq!(
                value["player"],
                json!(round
                    .hand
                    .player
                    .iter()
                    .copied()
                    .map(public)
                    .collect::<Vec<_>>())
            );
            assert_eq!(
                value["banker"],
                json!(round
                    .hand
                    .banker
                    .iter()
                    .copied()
                    .map(public)
                    .collect::<Vec<_>>())
            );
            assert_eq!(
                value["totals"],
                json!({"player": score(&round.hand.player), "banker": score(&round.hand.banker)})
            );
            assert_eq!(
                value["winner"],
                json!(format!("{:?}", round.hand.winner).to_lowercase())
            );
            assert_eq!(value["natural"], round.hand.natural);
            assert_eq!(value["charged"], json!(round.lightning.iter().map(|charged| json!({"card": public(charged.card), "charge": charged.multiplier})).collect::<Vec<_>>()));
            assert_eq!(value["charges"], charges(&round));
            assert_eq!(value["pairs"], pairs(&round), "pairs is always present");
            let expected_arcs = arcs(&round);
            assert_eq!(value["arcs"], json!(expected_arcs));
            arc_count += expected_arcs.len();
            lengths[round.hand.player.len() + round.hand.banker.len() - 4] += 1;
            if expected == returns(&book, &round, &uncapped) {
                assert!(
                    value.get("capped").is_none(),
                    "omit capped unless pay differs"
                );
            } else {
                assert_eq!(value["capped"], true);
            }
        }
    }
    assert!(arc_count > 100, "seeded sample exercises matching cards");
    assert!(
        lengths.into_iter().all(|count| count > 0),
        "four, five and six cards"
    );
}

fn constructed(player: Card, banker: [Card; 2]) -> Round {
    let hand = deal(&mut [player, banker[0], player, banker[1]].into_iter())
        .unwrap_or_else(|error| unreachable!("natural fixture: {error}"));
    let cards = [
        player,
        banker[0],
        Card { rank: 1, suit: 0 },
        Card { rank: 2, suit: 0 },
        Card { rank: 3, suit: 0 },
    ];
    Round {
        hand,
        lightning: cards
            .into_iter()
            .map(|card| LightningCard {
                card,
                multiplier: 8,
            })
            .collect(),
    }
}

#[test]
fn the_same_identity_twice_strikes_twice_and_prefix_marks_include_only_turned_cards() {
    let round = constructed(
        Card { rank: 4, suit: 0 },
        [Card { rank: 3, suit: 1 }, Card { rank: 3, suit: 2 }],
    );
    RULES
        .validate_round(&round)
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let (value, _) = outcome(&round, &book(), &RULES, 1, 1);
    assert_eq!(value["charges"]["player"], 64);
    assert_eq!(value["charges"]["player_pair"], 64);
    assert_eq!(value["arcs"], json!(arcs(&round)));
    assert_eq!(value["arcs"][0]["marks"]["player"], 8);
    assert_eq!(value["arcs"][0]["marks"]["banker"], 1);
    assert_eq!(value["arcs"][1]["marks"]["player"], 64);
    assert_eq!(value["arcs"][2]["marks"]["banker"], 8);
    assert_eq!(value["arcs"][2]["marks"]["tie"], 512);
}

#[test]
fn a_cap_binding_coup_is_flagged_only_when_the_committed_book_was_capped() {
    let round = constructed(Card { rank: 9, suit: 0 }, [Card { rank: 9, suit: 1 }; 2]);
    RULES
        .validate_round(&round)
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let (value, paid) = outcome(&round, &book(), &RULES, 1, 1);
    let uncapped = Rules {
        profit_cap: i64::MAX,
        ..RULES
    };
    assert_ne!(paid, returns(&book(), &round, &uncapped));
    assert_eq!(value["capped"], true);
    assert_eq!(paid, returns(&book(), &round, &RULES));

    let pushes = BTreeMap::from([(Bet::Player, 100), (Bet::Banker, 100)]);
    let (value, paid) = outcome(&round, &pushes, &RULES, 1, 2);
    assert_eq!(paid, returns(&pushes, &round, &uncapped));
    assert!(
        value.get("capped").is_none(),
        "large unbacked marks do not bind the book's cap"
    );

    let (empty, paid) = outcome(&round, &BTreeMap::new(), &RULES, 1, 3);
    assert!(paid.is_empty());
    assert!(empty.get("capped").is_none());
}

#[test]
fn public_cards_preserve_every_rank_and_the_crates_suit_order() {
    for suit in 0..4 {
        for rank in 1..=13 {
            let card = Card { rank, suit };
            let face = public(card);
            let printed = card.label();
            let rank_label = match rank {
                1 => "A".to_owned(),
                11 => "J".to_owned(),
                12 => "Q".to_owned(),
                13 => "K".to_owned(),
                other => other.to_string(),
            };
            assert!(printed.starts_with(&rank_label));
            assert_eq!(json!(face)["rank"], rank_label);
            assert_eq!(json!(face)["suit"], ["S", "H", "D", "C"][usize::from(suit)]);
        }
    }
}

/// The guide's pair coup (grill Q-H6): Player 4S 4H (8) loses to Banker 4D 5C (9) with 4S marked
/// x2. The Player Pair wins on the losing hand, whatever the book backs; every arc carries every
/// target's running mark.
#[test]
fn a_pair_on_the_losing_hand_is_reported_won_and_every_arc_carries_its_marks() {
    let c = |rank, suit| Card { rank, suit };
    let assay = |card, multiplier| LightningCard { card, multiplier };
    let round = Round {
        hand: deal(&mut [c(4, 0), c(4, 2), c(4, 1), c(5, 3)].into_iter())
            .unwrap_or_else(|error| unreachable!("pair coup: {error}")),
        lightning: vec![
            assay(c(4, 0), 2),
            assay(c(13, 3), 2),
            assay(c(7, 2), 3),
            assay(c(9, 1), 5),
            assay(c(12, 0), 8),
        ],
    };
    RULES
        .validate_round(&round)
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    for book in [
        BTreeMap::new(),
        BTreeMap::from([(Bet::Player, 1_000)]),
        BTreeMap::from([(Bet::Player, 1_000), (Bet::PlayerPair, 1_000)]),
    ] {
        let (value, _) = outcome(&round, &book, &RULES, 1, 1);
        assert_eq!(value["winner"], "banker");
        assert_eq!(value["pairs"], json!({"player": true, "banker": false}));
        assert_eq!(
            value["arcs"],
            json!([{"spot": "player", "index": 0, "charge": 2, "marks": {
                "player": 2, "banker": 1, "tie": 2, "player_pair": 2, "banker_pair": 1}}])
        );
    }
}
