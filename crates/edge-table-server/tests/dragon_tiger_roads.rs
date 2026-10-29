//! DT-15: the bead road and the big road of Meridian Dragon Tiger's newest shoe, read from
//! public hand outcomes only (spec "Statistics and roads"; grill Q147, Q148, C8).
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
    use edge_table_server::games::dragon_tiger::roads::{
        bead_road, big_road, BigRoad, Hand, Mark, Side, TieMark,
    };

    const SPADES: u8 = 0;
    const HEARTS: u8 = 1;

    fn card(rank: u8, suit: u8) -> Card {
        Card { rank, suit }
    }

    /// A hand of `shoe` numbered `hand` won by the side `code` names: `D` Dragon, `T` Tiger,
    /// `=` a tie, `S` a suited tie.
    fn hand(shoe: u64, hand: u32, code: char) -> Hand {
        let (dragon, tiger) = match code {
            'D' => (card(12, SPADES), card(7, HEARTS)),
            'T' => (card(3, SPADES), card(13, HEARTS)),
            '=' => (card(9, SPADES), card(9, HEARTS)),
            'S' => (card(5, HEARTS), card(5, HEARTS)),
            other => unreachable!("no outcome code {other}"),
        };
        Hand {
            hand,
            shoe,
            dragon,
            tiger,
        }
    }

    /// The hands of shoe 1 numbered from 1 in the order `codes` gives, newest first as the
    /// session keeps them.
    fn shoe(codes: &str) -> Vec<Hand> {
        let mut hands: Vec<Hand> = codes
            .chars()
            .zip(1..)
            .map(|(code, number)| hand(1, number, code))
            .collect();
        hands.reverse();
        hands
    }

    /// The bead road drawn as text, row by row: one character per cell, `.` empty.
    fn drawn(road: &edge_table_server::games::dragon_tiger::roads::BeadRoad) -> Vec<String> {
        (0..6)
            .map(|row| {
                road.columns
                    .iter()
                    .map(|column| match &column[row] {
                        None => '.',
                        Some(bead) => match bead.mark {
                            Mark::Dragon => 'D',
                            Mark::Tiger => 'T',
                            Mark::Tie => '=',
                            Mark::SuitedTie => 'S',
                        },
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn bead_road_fills_six_rows_column_by_column_in_hand_order() {
        let road = bead_road(&shoe("DDT=TDSD")).must("valid hands");
        assert_eq!(drawn(&road), ["DS", "DD", "T.", "=.", "T.", "D."]);
        assert_eq!(road.columns[1][0].as_ref().map(|b| b.hand), Some(7));
    }

    #[test]
    fn a_continued_shoe_leaves_the_missing_hands_empty_on_the_bead_road() {
        // The session holds hands 4, 5 and 9 of shoe 7 (the identity's shoe continued from an
        // earlier session): hands 1-3 and 6-8 were never seen here.
        let history = vec![hand(7, 9, 'T'), hand(7, 5, '='), hand(7, 4, 'D')];
        let road = bead_road(&history).must("valid hands");
        assert_eq!(drawn(&road), ["..", "..", ".T", "D.", "=.", ".."]);
        assert_eq!(road.shoe, Some(7));
    }

    #[test]
    fn a_new_shoe_clears_the_bead_road() {
        let mut history = vec![hand(2, 2, 'T'), hand(2, 1, 'S')];
        history.extend(shoe("DDTTD"));
        let road = bead_road(&history).must("valid hands");
        assert_eq!(drawn(&road), ["S", "T", ".", ".", ".", "."]);
        assert_eq!(road.shoe, Some(2));
    }

    #[test]
    fn no_hand_leaves_both_roads_empty() {
        let road = bead_road(&[]).must("no hands is valid");
        assert!(road.columns.is_empty());
        assert_eq!(road.shoe, None);
    }

    /// The big road drawn as text, row by row: `D` or `T` a bead, `.` empty, `|` a gap mark.
    fn big(road: &BigRoad) -> Vec<String> {
        (0..6)
            .map(|row| {
                road.columns
                    .iter()
                    .map(|column| {
                        if column.gap {
                            return '|';
                        }
                        match &column.rows[row] {
                            None => '.',
                            Some(bead) => match bead.side {
                                Side::Dragon => 'D',
                                Side::Tiger => 'T',
                            },
                        }
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn big_road_gives_each_streak_its_own_column() {
        let road = big_road(&shoe("DDTTTD")).must("valid hands");
        assert_eq!(big(&road), ["DTD", "DT.", ".T.", "...", "...", "..."]);
    }

    #[test]
    fn a_long_streak_turns_its_tail_right_along_the_bottom_row() {
        let road = big_road(&shoe("DDDDDDDDTT")).must("valid hands");
        assert_eq!(big(&road), ["DT.", "DT.", "D..", "D..", "D..", "DDD"]);
    }

    #[test]
    fn a_streak_turns_right_above_an_earlier_tail() {
        let road = big_road(&shoe("DDDDDDDDTTTTTT")).must("valid hands");
        assert_eq!(big(&road), ["DT.", "DT.", "DT.", "DT.", "DTT", "DDD"]);
    }

    #[test]
    fn a_streak_that_has_turned_right_stays_on_its_row() {
        // Q148: once a tail turns right it never descends again,
        // even when the cell below it is free. The eighth Tiger is at column 4, row 4.
        let road = big_road(&shoe("DDDDDDDDTTTTTTTT")).must("valid hands");
        assert_eq!(
            big(&road),
            ["DT...", "DT...", "DT...", "DT...", "DTTTT", "DDD.."]
        );
        let last = road.columns[4].rows[4].as_ref().must("hand 16's bead");
        assert_eq!((last.hand, last.side), (16, Side::Tiger));
    }

    fn tie(hand: u32, suited: bool) -> TieMark {
        TieMark { hand, suited }
    }

    #[test]
    fn ties_mid_streak_mark_the_last_bead_with_their_count_and_suit() {
        let road = big_road(&shoe("DD=S=T")).must("valid hands");
        assert_eq!(big(&road), ["DT", "D.", "..", "..", "..", ".."]);
        let marked = road.columns[0].rows[1].as_ref().must("hand 2's bead");
        assert_eq!(marked.hand, 2);
        assert_eq!(
            marked.ties,
            [tie(3, false), tie(4, true), tie(5, false)],
            "three tie marks, the suited one apart"
        );
        assert!(road.columns[0].rows[0]
            .as_ref()
            .is_some_and(|b| b.ties.is_empty()));
        assert!(road.held.is_empty());
    }

    #[test]
    fn ties_at_the_shoe_start_are_held_until_the_first_dragon_or_tiger_hand() {
        let waiting = big_road(&shoe("=S")).must("valid hands");
        assert!(waiting.columns.is_empty(), "no bead before a decision");
        assert_eq!(waiting.held, [tie(1, false), tie(2, true)]);

        let road = big_road(&shoe("=SDT")).must("valid hands");
        assert_eq!(big(&road), ["DT", "..", "..", "..", "..", ".."]);
        let first = road.columns[0].rows[0].as_ref().must("hand 3's bead");
        assert_eq!(
            (first.hand, first.ties.clone()),
            (3, vec![tie(1, false), tie(2, true)])
        );
        assert!(road.held.is_empty());
    }

    #[test]
    fn missing_hands_put_a_gap_mark_on_the_big_road_and_restart_the_streaks_after_it() {
        // Shoe 7 continued from an earlier session: hands 1-3 and 7-8 are not in the session.
        let mut history = vec![
            hand(7, 4, 'D'),
            hand(7, 5, 'D'),
            hand(7, 6, 'T'),
            hand(7, 9, 'T'),
            hand(7, 10, '='),
            hand(7, 11, 'D'),
        ];
        history.reverse();
        let road = big_road(&history).must("valid hands");
        assert_eq!(
            big(&road),
            ["|DT|TD", "|D.|..", "|..|..", "|..|..", "|..|..", "|..|.."]
        );
        let after = road.columns[4].rows[0].as_ref().must("hand 9's bead");
        assert_eq!((after.hand, after.ties.clone()), (9, vec![tie(10, false)]));
    }

    #[test]
    fn a_tie_after_a_gap_waits_for_the_next_bead_instead_of_crossing_the_gap() {
        let mut history = vec![
            hand(3, 1, 'D'),
            hand(3, 2, 'D'),
            hand(3, 5, 'S'),
            hand(3, 6, 'T'),
        ];
        history.reverse();
        let road = big_road(&history).must("valid hands");
        assert_eq!(big(&road), ["D|T", "D|.", ".|.", ".|.", ".|.", ".|."]);
        assert!(road.columns[0].rows[1]
            .as_ref()
            .is_some_and(|b| b.ties.is_empty()));
        let after = road.columns[2].rows[0].as_ref().must("hand 6's bead");
        assert_eq!(after.ties, [tie(5, true)]);
    }

    #[test]
    fn ties_held_when_a_gap_comes_stay_before_the_gap_mark() {
        let mut history = vec![hand(4, 1, '='), hand(4, 2, 'S'), hand(4, 6, 'D')];
        history.reverse();
        let road = big_road(&history).must("valid hands");
        assert_eq!(big(&road), ["|D", "|.", "|.", "|.", "|.", "|."]);
        assert_eq!(road.columns[0].ties, [tie(1, false), tie(2, true)]);
        let after = road.columns[1].rows[0].as_ref().must("hand 6's bead");
        assert!(after.ties.is_empty(), "no tie crosses a gap");
    }

    /// Every hand of a whole eight-deck shoe as the game's own table deals it, newest first.
    fn dealt_shoe(shoe: u64, seed: u64) -> Vec<Hand> {
        let mut table = craps_terminal::dragon_tiger::rules::Table::new(seed);
        let mut hands: Vec<Hand> = (1..=208)
            .map(|number| {
                let deal = table.prepare_round().must("a round in the shoe");
                let round = table.deal_round(deal);
                Hand {
                    hand: number,
                    shoe,
                    dragon: round.dragon,
                    tiger: round.tiger,
                }
            })
            .collect();
        assert_eq!(table.unseen().total(), 0, "208 hands deal the whole shoe");
        hands.reverse();
        hands
    }

    fn rules_mark(hand: &Hand) -> Mark {
        use craps_terminal::dragon_tiger::rules::{Outcome, Round};
        match (Round {
            dragon: hand.dragon,
            tiger: hand.tiger,
        })
        .outcome()
        {
            Outcome::Dragon => Mark::Dragon,
            Outcome::Tiger => Mark::Tiger,
            Outcome::Tie => Mark::Tie,
            Outcome::SuitedTie => Mark::SuitedTie,
        }
    }

    #[test]
    fn a_whole_208_hand_shoe_fills_the_bead_road_hand_by_hand() {
        let history = dealt_shoe(1, 2026);
        let road = bead_road(&history).must("valid hands");
        assert_eq!(road.columns.len(), 35, "208 hands over six rows");
        for hand in &history {
            let index = usize::try_from(hand.hand - 1).must("small");
            let bead = road.columns[index / 6][index % 6]
                .as_ref()
                .must("every hand drawn");
            assert_eq!((bead.hand, bead.mark), (hand.hand, rules_mark(hand)));
        }
        let drawn = road.columns.iter().flatten().flatten().count();
        assert_eq!(drawn, 208);
    }

    #[test]
    fn a_whole_208_hand_shoe_reads_back_from_the_big_road_in_streaks() {
        let history = dealt_shoe(1, 2026);
        let road = big_road(&history).must("valid hands");
        assert!(road.held.is_empty() && road.columns.iter().all(|c| !c.gap));
        // Every hand is on the road once: a Dragon or Tiger hand as a bead, a tie as a mark.
        let mut seen: Vec<(u32, Mark, (usize, usize))> = Vec::new();
        for (x, column) in road.columns.iter().enumerate() {
            for (y, bead) in column.rows.iter().enumerate() {
                let Some(bead) = bead else { continue };
                let mark = match bead.side {
                    Side::Dragon => Mark::Dragon,
                    Side::Tiger => Mark::Tiger,
                };
                seen.push((bead.hand, mark, (x, y)));
                for tie in &bead.ties {
                    let mark = if tie.suited {
                        Mark::SuitedTie
                    } else {
                        Mark::Tie
                    };
                    seen.push((tie.hand, mark, (x, y)));
                }
            }
        }
        seen.sort_by_key(|(hand, _, _)| *hand);
        let mut chronological: Vec<&Hand> = history.iter().collect();
        chronological.reverse();
        let expected: Vec<(u32, Mark)> = chronological
            .iter()
            .map(|h| (h.hand, rules_mark(h)))
            .collect();
        let got: Vec<(u32, Mark)> = seen.iter().map(|(h, m, _)| (*h, *m)).collect();
        assert_eq!(got, expected);
        assert_streak_shape(&seen);
    }

    /// Streaks: a new side starts at the top of a column right of the last streak's start; a
    /// repeat sits directly below its predecessor or directly right of it, and once it has
    /// moved right it never moves down again (Q148).
    fn assert_streak_shape(seen: &[(u32, Mark, (usize, usize))]) {
        let beads: Vec<&(u32, Mark, (usize, usize))> = seen
            .iter()
            .filter(|(_, m, _)| matches!(m, Mark::Dragon | Mark::Tiger))
            .collect();
        assert_eq!(beads[0].2, (0, 0), "the first bead sits top left");
        let mut start = 0;
        let mut turned = false;
        for pair in beads.windows(2) {
            let ((_, a, (ax, ay)), (hand, b, (bx, by))) = (pair[0], pair[1]);
            if a == b {
                let down = *bx == *ax && *by == *ay + 1;
                let right = *bx > *ax && *by == *ay;
                assert!(down || right, "a streak continues down or right");
                assert!(
                    !(down && turned),
                    "hand {hand} descends after its tail turned"
                );
                turned |= right;
            } else {
                assert_eq!(*by, 0, "a new streak starts on the top row");
                assert!(
                    *bx > start,
                    "each streak starts right of the last one's start"
                );
                start = *bx;
                turned = false;
            }
        }
    }

    /// The beads and tie marks of `road` as (hand, mark, cell), in hand order.
    fn placed(road: &BigRoad) -> Vec<(u32, Mark, (usize, usize))> {
        let mut seen = Vec::new();
        for (x, column) in road.columns.iter().enumerate() {
            for (y, bead) in column.rows.iter().enumerate() {
                let Some(bead) = bead else { continue };
                let mark = match bead.side {
                    Side::Dragon => Mark::Dragon,
                    Side::Tiger => Mark::Tiger,
                };
                seen.push((bead.hand, mark, (x, y)));
            }
        }
        seen.sort_by_key(|(hand, _, _)| *hand);
        seen
    }

    #[test]
    fn no_tail_descends_after_turning_in_many_dealt_shoes() {
        for seed in 0..200 {
            let road = big_road(&dealt_shoe(1, seed)).must("valid hands");
            assert_streak_shape(&placed(&road));
        }
    }

    /// Shoes 1 and 2 dealt whole, then the first `hands` hands of shoe 3: newest first.
    fn three_shoes(hands: usize) -> Vec<Hand> {
        let mut third = dealt_shoe(3, 9);
        third.drain(..208 - hands);
        let mut history = third;
        history.extend(dealt_shoe(2, 8));
        history.extend(dealt_shoe(1, 7));
        history
    }

    #[test]
    fn the_roads_read_the_newest_shoe_out_of_the_longest_window() {
        let history = three_shoes(100);
        assert!(history.len() > edge_table_server::server::SPINS_KEPT);
        let road = bead_road(&history).must("valid hands");
        assert_eq!(road.shoe, Some(3));
        let hands: Vec<u32> = road
            .columns
            .iter()
            .flatten()
            .flatten()
            .map(|b| b.hand)
            .collect();
        assert_eq!(hands, (1..=100).collect::<Vec<_>>());
    }

    #[test]
    fn hands_older_than_the_kept_window_are_never_read() {
        let mut history = three_shoes(100);
        history.truncate(edge_table_server::server::SPINS_KEPT);
        history.push(hand(3, 0, 'D')); // beyond the window: would be refused if it were read
        assert!(bead_road(&history).is_ok());
        assert!(big_road(&history).is_ok());
        assert!(
            bead_road(&[hand(3, 0, 'D')]).is_err(),
            "a hand numbered 0 is refused"
        );
        for beyond in [209, u32::MAX] {
            assert!(bead_road(&[hand(3, beyond, 'D')]).is_err(), "hand {beyond}");
            assert!(big_road(&[hand(3, beyond, 'D')]).is_err(), "hand {beyond}");
        }
        assert!(
            big_road(&[hand(3, 208, 'D')]).is_ok(),
            "hand 208 is the last"
        );
    }

    #[test]
    fn a_window_shorter_than_the_shoe_draws_only_the_hands_it_holds() {
        let history: Vec<Hand> = three_shoes(100).into_iter().take(50).collect();
        let road = bead_road(&history).must("valid hands");
        let hands: Vec<u32> = road
            .columns
            .iter()
            .flatten()
            .flatten()
            .map(|b| b.hand)
            .collect();
        assert_eq!(
            hands,
            (51..=100).collect::<Vec<_>>(),
            "hands 1-50 are gaps, not invented"
        );
        let big = big_road(&history).must("valid hands");
        assert!(big.columns[0].gap, "the big road starts after a gap mark");
        let mut on_road: Vec<u32> = big
            .columns
            .iter()
            .flat_map(|c| c.rows.iter().flatten())
            .flat_map(|b| std::iter::once(b.hand).chain(b.ties.iter().map(|t| t.hand)))
            .chain(big.held.iter().map(|t| t.hand))
            .collect();
        on_road.sort_unstable();
        assert_eq!(on_road, (51..=100).collect::<Vec<_>>());
    }

    #[test]
    fn the_roads_serialize_to_one_fixed_structure() {
        let history = shoe("D=T");
        let bead = serde_json::to_string(&bead_road(&history).must("valid")).must("json");
        assert_eq!(
            bead,
            concat!(
                r#"{"shoe":1,"columns":[["#,
                r#"{"hand":1,"mark":"dragon","name":"Dragon","dragon":"Q♠","tiger":"7♥"},"#,
                r#"{"hand":2,"mark":"tie","name":"Tie","dragon":"9♠","tiger":"9♥"},"#,
                r#"{"hand":3,"mark":"tiger","name":"Tiger","dragon":"3♠","tiger":"K♥"},"#,
                r#"null,null,null]]}"#
            )
        );
        let big = serde_json::to_string(&big_road(&history).must("valid")).must("json");
        assert_eq!(
            big,
            concat!(
                r#"{"shoe":1,"columns":["#,
                r#"{"gap":false,"rows":[{"hand":1,"side":"dragon","ties":[{"hand":2,"suited":false}]},"#,
                r#"null,null,null,null,null],"ties":[]},"#,
                r#"{"gap":false,"rows":[{"hand":3,"side":"tiger","ties":[]},"#,
                r#"null,null,null,null,null],"ties":[]}],"held":[]}"#
            )
        );
        let again = serde_json::to_string(&big_road(&history).must("valid")).must("json");
        assert_eq!(big, again);
    }
}
