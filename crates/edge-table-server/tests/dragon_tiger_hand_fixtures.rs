//! DT-20: the public hands the browser's plan, felt and sound tests read
//! (`web/src/games/dragon-tiger/fixtures/hands.ts`), produced by the slot's own public-outcome
//! producer over legal books (every stake a multiple of 50 atomic units, at least 50), so no
//! browser fixture carries an outcome the Table Server could not emit. Regenerate with
//! `BLESS_DRAGON_TIGER_FIXTURES=1` only for a reviewed change.
mod dragon_tiger {
    use std::path::Path;

    trait Must<T> {
        fn must(self, what: &str) -> T;
    }
    impl<T, E: std::fmt::Debug> Must<T> for Result<T, E> {
        fn must(self, what: &str) -> T {
            self.unwrap_or_else(|e| unreachable!("{what}: {e:?}"))
        }
    }

    use craps_terminal::baccarat::rules::Card;
    use craps_terminal::dragon_tiger::rules::{Bet, Round};
    use edge_table_server::games::dragon_tiger::{book::Stakes, outcome};
    use serde_json::{json, Map, Value};

    const FIXTURE: &str = "fixtures/dragon-tiger/hands.json";

    /// Suits in the crate's order: 0 spades, 1 hearts, 2 diamonds, 3 clubs.
    const fn card(rank: u8, suit: u8) -> Card {
        Card { rank, suit }
    }

    /// One fixture: its name, what it shows, shoe, hand, Dragon, Tiger and the book.
    type Spec = (
        &'static str,
        &'static str,
        u64,
        u32,
        Card,
        Card,
        &'static [(Bet, i64)],
    );

    const HANDS: [Spec; 6] = [
        ("dragonWin", "Dragon Q♥ over Tiger 7♣; 100 on Dragon, 50 on Tie.", 3, 41, card(12, 1), card(7, 3),
            &[(Bet::Dragon, 100), (Bet::Tie, 50)]),
        ("tigerWin", "Dragon 4♠ under Tiger K♦; 100 on Dragon, 50 on Tiger.", 3, 42, card(4, 0), card(13, 2),
            &[(Bet::Dragon, 100), (Bet::Tiger, 50)]),
        ("tieHalfBack", "9♠ and 9♥, a tie: 100 on Dragon comes back 50, the minimum 50 on Tiger comes back 25, 50 on Tie wins 11:1, 50 on Suited Tie lost.", 3, 43, card(9, 0), card(9, 1),
            &[(Bet::Dragon, 100), (Bet::Tiger, 50), (Bet::Tie, 50), (Bet::SuitedTie, 50)]),
        ("suitedTie", "9♦ and 9♦, a suited tie: Dragon half back, Tie and Suited Tie both paid.", 3, 44, card(9, 2), card(9, 2),
            &[(Bet::Dragon, 100), (Bet::Tie, 50), (Bet::SuitedTie, 50)]),
        ("threeLoss", "Dragon K♠ over Tiger 3♥ with all four targets staked: Dragon paid, three stakes gathered (Codex 00c180db).", 3, 45, card(13, 0), card(3, 1),
            &[(Bet::Dragon, 100), (Bet::Tiger, 50), (Bet::Tie, 50), (Bet::SuitedTie, 50)]),
        ("changeover", "The shoe's 208th hand, Tiger wins; the browser fixture adds the closing shoe step naming shoe 4.", 3, 208, card(2, 3), card(11, 0),
            &[(Bet::Tiger, 100)]),
    ];

    fn produced() -> Value {
        let mut hands = Map::new();
        for (name, about, shoe, hand, dragon, tiger, book) in HANDS {
            let book: Stakes = book.iter().copied().collect();
            let outcome = outcome::public(shoe, hand, Round { dragon, tiger }, &book).must(name);
            hands.insert(name.to_owned(), json!({"about": about, "outcome": outcome}));
        }
        json!({
            "producer": "edge_table_server::games::dragon_tiger::outcome::public",
            "units": "atomic (stake quantum 50)",
            "hands": hands,
        })
    }

    #[test]
    fn the_browser_fixture_hands_are_what_the_producer_emits() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
        let served = produced();
        if std::env::var_os("BLESS_DRAGON_TIGER_FIXTURES").is_some() {
            let text = serde_json::to_string_pretty(&served).must("json") + "\n";
            std::fs::write(&path, text).must("write the fixture");
        }
        let golden: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).must("the fixture")).must("json");
        assert_eq!(served, golden, "regenerate only for a reviewed change");
    }

    /// Worked by hand from the rules, independent of the producer: the review's three-loss book
    /// and the minimum main stake's half back.
    #[test]
    fn the_fixture_carries_the_minimum_half_back_and_the_three_loss_book() {
        let golden = produced();
        let tie = &golden["hands"]["tieHalfBack"]["outcome"];
        assert_eq!(
            tie["settlement"][1],
            json!({"target": "tiger", "stake": 50, "gross": 25, "kind": "half_back"})
        );
        assert_eq!(
            tie["total"],
            json!({"stake": 250, "gross": 675, "net": 425})
        );
        let three = &golden["hands"]["threeLoss"]["outcome"];
        let kinds: Vec<&str> = three["settlement"]
            .as_array()
            .ok_or("no rows")
            .must("rows")
            .iter()
            .filter_map(|r| r["kind"].as_str())
            .collect();
        assert_eq!(kinds, ["win", "lost", "lost", "lost"]);
        assert_eq!(
            three["total"],
            json!({"stake": 250, "gross": 200, "net": -50})
        );
    }

    #[test]
    fn every_fixture_stake_is_legal() {
        for (name, .., book) in HANDS {
            for (_, stake) in book {
                assert!(*stake >= 50 && stake % 50 == 0, "{name}: {stake}");
            }
        }
    }
}
