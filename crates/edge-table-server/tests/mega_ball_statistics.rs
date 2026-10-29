//! Gilt Ball's statistics and favourites (MB-11; spec "Statistics", "Favourites", stories 56
//! and 57; grill Q152–Q156, F11): the figures over the identity's own compact outcomes, worked
//! by hand, every part adding up to the draws in the window with the note beside them; and a
//! favourite (a count of cards at one price) placed as one edit, all or nothing.
use edge_table_server::games::mega_ball::statistics::{statistics, NOTE};
use serde_json::{json, Value};

/// A compact outcome (MB-05's shape): twenty balls from `first`, the gilt balls, the best
/// card's lines, and `gilded` when the outcome records it.
fn outcome(first: u8, gilt: &[(u8, u16)], best_lines: u64, gilded: Option<bool>) -> Value {
    let balls: Vec<u8> = (first..first + 20).collect();
    let gilt: Vec<Value> = gilt
        .iter()
        .map(|(number, multiplier)| json!({"number": number, "multiplier": multiplier}))
        .collect();
    let mut outcome = json!({
        "balls": balls,
        "gilt": gilt,
        "winning_cards": 0,
        "lines": best_lines,
        "best_lines": best_lines,
        "capped": false,
    });
    if let Some(gilded) = gilded {
        outcome["gilded"] = json!(gilded);
    }
    outcome
}

/// Three draws, newest first, counted by hand:
/// - A: balls 1–20, gilt 30 ×10, best card 2 lines, gilded;
/// - B: balls 11–30, gilt 33 ×5 and 41 ×25, no line, not gilded;
/// - C: balls 21–40, gilt 50 ×10, best card 7 lines, gilding not recorded.
fn three() -> Vec<Value> {
    vec![
        outcome(1, &[(30, 10)], 2, Some(true)),
        outcome(11, &[(33, 5), (41, 25)], 0, Some(false)),
        outcome(21, &[(50, 10)], 7, None),
    ]
}

fn figures(history: &[Value]) -> Value {
    statistics(history).unwrap_or_else(|e| unreachable!("{e:?}"))
}

#[test]
fn each_numbers_count_is_its_balls_in_the_window_and_they_add_up_to_twenty_a_draw() {
    let stats = figures(&three());
    assert_eq!(stats["spins"], 3, "the draws counted");
    let numbers = &stats["numbers"];
    for (range, count) in [(1..=10, 1), (11..=30, 2), (31..=40, 1), (41..=51, 0)] {
        for n in range {
            assert_eq!(numbers[n.to_string()], count, "number {n}");
        }
    }
    let total: u64 = (1..=51)
        .map(|n| numbers[n.to_string()].as_u64().unwrap_or(0))
        .sum();
    assert_eq!(total, 60, "twenty balls a draw");
    assert_eq!(stats["note"], NOTE);
    assert_eq!(NOTE, "Past draws do not change the next draw.");
}

#[test]
fn hot_five_are_the_most_drawn_latest_first_and_cold_five_the_least_absent_longest_first() {
    let stats = figures(&three());
    // 11–30 came twice; 11–20 last came in the newest draw, so they lead, in number order.
    let hot: Vec<(u64, u64)> = ranked(&stats["hot"]);
    assert_eq!(hot, [(11, 2), (12, 2), (13, 2), (14, 2), (15, 2)]);
    // 41–51 never came: absent longest, in number order.
    assert_eq!(
        ranked(&stats["cold"]),
        [(41, 0), (42, 0), (43, 0), (44, 0), (45, 0)]
    );
}

#[test]
fn cold_numbers_that_came_rank_the_longest_absent_first() {
    // Draw one (newest) has 1–20, draw two 21–40 and draw three (oldest) 32–51: 32–40 came
    // twice and every other number once; of those, 41–51 (only in the oldest draw) are absent
    // longest, then 21–31, then 1–20.
    let history = vec![
        outcome(1, &[(45, 5)], 0, Some(false)),
        outcome(21, &[(5, 5)], 0, Some(false)),
        outcome(32, &[(5, 5)], 0, Some(false)),
    ];
    let stats = figures(&history);
    assert_eq!(
        ranked(&stats["cold"]),
        [(41, 1), (42, 1), (43, 1), (44, 1), (45, 1)]
    );
    assert_eq!(
        ranked(&stats["hot"]),
        [(32, 2), (33, 2), (34, 2), (35, 2), (36, 2)]
    );
}

fn ranked(list: &Value) -> Vec<(u64, u64)> {
    list.as_array()
        .map(|list| {
            list.iter()
                .map(|r| {
                    (
                        r["number"].as_u64().unwrap_or(0),
                        r["count"].as_u64().unwrap_or(0),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn gilt_balls_per_draw_and_each_multiplier_add_up_to_the_draws_and_the_gilt_balls() {
    let stats = figures(&three());
    assert_eq!(stats["gilt"], json!({"one": 2, "two": 1}), "three draws");
    assert_eq!(
        stats["multipliers"],
        json!([
            {"multiplier": 5, "count": 1},
            {"multiplier": 10, "count": 2},
            {"multiplier": 15, "count": 0},
            {"multiplier": 20, "count": 0},
            {"multiplier": 25, "count": 1},
            {"multiplier": 50, "count": 0},
            {"multiplier": 100, "count": 0},
        ]),
        "four gilt balls, in the authored order"
    );
}

#[test]
fn the_best_cards_lines_fall_in_the_pay_tables_steps_and_add_up_to_the_draws() {
    let stats = figures(&three());
    assert_eq!(
        stats["best_lines"],
        json!([
            {"lines": "0", "count": 1},
            {"lines": "1", "count": 0},
            {"lines": "2", "count": 1},
            {"lines": "3", "count": 0},
            {"lines": "4", "count": 0},
            {"lines": "5", "count": 0},
            {"lines": "6+", "count": 1},
        ])
    );
}

#[test]
fn gilding_counts_draws_gilded_plain_and_recorded_before_the_outcome_carried_it() {
    let stats = figures(&three());
    assert_eq!(
        stats["gilding"],
        json!({"gilded": 1, "plain": 1, "unrecorded": 1})
    );
}

#[test]
fn no_draws_have_zero_figures_no_hot_or_cold_and_the_note() {
    let stats = figures(&[]);
    assert_eq!(stats["spins"], 0);
    assert_eq!(stats["hot"], json!([]));
    assert_eq!(stats["cold"], json!([]));
    assert_eq!(
        stats["numbers"].as_object().map(serde_json::Map::len),
        Some(51)
    );
    assert_eq!(stats["gilt"], json!({"one": 0, "two": 0}));
    assert_eq!(
        stats["gilding"],
        json!({"gilded": 0, "plain": 0, "unrecorded": 0})
    );
    assert_eq!(stats["note"], NOTE);
}

#[test]
fn an_outcome_that_is_not_gilt_balls_is_refused_by_name() {
    for foreign in [
        json!({"pocket": "17"}),
        json!({"balls": [1, 2, 3], "gilt": [{"number": 4, "multiplier": 5}], "best_lines": 0}),
        json!({"balls": (1..=20).collect::<Vec<u8>>(), "gilt": [], "best_lines": 0}),
    ] {
        let refused = statistics(std::slice::from_ref(&foreign)).err();
        assert_eq!(
            refused.map(|r| r.rule),
            Some("foreign_outcome".to_owned()),
            "{foreign}"
        );
    }
}

/// Seeded draws from the rule crate's own generator, in the compact outcome's shape. `gilded` is
/// read from the crate's own amounts (a card paid above its unboosted line pay, CR-MB8 item 4);
/// every fourth draw predates the record and carries none.
fn seeded(draws: usize, seed: u64) -> Vec<Value> {
    use craps_terminal::mega_ball::rules::{Generator, LINE_BASE};
    let mut generator = Generator::new(seed);
    (0..draws)
        .map(|i| {
            let cards = (0..3).map(|_| generator.card()).collect();
            let round = generator.round(cards, 20);
            let drawn: Vec<u8> = round
                .balls
                .iter()
                .copied()
                .chain(round.megas.iter().map(|m| m.number))
                .collect();
            let lines: Vec<usize> = round
                .cards
                .iter()
                .map(|card| card.lines(&drawn).len())
                .collect();
            let best = lines.iter().copied().max().unwrap_or(0);
            let gilded = round
                .uncapped_returns()
                .iter()
                .zip(&lines)
                .any(|(gross, n)| {
                    *gross > round.stake_cents * LINE_BASE[(*n).min(LINE_BASE.len() - 1)]
                });
            let gilt: Vec<(u8, u16)> = round
                .megas
                .iter()
                .map(|m| (m.number, m.multiplier))
                .collect();
            let mut outcome = outcome(1, &gilt, best as u64, (i % 4 != 0).then_some(gilded));
            outcome["balls"] = json!(round.balls);
            outcome
        })
        .collect()
}

#[test]
fn over_seeded_draws_every_family_adds_up_to_the_draws_in_the_window() {
    for (draws, seed) in [(1, 7), (50, 11), (500, 13)] {
        let stats = figures(&seeded(draws, seed));
        let n = draws as u64;
        let sum = |list: &Value| -> u64 {
            list.as_array().map_or(0, |l| {
                l.iter().map(|p| p["count"].as_u64().unwrap_or(0)).sum()
            })
        };
        let numbers: u64 = stats["numbers"]
            .as_object()
            .map_or(0, |o| o.values().filter_map(Value::as_u64).sum());
        assert_eq!(stats["spins"], n);
        assert_eq!(numbers, 20 * n, "twenty balls a draw");
        let (one, two) = (
            stats["gilt"]["one"].as_u64().unwrap_or(0),
            stats["gilt"]["two"].as_u64().unwrap_or(0),
        );
        assert_eq!(one + two, n, "one or two gilt balls a draw");
        assert_eq!(sum(&stats["multipliers"]), one + 2 * two, "every gilt ball");
        assert_eq!(sum(&stats["best_lines"]), n);
        let gilding: u64 = stats["gilding"]
            .as_object()
            .map_or(0, |o| o.values().filter_map(Value::as_u64).sum());
        assert_eq!(gilding, n);
        assert_eq!(stats["note"], NOTE);
    }
}

// ---- Favourites: a count of cards at one price, placed as one edit (grill Q155) ----
//
// Placed on server-built fixtures (CR-MB1: the local ledger admits one card), through
// `BallDraw::place_favourite`, which `GameCommand::PlaceFavourite` reaches under CR-MB8.

mod favourite {
    use edge_table_server::{
        game::{GameCommand, GameModule},
        games::mega_ball::BallDraw,
        protocol::{EventBody, PublicBook, Refusal},
    };
    use serde_json::{json, Value};

    const SEED: u64 = 0x6d62_0011;

    fn open(spendable: i64) -> BallDraw {
        BallDraw::fixture(SEED, spendable, |_, _| Ok(()))
    }

    /// A saved book of `count` cards at `price`, as the server keeps it.
    fn saved(count: u32, price: i64) -> PublicBook {
        (1..=count).map(|n| (format!("card-{n}"), price)).collect()
    }

    fn command(table: &mut BallDraw, command: &GameCommand) -> Value {
        let edit = table
            .command(command)
            .unwrap_or_else(|r| unreachable!("{command:?} refused: {r:?}"));
        game_state(&edit.events)
    }

    fn game_state(events: &[EventBody]) -> Value {
        events
            .iter()
            .find_map(|event| match event {
                EventBody::GameState { state, .. } => Some(state.clone()),
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("no state in {events:?}"))
    }

    fn buy(table: &mut BallDraw, price: i64, count: u32) -> Value {
        table
            .command(&GameCommand::SelectChip { value: price })
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        command(
            table,
            &GameCommand::Place {
                target: "cards".into(),
                chips: count,
            },
        )
    }

    fn refused(table: &mut BallDraw, book: &PublicBook) -> Refusal {
        match table.place_favourite(book) {
            Err(refusal) => refusal,
            Ok(edit) => unreachable!("accepted: {edit:?}"),
        }
    }

    #[test]
    fn on_an_empty_book_it_buys_that_many_fresh_cards_at_its_price_as_one_undo_step() {
        let mut table = open(100_000_000);
        let edit = table
            .place_favourite(&saved(10, 50))
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        // The table opens at 0.20; the favourite's 0.50 is selected with it.
        let kinds: Vec<&str> = edit
            .events
            .iter()
            .map(|event| match event {
                EventBody::ChipSelected { .. } => "chip_selected",
                EventBody::BookChanged { .. } => "book_changed",
                EventBody::GameState { .. } => "game_state",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["chip_selected", "book_changed", "game_state"]);
        assert!(edit.events.iter().any(|event| matches!(
            event,
            EventBody::BookChanged { command, total_bet: 500, .. } if command == "place_favourite"
        )));
        let state = game_state(&edit.events);
        assert_eq!(state["price"], 50);
        assert_eq!(state["purchases"], json!([10]));
        assert_eq!(state["cards"].as_array().map(Vec::len), Some(10));

        let undone = command(&mut table, &GameCommand::Undo);
        assert_eq!(
            undone["cards"],
            json!([]),
            "one undo takes the whole favourite back"
        );
        let again = table.command(&GameCommand::Undo).err().map(|r| r.rule);
        assert_eq!(again.as_deref(), Some("nothing_to_undo"));
    }

    #[test]
    fn on_a_book_at_its_price_it_adds_its_cards_and_one_undo_leaves_the_held_ones() {
        let mut table = open(100_000_000);
        let held = buy(&mut table, 20, 2);
        let edit = table
            .place_favourite(&saved(3, 20))
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        let after = game_state(&edit.events);
        assert_eq!(after["purchases"], json!([2, 3]));
        assert_eq!(after["cards"][0], held["cards"][0], "the held cards stay");
        assert_eq!(after["cards"][1], held["cards"][1]);
        let numbers: Vec<&Value> = after["cards"]
            .as_array()
            .map(|cards| cards.iter().map(|c| &c["numbers"]).collect())
            .unwrap_or_default();
        for (i, a) in numbers.iter().enumerate() {
            assert!(
                !numbers[i + 1..].contains(a),
                "fresh layouts, none repeated"
            );
        }
        let undone = command(&mut table, &GameCommand::Undo);
        assert_eq!(undone["cards"], held["cards"]);
    }

    #[test]
    fn it_is_refused_whole_when_a_limit_binds_with_the_limit_named() {
        // The card limit: 395 held and a favourite of ten.
        let mut table = open(100_000_000);
        let held = buy(&mut table, 1, 395);
        let refusal = refused(&mut table, &saved(10, 1));
        assert_eq!(refusal.rule, "card_limit");
        assert!(refusal.reason.contains("400"), "{refusal:?}");
        // The book is as it was: undo takes back the purchase of 395, nothing else.
        let undone = command(&mut table, &GameCommand::Undo);
        assert_eq!(undone["cards"], json!([]));
        assert_eq!(held["cards"].as_array().map(Vec::len), Some(395));

        // The round stake limit, with its live limit.
        let mut table = open(100_000_000);
        let refusal = refused(&mut table, &saved(101, 10_000));
        assert_eq!(refusal.rule, "table_limit");
        assert_eq!(refusal.live_limit, Some(1_000_000));

        // The balance.
        let mut table = open(150);
        let refusal = refused(&mut table, &saved(10, 20));
        assert_eq!(refusal.rule, "insufficient_balance");

        // The house, in the economy's words.
        let mut table = BallDraw::fixture(SEED, 100_000_000, |cards, _| {
            if cards > 4 {
                Err(Refusal::new("A6", "house exposure", None))
            } else {
                Ok(())
            }
        });
        buy(&mut table, 20, 2);
        let refusal = refused(&mut table, &saved(3, 20));
        assert_eq!(refusal.rule, "A6");
        let state = command(&mut table, &GameCommand::Undo);
        assert_eq!(state["cards"], json!([]), "only the two bought were held");
    }

    #[test]
    fn a_refused_favourite_on_an_empty_book_leaves_the_selected_price() {
        let mut table = open(150);
        table
            .command(&GameCommand::SelectChip { value: 5 })
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        refused(&mut table, &saved(10, 20));
        let bought = command(
            &mut table,
            &GameCommand::Place {
                target: "cards".into(),
                chips: 1,
            },
        );
        assert_eq!(bought["price"], 5);
    }

    #[test]
    fn on_cards_held_at_another_price_it_is_refused_with_both_prices() {
        let mut table = open(100_000_000);
        buy(&mut table, 10, 2);
        let refusal = refused(&mut table, &saved(3, 20));
        assert_eq!(refusal.rule, "favourite_price");
        assert!(
            refusal.reason.contains("20") && refusal.reason.contains("10"),
            "{refusal:?}"
        );
    }

    #[test]
    fn a_book_that_is_not_cards_at_one_price_or_is_empty_is_refused() {
        let mut table = open(100_000_000);
        let mut mixed = saved(2, 20);
        mixed.insert("card-3".into(), 10);
        assert_eq!(refused(&mut table, &mixed).rule, "unknown_target");
        let mut other: PublicBook = PublicBook::new();
        other.insert("straight-17".into(), 20);
        assert_eq!(refused(&mut table, &other).rule, "unknown_target");
        assert_eq!(refused(&mut table, &PublicBook::new()).rule, "empty_book");
    }

    #[test]
    fn while_the_cards_draw_it_is_refused_as_bets_closed() {
        let mut table = open(100_000_000);
        buy(&mut table, 20, 1);
        table.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!(refused(&mut table, &saved(3, 20)).rule, "bets_closed");
    }

    #[test]
    fn a_favourite_is_described_by_its_count_of_cards() {
        let table = open(0);
        let facts = table
            .describe_book(&saved(10, 20))
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!((facts.chips, facts.numbers.len()), (10, 0));
    }
}

// ---- One list and one set of figures for the browser and the agent (story 57; CM-23) ----

mod support;

/// Alice's browser socket and MCP session on a fresh funded server, the table open at 0.01.
fn sessions(
    name: &str,
) -> (
    support::Server,
    support::socket::Socket,
    support::reach::Mcp,
) {
    use support::{
        reach::{issue, Mcp},
        serve_with,
        socket::{authority, Socket},
        state_dir,
    };
    let dir = state_dir(name);
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let server = serve_with(&dir, &["--house-donation", "1000000000"]);
    let mut browser = Socket::open(&server.url, &alice).unwrap_or_else(|c| unreachable!("{c:?}"));
    browser.call("open_table", &json!({"game": "mega-ball"}));
    browser.call("select_chip", &json!({"value": 1}));
    let agent = Mcp::open(&authority(&server.url), &alice).unwrap_or_else(|s| unreachable!("{s}"));
    (server, browser, agent)
}

/// A favourite saved in the browser is listed over MCP as the same row ("1 card" at 0.01, no
/// card numbers) and placed there as fresh cards, which the browser's session shows; both read
/// the same statistics.
#[test]
fn the_browser_and_mcp_read_the_same_favourites_and_statistics() {
    let (_server, mut browser, mut agent) = sessions("mb11-favourites");
    browser.call("place", &json!({"target": "cards", "chips": 1}));
    let saved = browser.call("save_favourite", &json!({"name": "One at 0.01"}));
    let favourite = saved["ok"]["favourite"].clone();
    assert_eq!(favourite["chips"], 1, "{saved}");
    assert_eq!(favourite["numbers"], json!([]), "card numbers are not kept");
    assert_eq!(favourite["amount"], 1);
    browser.call("clear", &json!({}));

    let listed = agent.call("favourites", &json!({}));
    assert_eq!(listed["ok"]["favourites"], json!([favourite]));
    let placed = agent.call("place_favourite", &json!({"id": favourite["id"]}));
    assert_eq!(placed["state"]["book"], json!({"card-2": 1}), "{placed}");
    let state = browser.call("state", &json!({}));
    assert_eq!(state["state"]["book"], json!({"card-2": 1}));

    let in_browser = browser.call("statistics", &json!({"window": 50}));
    assert_eq!(in_browser["ok"]["statistics"]["note"], NOTE, "{in_browser}");
    assert_eq!(
        agent.call("statistics", &json!({"window": 50}))["ok"],
        in_browser["ok"]
    );
}

/// The events a call answered with, without their sequence numbers (each server counts its own)
/// and with each card's numbers as their count: a favourite keeps no numbers (grill Q156), so
/// its cards are fresh from each table's own chance.
fn unsequenced(answer: &Value) -> Value {
    let mut events = answer["events"].clone();
    for event in events.as_array_mut().into_iter().flatten() {
        if let Some(object) = event.as_object_mut() {
            object.remove("seq");
        }
        for card in event["state"]["cards"].as_array_mut().into_iter().flatten() {
            card["numbers"] = json!(card["numbers"].as_array().map_or(0, Vec::len));
        }
    }
    events
}

/// A favourite placed in the browser and the same favourite placed over MCP, each on its own
/// fresh table, journal the same edit: one `place_favourite` book change to the same book, with
/// the same state after it.
#[test]
fn a_favourite_placed_over_mcp_and_in_the_browser_journals_the_same() {
    let mut placed = Vec::new();
    for (name, over_mcp) in [("mb44-fav-browser", false), ("mb44-fav-mcp", true)] {
        let (_server, mut browser, mut agent) = sessions(name);
        browser.call("place", &json!({"target": "cards", "chips": 1}));
        let saved = browser.call("save_favourite", &json!({"name": "One at 0.01"}));
        let id = saved["ok"]["favourite"]["id"].clone();
        assert!(id.is_string(), "{saved}");
        browser.call("clear", &json!({}));
        let answer = if over_mcp {
            agent.call("place_favourite", &json!({"id": id}))
        } else {
            browser.call("place_favourite", &json!({"id": id}))
        };
        assert_eq!(answer["state"]["book"], json!({"card-2": 1}), "{answer}");
        placed.push((unsequenced(&answer), answer["state"].clone()));
    }
    let (in_browser, over_mcp) = (&placed[0], &placed[1]);
    assert!(
        in_browser.0.as_array().is_some_and(|events| events
            .iter()
            .any(|e| e["kind"] == "book_changed" && e["command"] == "place_favourite")),
        "{}",
        in_browser.0
    );
    assert_eq!(in_browser.0, over_mcp.0, "the journalled events");
    assert_eq!(in_browser.1["book"], over_mcp.1["book"]);
    assert_eq!(in_browser.1["balance"], over_mcp.1["balance"]);
}

/// After a draw, both transports read one draw's figures: twenty balls, the draw counted as
/// gilded or plain (never unrecorded), and the note.
#[test]
fn after_a_draw_the_browser_and_mcp_read_the_same_figures() {
    let (_server, mut browser, mut agent) = sessions("mb11-statistics");
    browser.call("place", &json!({"target": "cards", "chips": 1}));
    let drawn = browser.call("commit", &json!({}));
    assert!(drawn["ok"].is_object(), "{drawn}");
    let in_browser = browser.call("statistics", &json!({"window": 50}));
    let stats = &in_browser["ok"]["statistics"];
    assert_eq!(stats["spins"], 1, "{in_browser}");
    let twenty: u64 = stats["numbers"]
        .as_object()
        .map_or(0, |o| o.values().filter_map(Value::as_u64).sum());
    assert_eq!(twenty, 20);
    // CR-MB8 item 4: the served outcome records `gilded`, so the draw is gilded or plain.
    let gilding = &stats["gilding"];
    assert_eq!(gilding["unrecorded"], 0, "{in_browser}");
    assert_eq!(
        gilding["gilded"].as_u64().unwrap_or(9) + gilding["plain"].as_u64().unwrap_or(9),
        1,
        "{in_browser}"
    );
    assert_eq!(
        agent.call("statistics", &json!({"window": 50}))["ok"],
        in_browser["ok"]
    );
}

/// The browser's dev-page fixture is these figures over 100 seeded draws, as the server serves
/// them (with the view's `game`, `window` and `history` the server adds); `MB11_WRITE_FIXTURE=1`
/// rewrites it.
#[test]
fn the_browser_fixture_is_the_servers_figures_over_seeded_draws() {
    let history = seeded(100, 0x6d62_0b11);
    let mut served = statistics(&history).unwrap_or_else(|e| unreachable!("{e:?}"));
    served["game"] = json!("mega-ball");
    served["window"] = json!(100);
    served["history"] = json!(history[..12]);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/mega-ball/statistics/fixtures/seeded-100.json");
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&served).unwrap_or_default()
    );
    if std::env::var_os("MB11_WRITE_FIXTURE").is_some() {
        std::fs::write(&path, &text).unwrap_or_else(|e| unreachable!("{e}"));
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), text);
}
