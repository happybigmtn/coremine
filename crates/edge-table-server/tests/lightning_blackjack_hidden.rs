//! LJ-02's basic hidden-state and category checks. The adversarial 500-hand offer/hole
//! substitution campaign remains LJ-15; this does not claim its acceptance.
use craps_terminal::blackjack::{
    economy::winning_category,
    rules::{Bet, Card, Decision},
};
use edge_table_server::games::lightning_blackjack::{book, module::LeydenTable, round::jar};

fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

#[test]
fn wrapper_debug_exposes_no_shoe_offer_boost_or_chance() {
    let baseline = format!("{:?}", LeydenTable::new(0));
    for seed in 1..64 {
        assert_eq!(format!("{:?}", LeydenTable::new(seed)), baseline);
    }
    for private in [
        "Lightning",
        "Boost",
        "offer",
        "quotes",
        "shoe",
        "seed",
        "rng",
        "Card",
    ] {
        assert!(
            !baseline.contains(private),
            "private debug field {private}: {baseline}"
        );
    }
}

#[test]
fn jar_for_every_opening_pair_equals_the_actual_winning_settlement_category() {
    for first in 1..=13 {
        for second in 1..=13 {
            let (mut table, _) = book::configured(0);
            table.balance = 100_000;
            must(table.replay_cards(vec![
                Card {
                    rank: first,
                    suit: 0,
                },
                Card { rank: 10, suit: 1 },
                Card {
                    rank: second,
                    suit: 2,
                },
                Card { rank: 6, suit: 3 },
                Card { rank: 13, suit: 0 },
            ]));
            must(table.place(0, Bet::Main, 100));
            must(table.deal());
            must(table.reveal_opening());
            if table.can_decide(Decision::Stand).is_ok() {
                must(table.decide(Decision::Stand));
            }
            must(table.complete_dealer());
            let results = table
                .projected_settlements()
                .unwrap_or_else(|| unreachable!("outcome fixed"));
            // Non-naturals beat the dealer's bust; naturals finish immediately. Both use
            // real native results, avoiding a second category implementation in the test.
            assert_eq!(
                jar(&table, 0, 2),
                winning_category(&results, &table),
                "ranks {first}/{second}"
            );
        }
    }
}

#[test]
fn split_twenty_one_uses_the_native_ordinary_category() {
    let (mut table, _) = book::configured(0);
    table.balance = 100_000;
    must(
        table.replay_cards(
            ["AC", "TC", "AD", "6D", "KC", "QD", "KS"]
                .into_iter()
                .map(|text| must(Card::parse(text)))
                .collect(),
        ),
    );
    must(table.place(0, Bet::Main, 100));
    must(table.deal());
    must(table.reveal_opening());
    must(table.decide(Decision::Split));
    must(table.complete_dealer());
    let results = table
        .projected_settlements()
        .unwrap_or_else(|| unreachable!("split outcome fixed"));
    let category = winning_category(&results, &table);
    assert_eq!(category, Some(4));
    for hand in 0..2 {
        assert!(table.seats[0].hands[hand].from_split);
        assert_eq!(jar(&table, hand, 2), category);
    }
}
