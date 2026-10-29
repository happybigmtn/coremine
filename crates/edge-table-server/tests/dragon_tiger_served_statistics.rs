//! DT-18: the statistics the server answers for Meridian Dragon Tiger: read from the session's
//! public outcomes (newest first, as `GameModule::statistics` receives them) and the shoe's
//! public unseen view, returned as one JSON value that MCP and the browser (DT-11) read. A
//! golden fixture is the contract.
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
    impl<T> Must<T> for Option<T> {
        fn must(self, what: &str) -> T {
            self.unwrap_or_else(|| unreachable!("{what}"))
        }
    }

    use craps_terminal::baccarat::rules::Card;
    use craps_terminal::dragon_tiger::rules::{Bet, Round, Table};
    use craps_terminal::economy::quote::shoe::ShoeState;
    use edge_table_server::games::dragon_tiger::{book::Stakes, outcome, statistics};
    use serde_json::{json, Value};
    use std::path::Path;

    fn card(rank: u8, suit: u8) -> Card {
        Card { rank, suit }
    }

    /// A hand of shoe `shoe` read `code`: D, T, = (plain tie) or S (suited tie), with 1.00 on
    /// Dragon.
    fn hand(shoe: u64, number: u32, code: char) -> Value {
        let (dragon, tiger) = match code {
            'D' => (card(12, 0), card(7, 1)),
            'T' => (card(3, 0), card(13, 1)),
            '=' => (card(9, 0), card(9, 1)),
            'S' => (card(5, 1), card(5, 1)),
            other => unreachable!("no outcome code {other}"),
        };
        let book: Stakes = [(Bet::Dragon, 100)].into_iter().collect();
        outcome::public(shoe, number, Round { dragon, tiger }, &book).must("a valid hand")
    }

    /// `numbered` hands of shoe `shoe` as (hand number, code), newest first.
    fn hands(shoe: u64, numbered: &[(u32, char)]) -> Vec<Value> {
        numbered
            .iter()
            .rev()
            .map(|(number, code)| hand(shoe, *number, *code))
            .collect()
    }

    fn sequence(codes: &str) -> Vec<(u32, char)> {
        codes.chars().zip(1..).map(|(c, n)| (n, c)).collect()
    }

    /// The bead road drawn as one string per column, top to bottom, `.` for an empty cell.
    fn beads(figures: &Value) -> Vec<String> {
        figures["roads"]["bead"]["columns"]
            .as_array()
            .must("bead columns")
            .iter()
            .map(|column| {
                column
                    .as_array()
                    .must("six cells")
                    .iter()
                    .map(|cell| match cell["mark"].as_str() {
                        Some("dragon") => 'D',
                        Some("tiger") => 'T',
                        Some("tie") => '=',
                        Some("suited_tie") => 'S',
                        _ => '.',
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn malformed_history_is_skipped_and_counted_never_invented() {
        let mut history = hands(1, &sequence("DTD"));
        let mut lying = hand(1, 4, 'D');
        lying["winner"] = json!("tiger");
        history.insert(0, lying);
        history.insert(2, json!({"pocket": "17"}));
        history.push(json!(null));
        let figures = statistics::served(&history, &ShoeState::fresh(8)).must("figures");
        assert_eq!(figures["skipped"], 3);
        assert_eq!(figures["hands"], 3);
        assert_eq!(
            figures["wins"],
            json!({"dragon": 2, "tiger": 1, "tie": 0, "suited_tie": 0})
        );
        assert_eq!(beads(&figures), vec!["DTD..."]);
    }

    #[test]
    fn a_hand_beyond_the_shoes_208_is_skipped_and_counted_with_figures_unchanged() {
        // An eight-deck shoe deals 208 hands: hand 208 is read, 209 and u32::MAX are not.
        let mut history = hands(1, &[(206, 'D'), (207, 'T'), (208, 'D')]);
        let plain = statistics::served(&history, &ShoeState::fresh(8)).must("figures");
        assert_eq!(
            (plain["hands"].clone(), plain["skipped"].clone()),
            (json!(3), json!(0))
        );
        for beyond in [209_u64, u64::from(u32::MAX)] {
            let mut stray = hand(1, 1, 'T');
            stray["hand"] = json!(beyond);
            history.insert(0, stray);
        }
        let figures = statistics::served(&history, &ShoeState::fresh(8)).must("figures");
        assert_eq!(figures["skipped"], 2);
        let mut without = figures.clone();
        without["skipped"] = json!(0);
        assert_eq!(without, plain, "the figures and roads are unchanged");
    }

    #[test]
    fn a_new_shoe_clears_the_roads() {
        let mut history = hands(2, &sequence("T"));
        history.extend(hands(1, &sequence("DDDTT=D")));
        let figures = statistics::served(&history, &ShoeState::fresh(8)).must("figures");
        assert_eq!(figures["shoe"]["shoe"], 2);
        assert_eq!(figures["roads"]["bead"]["shoe"], 2);
        assert_eq!(beads(&figures), vec!["T....."]);
        let big = figures["roads"]["big"]["columns"].as_array().must("big");
        assert_eq!(big.len(), 1);
        assert_eq!(big[0]["rows"][0]["side"], "tiger");
        assert_eq!(figures["earlier_shoes"][0]["shoe"], 1);
        assert_eq!(figures["earlier_shoes"][0]["hands"], 7);
        assert_eq!(figures["skipped"], 0);
    }

    #[test]
    fn a_continued_shoe_shows_a_gap_not_invented_hands() {
        let history = hands(
            4,
            &[
                (1, 'D'),
                (2, 'D'),
                (3, 'T'),
                (4, 'T'),
                (5, 'D'),
                (9, 'T'),
                (10, 'T'),
            ],
        );
        let figures = statistics::served(&history, &ShoeState::fresh(8)).must("figures");
        assert_eq!(figures["hands"], 7);
        assert_eq!(beads(&figures), vec!["DDTTD.", "..TT.."]);
        let big = figures["roads"]["big"]["columns"].as_array().must("big");
        let gaps: Vec<bool> = big
            .iter()
            .map(|column| column["gap"].as_bool().unwrap_or(false))
            .collect();
        assert_eq!(gaps, vec![false, false, false, true, false]);
    }

    #[test]
    fn the_unseen_view_gives_the_cards_remaining() {
        let unseen = ShoeState::fresh(8)
            .seen(1, 0)
            .and_then(|s| s.seen(1, 1))
            .must("two aces seen");
        let figures = statistics::served(&[], &unseen).must("figures");
        assert_eq!(figures["shoe"]["cards_remaining"], 414);
        assert_eq!(
            figures["shoe"]["cards_left_by_rank"][0],
            json!({"rank": "A", "left": 30})
        );
        assert_eq!(figures["shoe"]["shoe"], Value::Null);
        assert_eq!(figures["note"], "Past hands do not change the next hand.");
    }

    /// The fixture both MCP and the browser's drawer (DT-11) are held to.
    const GOLDEN: &str = "fixtures/dragon-tiger/statistics-40-hands.json";

    /// The scripted session: 40 hands of one shoe dealt by the game's own table from seed
    /// 20261022, each against the next book of a four-book rota, newest first, and the
    /// table's public view of the shoe the next hand is dealt from.
    fn scripted_session() -> (Vec<Value>, ShoeState) {
        let rota: [&[(Bet, i64)]; 4] = [
            &[(Bet::Dragon, 100)],
            &[(Bet::Tiger, 500), (Bet::Tie, 100)],
            &[(Bet::Dragon, 200), (Bet::SuitedTie, 50)],
            &[(Bet::Tie, 100)],
        ];
        let mut table = Table::new(20_261_022);
        let mut history: Vec<Value> = (1..=40_u32)
            .map(|number| {
                let deal = table.prepare_round().must("a round in the shoe");
                let round = table.deal_round(deal);
                let index = usize::try_from(number - 1).must("small") % rota.len();
                let book: Stakes = rota[index].iter().copied().collect();
                outcome::public(1, number, round, &book).must("a dealt hand")
            })
            .collect();
        history.reverse();
        (history, table.next_coup_shoe())
    }

    #[test]
    fn statistics_over_a_scripted_40_hand_session_equal_the_golden_fixture() {
        let (history, unseen) = scripted_session();
        let figures = statistics::served(&history, &unseen).must("figures");
        let served = json!({
            "session": {"seed": 20_261_022, "hands": 40, "order": "newest first"},
            "history": history,
            "statistics": figures,
        });
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(GOLDEN);
        if std::env::var_os("BLESS_DRAGON_TIGER_FIXTURES").is_some() {
            let text = serde_json::to_string_pretty(&served).must("json") + "\n";
            std::fs::write(&path, text).must("write the fixture");
        }
        let golden: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).must("the golden fixture"))
                .must("fixture json");
        assert_eq!(served, golden, "regenerate only for a reviewed change");

        // Read independently of the roads: each winner word of the outcomes, and the cards.
        let count = |word: &str| history.iter().filter(|h| h["winner"] == word).count();
        let wins = &golden["statistics"]["wins"];
        for word in ["dragon", "tiger", "tie", "suited_tie"] {
            assert_eq!(
                wins[word].as_u64(),
                u64::try_from(count(word)).ok(),
                "{word}"
            );
        }
        assert_eq!(golden["statistics"]["hands"], 40);
        assert_eq!(golden["statistics"]["skipped"], 0);
        assert_eq!(golden["statistics"]["shoe"]["cards_remaining"], 416 - 80);
        let beads: usize = beads(&golden["statistics"])
            .iter()
            .map(|column| column.chars().filter(|c| *c != '.').count())
            .sum();
        assert_eq!(beads, 40, "every hand one bead, none invented");
    }
}
