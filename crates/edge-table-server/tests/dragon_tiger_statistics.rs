//! DT-15: the statistics drawer's figures for Meridian Dragon Tiger (spec "Statistics and
//! roads"; grill Q150, Q152, F15, C13), read from public hand outcomes and the shoe's public
//! unseen composition.
mod dragon_tiger {
    /// `expect` without the lint: a failed fixture is a broken test, never a result.
    trait Must<T> {
        fn must(self, what: &str) -> T;
    }
    impl<T, E: std::fmt::Display> Must<T> for Result<T, E> {
        fn must(self, what: &str) -> T {
            self.unwrap_or_else(|e| unreachable!("{what}: {e}"))
        }
    }
    impl<T> Must<T> for Option<T> {
        fn must(self, what: &str) -> T {
            self.unwrap_or_else(|| unreachable!("{what}"))
        }
    }

    use craps_terminal::baccarat::rules::Card;
    use craps_terminal::economy::quote::shoe::ShoeState;
    use edge_table_server::games::dragon_tiger::roads::Hand;
    use edge_table_server::games::dragon_tiger::statistics::{
        statistics, RankLeft, ShoeSummary, Tally,
    };

    fn card(rank: u8, suit: u8) -> Card {
        Card { rank, suit }
    }

    fn hand(shoe: u64, hand: u32, code: char) -> Hand {
        let (dragon, tiger) = match code {
            'D' => (card(12, 0), card(7, 1)),
            'T' => (card(3, 0), card(13, 1)),
            '=' => (card(9, 0), card(9, 1)),
            'S' => (card(5, 1), card(5, 1)),
            other => unreachable!("no outcome code {other}"),
        };
        Hand {
            hand,
            shoe,
            dragon,
            tiger,
        }
    }

    /// Shoe `id`'s hands numbered from 1 in `codes` order, newest first.
    fn shoe(id: u64, codes: &str) -> Vec<Hand> {
        let mut hands: Vec<Hand> = codes
            .chars()
            .zip(1..)
            .map(|(c, n)| hand(id, n, c))
            .collect();
        hands.reverse();
        hands
    }

    /// The fresh eight-deck shoe less every card of `hands`.
    fn unseen_after(hands: &[Hand]) -> ShoeState {
        hands.iter().fold(ShoeState::fresh(8), |shoe, hand| {
            shoe.seen(hand.dragon.rank, hand.dragon.suit)
                .and_then(|s| s.seen(hand.tiger.rank, hand.tiger.suit))
                .must("card in the shoe")
        })
    }

    #[test]
    fn counts_each_result_and_its_share_of_the_hands() {
        let history = shoe(1, "DD=DTDDDDSTT");
        let figures = statistics(&history, &unseen_after(&history)).must("valid hands");
        assert_eq!(figures.hands, 12);
        assert_eq!(
            figures.wins,
            Tally {
                dragon: 7,
                tiger: 3,
                tie: 1,
                suited_tie: 1
            }
        );
        // Basis points of the hands, rounded half up: 7/12, 3/12, 1/12, 1/12.
        assert_eq!(
            figures.shares,
            Tally {
                dragon: 5833,
                tiger: 2500,
                tie: 833,
                suited_tie: 833
            }
        );
    }

    #[test]
    fn the_longest_streaks_run_through_ties_but_not_across_a_gap() {
        let history = shoe(1, "DD=DTDDDDSTT");
        let figures = statistics(&history, &unseen_after(&history)).must("valid hands");
        assert_eq!(
            (figures.shoe.longest_dragon, figures.shoe.longest_tiger),
            (4, 2)
        );

        let mut gapped = vec![
            hand(2, 1, 'D'),
            hand(2, 2, 'D'),
            hand(2, 5, 'D'),
            hand(2, 6, 'T'),
        ];
        gapped.reverse();
        let figures = statistics(&gapped, &unseen_after(&gapped)).must("valid hands");
        assert_eq!(
            (figures.shoe.longest_dragon, figures.shoe.longest_tiger),
            (2, 1)
        );
    }

    #[test]
    fn cards_left_by_rank_come_from_the_unseen_view() {
        let history = shoe(1, "DD=DTDDDDSTT");
        let figures = statistics(&history, &unseen_after(&history)).must("valid hands");
        assert_eq!(figures.shoe.cards_remaining, 392);
        let left: Vec<(&str, u32)> = figures
            .shoe
            .cards_left_by_rank
            .iter()
            .map(|r| (r.rank.as_str(), r.left))
            .collect();
        assert_eq!(
            left,
            [
                ("A", 32),
                ("2", 32),
                ("3", 29),
                ("4", 32),
                ("5", 30),
                ("6", 32),
                ("7", 25),
                ("8", 32),
                ("9", 30),
                ("10", 32),
                ("J", 32),
                ("Q", 25),
                ("K", 29)
            ]
        );
        assert!(matches!(
            figures.shoe.cards_left_by_rank.first(),
            Some(RankLeft { .. })
        ));
    }

    #[test]
    fn the_session_totals_continue_across_shoes_and_earlier_shoes_are_one_line_each() {
        let mut history = shoe(2, "D=");
        history.extend(shoe(1, "DTS"));
        let figures = statistics(&history, &ShoeState::fresh(8)).must("valid hands");
        assert_eq!(figures.hands, 5);
        assert_eq!(
            figures.wins,
            Tally {
                dragon: 2,
                tiger: 1,
                tie: 1,
                suited_tie: 1
            }
        );
        assert_eq!((figures.shoe.shoe, figures.shoe.hands), (Some(2), 2));
        assert_eq!(
            figures.earlier_shoes,
            [ShoeSummary {
                shoe: 1,
                hands: 3,
                wins: Tally {
                    dragon: 1,
                    tiger: 1,
                    tie: 0,
                    suited_tie: 1
                }
            }]
        );
        assert_eq!(
            figures.roads.bead.shoe,
            Some(2),
            "the roads clear at the changeover"
        );
        assert_eq!(figures.roads.big.columns.len(), 1);
    }

    #[test]
    fn a_repeated_hand_counts_once_and_its_newest_record_wins_as_on_the_roads() {
        // Newest first: shoe 2 hand 2 recorded twice (a stale Dragon behind a newer Tiger),
        // and shoe 1 hand 1 recorded twice (a stale tie behind a newer Dragon).
        let history = vec![
            hand(2, 2, 'T'),
            hand(2, 2, 'D'),
            hand(2, 1, 'D'),
            hand(1, 1, 'D'),
            hand(1, 1, '='),
        ];
        let figures = statistics(&history, &ShoeState::fresh(8)).must("valid hands");
        assert_eq!(figures.hands, 3, "three distinct hands");
        assert_eq!(
            figures.wins,
            Tally {
                dragon: 2,
                tiger: 1,
                tie: 0,
                suited_tie: 0
            }
        );
        assert_eq!(
            figures.shares,
            Tally {
                dragon: 6667,
                tiger: 3333,
                tie: 0,
                suited_tie: 0
            }
        );
        assert_eq!((figures.shoe.shoe, figures.shoe.hands), (Some(2), 2));
        assert_eq!(
            figures.earlier_shoes,
            [ShoeSummary {
                shoe: 1,
                hands: 1,
                wins: Tally {
                    dragon: 1,
                    tiger: 0,
                    tie: 0,
                    suited_tie: 0
                }
            }]
        );
        let beads = figures
            .roads
            .bead
            .columns
            .iter()
            .flatten()
            .flatten()
            .count();
        assert_eq!(beads, figures.shoe.hands, "the counts agree with the roads");
    }

    #[test]
    fn no_hands_gives_zero_figures_and_empty_roads() {
        let figures = statistics(&[], &ShoeState::fresh(8)).must("empty is valid");
        assert_eq!(figures.hands, 0);
        assert_eq!(figures.shares, Tally::default());
        assert_eq!(figures.shoe.cards_remaining, 416);
        assert!(figures.roads.bead.columns.is_empty() && figures.earlier_shoes.is_empty());
        assert_eq!(figures.note, "Past hands do not change the next hand.");
    }
}
