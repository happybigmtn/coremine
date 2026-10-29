//! Baccarat's coup as the protocol shows it (seam S3; ADR BA-0002), over coups the rule crate
//! deals from seeded tables: the card steps in the crate's deal order and the turn order,
//! paced without going back; the outcome's cards and totals; returns summing to the crate's
//! gross; and the shoe view across a whole shoe and its reshuffle.
use craps_terminal::{
    baccarat::rules::{payout, score, Bet, Card, Hand, Table, RESHUFFLE_BELOW},
    economy::quote::shoe::ShoeState,
};
use edge_table_server::{
    cards::PublicCard,
    games::baccarat::{coup, shoe},
    seat::Step,
};
use serde_json::json;

fn public(card: Card) -> PublicCard {
    shoe::public(card).unwrap_or_else(|| unreachable!("{card:?} is a card"))
}

/// A card step as `(kind, spot, index, card, offset)`.
type Row = (&'static str, String, u32, Option<PublicCard>, u64);

/// The card steps of `hand` and the last turn's offset.
fn plan(hand: &Hand) -> (Vec<Row>, u64) {
    let (steps, last) = coup::card_steps(hand);
    let rows = steps
        .into_iter()
        .map(|step| match step {
            Step::Dealt {
                spot,
                index,
                card,
                offset_ms,
            } => ("dealt", spot, index, card, offset_ms),
            Step::Turned {
                spot,
                index,
                card,
                offset_ms,
            } => ("turned", spot, index, Some(card), offset_ms),
            other => unreachable!("not a card step: {other:?}"),
        })
        .collect();
    (rows, last)
}

/// Deals `coups` coups from a table seeded `seed`, readying each as the module does.
fn coups(seed: u64, count: usize) -> Vec<(Table, Hand)> {
    let mut table = Table::new(seed);
    (0..count)
        .map(|_| {
            let coup = table
                .prepare_coup()
                .unwrap_or_else(|e| unreachable!("prepare: {e}"));
            let hand = table.deal_coup(coup);
            (table.clone(), hand)
        })
        .collect()
}

#[test]
fn every_card_lands_face_down_in_deal_order_and_is_turned_once_player_first() {
    let mut thirds = [0_usize; 3];
    for seed in 0..20 {
        for (_, hand) in coups(seed, 60) {
            let (rows, last) = plan(&hand);
            let cards = hand.player.len() + hand.banker.len();
            thirds[cards - 4] += 1;
            let dealt: Vec<(String, u32)> = rows
                .iter()
                .filter(|row| row.0 == "dealt")
                .map(|row| (row.1.clone(), row.2))
                .collect();
            let mut expected = vec![
                ("player".to_owned(), 0),
                ("banker".to_owned(), 0),
                ("player".to_owned(), 1),
                ("banker".to_owned(), 1),
            ];
            if hand.player.len() == 3 {
                expected.push(("player".to_owned(), 2));
            }
            if hand.banker.len() == 3 {
                expected.push(("banker".to_owned(), 2));
            }
            assert_eq!(dealt, expected, "deal order: {hand:?}");
            assert!(
                rows.iter()
                    .filter(|row| row.0 == "dealt")
                    .all(|row| row.3.is_none()),
                "face down"
            );
            let turned: Vec<(String, u32, Option<PublicCard>)> = rows
                .iter()
                .filter(|row| row.0 == "turned")
                .map(|row| (row.1.clone(), row.2, row.3))
                .collect();
            let mut expected_turns = vec![
                ("player".to_owned(), 0, Some(public(hand.player[0]))),
                ("player".to_owned(), 1, Some(public(hand.player[1]))),
                ("banker".to_owned(), 0, Some(public(hand.banker[0]))),
                ("banker".to_owned(), 1, Some(public(hand.banker[1]))),
            ];
            if let Some(card) = hand.player.get(2) {
                expected_turns.push(("player".to_owned(), 2, Some(public(*card))));
            }
            if let Some(card) = hand.banker.get(2) {
                expected_turns.push(("banker".to_owned(), 2, Some(public(*card))));
            }
            assert_eq!(turned, expected_turns, "turn order: {hand:?}");
            // A third card is turned before the next third card lands.
            let offsets: Vec<u64> = rows.iter().map(|row| row.4).collect();
            assert!(offsets.windows(2).all(|w| w[0] <= w[1]), "{offsets:?}");
            assert_eq!(offsets.last().copied(), Some(last));
            if hand.natural {
                assert_eq!(cards, 4, "a natural stands: {hand:?}");
            }
        }
    }
    assert!(
        thirds.iter().all(|n| *n > 0),
        "4, 5 and 6 card coups: {thirds:?}"
    );
}

#[test]
fn the_outcome_shows_the_hand_the_crates_natural_and_returns() {
    for seed in 100..110 {
        let mut table = Table::new(seed);
        for _ in 0..50 {
            for (bet, stake) in [
                (Bet::Player, 100),
                (Bet::Tie, 100),
                (Bet::Banker, 200),
                (Bet::PerfectPair, 50),
                (Bet::PlayerBonus, 100),
            ] {
                table
                    .place(bet, stake)
                    .unwrap_or_else(|e| unreachable!("{bet:?}: {e}"));
            }
            table
                .submit()
                .unwrap_or_else(|e| unreachable!("submit: {e}"));
            let coup_cards = table
                .prepare_coup()
                .unwrap_or_else(|e| unreachable!("prepare: {e}"));
            let hand = table.deal_coup(coup_cards);
            let gross = table.gross(&hand);
            table.settle(hand.clone());
            let outcome = coup::outcome(&hand, "commission", 3, table.round_number);
            let cards =
                |of: &[Card]| -> Vec<PublicCard> { of.iter().map(|c| public(*c)).collect() };
            assert_eq!(outcome["player"], json!(cards(&hand.player)));
            assert_eq!(outcome["banker"], json!(cards(&hand.banker)));
            assert_eq!(
                outcome["totals"],
                json!({"player": score(&hand.player), "banker": score(&hand.banker)})
            );
            assert_eq!(outcome["shoe"], 3);
            assert_eq!(outcome["coup"], table.round_number);
            // Only what the crate reads: its scores, winner, natural and pair settlements.
            let running = outcome["running"].as_array().cloned().unwrap_or_default();
            assert_eq!(running.len(), hand.player.len() + hand.banker.len());
            for entry in &running {
                let of = if entry["spot"] == "player" {
                    &hand.player
                } else {
                    &hand.banker
                };
                let index = usize::try_from(entry["index"].as_u64().unwrap_or(9)).unwrap_or(9);
                assert_eq!(entry["total"], score(&of[..=index]), "{entry}");
            }
            assert_eq!(outcome["natural"], hand.natural);
            let mut keys: Vec<&str> = outcome
                .as_object()
                .map(|map| map.keys().map(String::as_str).collect())
                .unwrap_or_default();
            keys.sort_unstable();
            assert_eq!(
                keys,
                [
                    "banker", "coup", "mode", "natural", "pairs", "player", "running", "shoe",
                    "totals", "winner"
                ],
                "no restated figure"
            );
            assert_eq!(
                outcome["pairs"],
                json!({
                    "player": payout(Bet::PlayerPair, &hand, false).0 .0 > 0,
                    "banker": payout(Bet::BankerPair, &hand, false).0 .0 > 0,
                })
            );
            let returns = coup::returns(&table.settlements);
            assert_eq!(returns.values().sum::<i64>(), gross, "Σ returns = gross");
            assert_eq!(returns.len(), 5);
        }
    }
}

#[test]
fn the_shoe_view_follows_the_shoe_through_its_reshuffle() {
    let mut table = Table::new(7);
    let fresh = shoe::view(&table, 1);
    assert_eq!(fresh.dealt, 0);
    assert_eq!(fresh.remaining + fresh.burned, 416);
    assert!((2..=11).contains(&fresh.burned), "{}", fresh.burned);
    assert_eq!(fresh.burn_card, None);
    assert!(!fresh.cut_reached);
    assert_eq!(
        shoe::FAMILY.shoe_state(&fresh.unseen),
        Some(ShoeState::fresh(8)),
        "the burns stay unseen"
    );
    let mut seen = ShoeState::fresh(8);
    let mut number = 1;
    let mut reshuffled = false;
    for _ in 0..200 {
        let before = shoe::view(&table, number);
        let reshuffles = table.shoe_remaining < RESHUFFLE_BELOW;
        assert_eq!(before.cut_reached, reshuffles);
        let coup_cards = table
            .prepare_coup()
            .unwrap_or_else(|e| unreachable!("prepare: {e}"));
        if reshuffles {
            number += 1;
            reshuffled = true;
            seen = ShoeState::fresh(8);
            let new = shoe::view(&table, number);
            assert_eq!(new.dealt, 0);
            assert_eq!(new.shoe, before.shoe + 1);
            assert_eq!(shoe::FAMILY.shoe_state(&new.unseen), Some(seen));
        }
        let burned = shoe::view(&table, number).burned;
        let hand = table.deal_coup(coup_cards);
        for card in hand.player.iter().chain(&hand.banker) {
            seen = seen
                .seen(card.rank, card.suit)
                .unwrap_or_else(|| unreachable!("an unseen card"));
        }
        let after = shoe::view(&table, number);
        assert_eq!(after.burned, burned, "a coup burns nothing");
        assert_eq!(
            shoe::FAMILY.shoe_state(&after.unseen),
            Some(seen),
            "unseen = fresh − every face-up card"
        );
        assert_eq!(after.remaining + after.burned + after.dealt, 416);
    }
    assert!(reshuffled, "200 coups pass a cut card");
}
