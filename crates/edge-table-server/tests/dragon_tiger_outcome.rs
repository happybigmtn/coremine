//! DT-18: the public outcome of a hand (ADR DT-0002): one JSON value that repeats the whole
//! hand, built from the rules' own settlement, and read back to the roads' hand record.
mod dragon_tiger {
    /// `expect` without the lint: a failed fixture is a broken test, never a result.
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
    use edge_table_server::games::dragon_tiger::{book::Stakes, outcome, roads::Hand};
    use serde_json::json;

    fn card(rank: u8, suit: u8) -> Card {
        Card { rank, suit }
    }

    fn book(stakes: &[(Bet, i64)]) -> Stakes {
        stakes.iter().copied().collect()
    }

    /// The spec's first worked fixture: 9♠ 9♠ on Dragon 5.00, Tie 1.00, Suited Tie 1.00
    /// returns 65.50 gross, +58.50 net.
    #[test]
    fn a_suited_tie_repeats_the_hand_with_every_return_and_the_totals() {
        let round = Round {
            dragon: card(9, 0),
            tiger: card(9, 0),
        };
        let value = outcome::public(
            3,
            41,
            round,
            &book(&[(Bet::Dragon, 500), (Bet::Tie, 100), (Bet::SuitedTie, 100)]),
        )
        .must("a valid hand");
        assert_eq!(
            value,
            json!({
                "shoe": 3,
                "hand": 41,
                "dragon": {"rank": "9", "suit": "S"},
                "tiger": {"rank": "9", "suit": "S"},
                "winner": "suited_tie",
                "settlement": [
                    {"target": "dragon", "stake": 500, "gross": 250, "kind": "half_back"},
                    {"target": "tie", "stake": 100, "gross": 1200, "kind": "win"},
                    {"target": "suited_tie", "stake": 100, "gross": 5100, "kind": "win"},
                ],
                "total": {"stake": 700, "gross": 6550, "net": 5850},
            })
        );
    }

    /// The second worked fixture: 9♠ 9♥ is a plain tie, the Suited Tie bet lost: 14.50 gross,
    /// +7.50 net.
    #[test]
    fn a_plain_tie_loses_the_suited_tie_bet() {
        let round = Round {
            dragon: card(9, 0),
            tiger: card(9, 1),
        };
        let value = outcome::public(
            1,
            1,
            round,
            &book(&[(Bet::Dragon, 500), (Bet::Tie, 100), (Bet::SuitedTie, 100)]),
        )
        .must("a valid hand");
        assert_eq!(value["winner"], "tie");
        assert_eq!(value["tiger"], json!({"rank": "9", "suit": "H"}));
        assert_eq!(value["settlement"][2]["kind"], "lost");
        assert_eq!(value["settlement"][2]["gross"], 0);
        assert_eq!(
            value["total"],
            json!({"stake": 700, "gross": 1450, "net": 750})
        );
    }

    #[test]
    fn court_cards_and_aces_print_as_letters() {
        let round = Round {
            dragon: card(13, 3),
            tiger: card(1, 2),
        };
        let value = outcome::public(1, 2, round, &book(&[(Bet::Tiger, 100)])).must("valid");
        assert_eq!(value["dragon"], json!({"rank": "K", "suit": "C"}));
        assert_eq!(value["tiger"], json!({"rank": "A", "suit": "D"}));
        assert_eq!(value["winner"], "dragon");
        assert_eq!(
            value["settlement"],
            json!([{"target": "tiger", "stake": 100, "gross": 0, "kind": "lost"}])
        );
    }

    #[test]
    fn a_card_outside_the_deck_or_an_invalid_stake_is_refused() {
        let bad_card = Round {
            dragon: card(14, 0),
            tiger: card(2, 0),
        };
        assert!(outcome::public(1, 1, bad_card, &book(&[(Bet::Dragon, 100)])).is_err());
        let round = Round {
            dragon: card(4, 0),
            tiger: card(2, 0),
        };
        assert!(outcome::public(1, 1, round, &book(&[(Bet::Dragon, 75)])).is_err());
        assert!(outcome::public(1, 0, round, &book(&[(Bet::Dragon, 100)])).is_err());
    }

    #[test]
    fn hand_numbers_stop_at_the_shoes_208th_hand() {
        let round = Round {
            dragon: card(4, 0),
            tiger: card(2, 0),
        };
        let stakes = book(&[(Bet::Dragon, 100)]);
        let last = outcome::public(1, 208, round, &stakes).must("hand 208 is the shoe's last");
        assert_eq!(outcome::hand(&last).must("hand 208 reads").hand, 208);
        for beyond in [209, u32::MAX] {
            assert!(
                outcome::public(1, beyond, round, &stakes).is_err(),
                "hand {beyond}"
            );
            let mut stray = last.clone();
            stray["hand"] = json!(beyond);
            assert!(outcome::hand(&stray).is_err(), "hand {beyond} is not read");
        }
    }

    #[test]
    fn the_outcome_reads_back_to_the_roads_hand() {
        let round = Round {
            dragon: card(12, 1),
            tiger: card(7, 3),
        };
        let value = outcome::public(2, 17, round, &book(&[(Bet::Dragon, 100)])).must("valid");
        assert_eq!(
            outcome::hand(&value).must("its own outcome"),
            Hand {
                hand: 17,
                shoe: 2,
                dragon: round.dragon,
                tiger: round.tiger,
            }
        );
    }

    #[test]
    fn an_outcome_whose_winner_disagrees_with_its_cards_is_not_read() {
        let round = Round {
            dragon: card(12, 1),
            tiger: card(7, 3),
        };
        let mut value = outcome::public(2, 17, round, &book(&[(Bet::Dragon, 100)])).must("ok");
        value["winner"] = json!("tiger");
        assert!(outcome::hand(&value).is_err());
        for broken in [
            json!({}),
            json!({"shoe": 1, "hand": 1, "dragon": {"rank": "Z", "suit": "S"},
                   "tiger": {"rank": "2", "suit": "S"}, "winner": "dragon"}),
            json!({"shoe": 1, "hand": 0, "dragon": {"rank": "3", "suit": "S"},
                   "tiger": {"rank": "2", "suit": "S"}, "winner": "dragon"}),
            json!({"pocket": "17"}),
        ] {
            assert!(outcome::hand(&broken).is_err(), "{broken}");
        }
    }
}
