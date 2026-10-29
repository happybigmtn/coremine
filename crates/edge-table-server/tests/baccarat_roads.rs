//! BA-15: the roads engine. Pure functions of the current shoe's public coup outcomes (an
//! unsettled coup included, grill F20): the bead road, the big road, the three derived roads
//! and the statistics. Worked examples are written by hand from the conventional rules; the
//! derived-road worked sequence is the play-by-play on Wizard of Odds, "Baccarat Score Boards"
//! (<https://wizardofodds.com/games/baccarat/history/>, read 2026-10-22).
use craps_terminal::baccarat::rules::{deal, Card, Winner};
use edge_table_server::games::baccarat::{
    roads::{roads, CoupOutcome},
    statistics::statistics,
};
use serde_json::{json, Value};

/// Parses a shoe written one coup per character: `P`, `B`, `T` for a plain coup, lower case
/// for a natural; a following `'` marks a Player pair and `"` a Banker pair.
fn shoe(text: &str) -> Vec<CoupOutcome> {
    let mut out: Vec<CoupOutcome> = Vec::new();
    for ch in text.chars() {
        match ch {
            '\'' => out.last_mut().map_or((), |c| c.player_pair = true),
            '"' => out.last_mut().map_or((), |c| c.banker_pair = true),
            ' ' => {}
            _ => {
                let winner = match ch.to_ascii_uppercase() {
                    'P' => Winner::Player,
                    'B' => Winner::Banker,
                    'T' => Winner::Tie,
                    other => unreachable!("{other}"),
                };
                out.push(CoupOutcome {
                    winner,
                    player_pair: false,
                    banker_pair: false,
                    natural: ch.is_ascii_lowercase(),
                });
            }
        }
    }
    out
}

fn json_of<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or_else(|e| unreachable!("{e}"))
}

/// `(col, row, letter)` for each cell of a grid, in its stored order.
fn cells(road: &Value, letter: &str) -> Vec<(u64, u64, String)> {
    road["cells"]
        .as_array()
        .unwrap_or_else(|| unreachable!("cells"))
        .iter()
        .map(|c| {
            (
                c["col"].as_u64().unwrap_or(u64::MAX),
                c["row"].as_u64().unwrap_or(u64::MAX),
                c[letter].as_str().unwrap_or("-").to_owned(),
            )
        })
        .collect()
}

#[test]
fn bead_road_fills_six_rows_column_by_column_in_coup_order() {
    let r = json_of(&roads(&shoe("PBTPPBB'")));
    let bead = &r["bead"];
    assert_eq!(bead["rows"], 6);
    assert_eq!(bead["columns"], 2);
    assert_eq!(
        cells(bead, "winner"),
        vec![
            (0, 0, "Player".to_owned()),
            (0, 1, "Banker".to_owned()),
            (0, 2, "Tie".to_owned()),
            (0, 3, "Player".to_owned()),
            (0, 4, "Player".to_owned()),
            (0, 5, "Banker".to_owned()),
            (1, 0, "Banker".to_owned()),
        ]
    );
    assert_eq!(bead["cells"][6]["player_pair"], json!(true));
    assert_eq!(bead["cells"][6]["coup"], json!(7));
    assert_eq!(bead["cells"][0]["coup"], json!(1));
}

/// `(col, row, winner, ties)` for each big-road cell.
fn big(text: &str) -> Vec<(u64, u64, String, u64)> {
    let r = json_of(&roads(&shoe(text)));
    r["big"]["cells"]
        .as_array()
        .unwrap_or_else(|| unreachable!("cells"))
        .iter()
        .map(|c| {
            (
                c["col"].as_u64().unwrap_or(u64::MAX),
                c["row"].as_u64().unwrap_or(u64::MAX),
                c["winner"].as_str().unwrap_or("-").to_owned(),
                c["ties"].as_u64().unwrap_or(u64::MAX),
            )
        })
        .collect()
}

fn cell(col: u64, row: u64, winner: &str, ties: u64) -> (u64, u64, String, u64) {
    (col, row, winner.to_owned(), ties)
}

#[test]
fn big_road_starts_a_column_per_streak() {
    assert_eq!(
        big("BBPBBB"),
        vec![
            cell(0, 0, "Banker", 0),
            cell(0, 1, "Banker", 0),
            cell(1, 0, "Player", 0),
            cell(2, 0, "Banker", 0),
            cell(2, 1, "Banker", 0),
            cell(2, 2, "Banker", 0),
        ]
    );
}

#[test]
fn a_tie_after_a_streak_is_a_count_on_its_last_entry() {
    assert_eq!(
        big("BBBTTP"),
        vec![
            cell(0, 0, "Banker", 0),
            cell(0, 1, "Banker", 0),
            cell(0, 2, "Banker", 2),
            cell(1, 0, "Player", 0),
        ]
    );
}

#[test]
fn ties_opening_the_shoe_wait_on_the_first_cell() {
    assert_eq!(big("T"), vec![cell(0, 0, "-", 1)]);
    assert_eq!(
        big("TTPPB"),
        vec![
            cell(0, 0, "Player", 2),
            cell(0, 1, "Player", 0),
            cell(1, 0, "Banker", 0),
        ]
    );
    let r = json_of(&roads(&shoe("T")));
    assert_eq!(r["big"]["cells"][0]["winner"], Value::Null);
    assert_eq!(r["big"]["cells"][0]["coup"], Value::Null);
}

#[test]
fn a_dragon_tail_turns_right_at_the_sixth_row() {
    let mut want: Vec<_> = (0..6).map(|row| cell(0, row, "Banker", 0)).collect();
    want.extend([cell(1, 5, "Banker", 0), cell(2, 5, "Banker", 0)]);
    want.push(cell(1, 0, "Player", 0));
    assert_eq!(big("BBBBBBBB P"), want);
}

#[test]
fn a_dragon_tail_turns_right_above_an_occupied_cell() {
    // The Banker tail occupies (1,5) and (2,5): the six Players under it turn at row 4, and
    // the next Banker streak, under both tails, turns at row 3.
    let all = big("BBBBBBBB PPPPPP BBBBB");
    assert_eq!(
        all[8..],
        [
            cell(1, 0, "Player", 0),
            cell(1, 1, "Player", 0),
            cell(1, 2, "Player", 0),
            cell(1, 3, "Player", 0),
            cell(1, 4, "Player", 0),
            cell(2, 4, "Player", 0),
            cell(2, 0, "Banker", 0),
            cell(2, 1, "Banker", 0),
            cell(2, 2, "Banker", 0),
            cell(2, 3, "Banker", 0),
            cell(3, 3, "Banker", 0),
        ]
    );
    let r = json_of(&roads(&shoe("BBBBBBBB PPPPPP BBBBB")));
    assert_eq!(r["big"]["columns"], 4);
    // The logical place is kept for the derived roads.
    assert_eq!(r["big"]["cells"][13]["streak"], 1);
    assert_eq!(r["big"]["cells"][13]["depth"], 5);
}

#[test]
fn big_road_entries_carry_their_own_coups_pair_dots() {
    let r = json_of(&roads(&shoe("B P'\" B T'")));
    let cells = &r["big"]["cells"];
    assert_eq!(cells[0]["player_pair"], false);
    assert_eq!(cells[1]["player_pair"], true);
    assert_eq!(cells[1]["banker_pair"], true);
    // A tie coup's pair stays on its bead; the big road draws the tie as a count only.
    assert_eq!(cells[2]["player_pair"], false);
    assert_eq!(cells[2]["ties"], 1);
    assert_eq!(r["bead"]["cells"][3]["player_pair"], true);
}

fn cards(ranks: &[u8]) -> Vec<Card> {
    ranks
        .iter()
        .enumerate()
        .map(|(i, &rank)| Card {
            rank,
            suit: u8::try_from(i % 4).unwrap_or(0),
        })
        .collect()
}

#[test]
fn an_outcome_is_read_from_the_crates_dealt_hand() {
    // Dealt P, B, P, B: Player 4+4 (a pair, 8, a natural), Banker 9+K (9, a natural).
    let hand = deal(&mut cards(&[4, 9, 4, 13]).into_iter()).unwrap_or_else(|e| unreachable!("{e}"));
    let o = CoupOutcome::from_hand(&hand);
    assert_eq!(
        o,
        CoupOutcome {
            winner: Winner::Banker,
            player_pair: true,
            banker_pair: false,
            natural: true,
        }
    );
    // Player 2+3, Banker K+K (a pair of kings): nobody has a natural, both draw.
    let hand =
        deal(&mut cards(&[2, 13, 3, 13, 1, 5]).into_iter()).unwrap_or_else(|e| unreachable!("{e}"));
    let o = CoupOutcome::from_hand(&hand);
    assert!(o.banker_pair && !o.player_pair && !o.natural);
}

/// `(col, row, colour initial)` for each mark of a derived road.
fn derived(text: &str, road: &str) -> Vec<(u64, u64, char)> {
    let r = json_of(&roads(&shoe(text)));
    cells(&r[road], "colour")
        .into_iter()
        .map(|(col, row, colour)| (col, row, colour.chars().next().unwrap_or('-')))
        .collect()
}

fn colours(text: &str, road: &str) -> String {
    derived(text, road).into_iter().map(|(_, _, c)| c).collect()
}

/// Wizard of Odds' play-by-play: a big road whose columns hold 1, 1, 2, 1 and 4 entries
/// (A1, B1, C1-C2, D1, E1-E4). Its Big Eye Boy reads A1 red (C1: columns A and B equal),
/// B1 blue (C2), B2 blue (D1), B3 blue (E1), B4 blue (E2), C1 red (E3), C2 red (E4).
const WIZARD: &str = "B P BB P BBBB";

#[test]
fn big_eye_boy_matches_the_worked_play_by_play() {
    assert_eq!(
        derived(WIZARD, "big_eye"),
        vec![
            (0, 0, 'R'),
            (1, 0, 'B'),
            (1, 1, 'B'),
            (1, 2, 'B'),
            (1, 3, 'B'),
            (2, 0, 'R'),
            (2, 1, 'R'),
        ]
    );
    let r = json_of(&roads(&shoe(WIZARD)));
    // Its first mark belongs to the big road's C1, the third coup.
    assert_eq!(r["big_eye"]["cells"][0]["coup"], 3);
}

/// The same big road read two and three columns back, worked by hand from the page's rules
/// ("the same logic as Big Eye Boy" comparing two, then three, columns to the left).
#[test]
fn small_road_and_cockroach_pig_follow_the_same_rule_further_back() {
    // Small: C2 blue (A has no second entry), D1 blue (C 2 vs A 1), E1 red (D 1 = B 1),
    // E2 red (C has a second entry), E3 blue (C ends at its second), E4 red (C ended before).
    assert_eq!(
        derived(WIZARD, "small"),
        vec![
            (0, 0, 'B'),
            (0, 1, 'B'),
            (1, 0, 'R'),
            (1, 1, 'R'),
            (2, 0, 'B'),
            (3, 0, 'R')
        ]
    );
    // Cockroach: D has one entry, so it starts at E1 red (D 1 = A 1), E2 blue (B ends at its
    // first), E3 red, E4 red.
    assert_eq!(
        derived(WIZARD, "cockroach"),
        vec![(0, 0, 'R'), (1, 0, 'B'), (2, 0, 'R'), (2, 1, 'R')]
    );
}

#[test]
fn each_derived_road_starts_at_its_conventional_first_entry() {
    // Big eye: the entry after the first of the second column; else the third column's first.
    assert_eq!(colours("B", "big_eye"), "");
    assert_eq!(colours("B P", "big_eye"), "");
    assert_eq!(colours("B PP", "big_eye"), "B");
    assert_eq!(colours("B P B", "big_eye"), "R");
    // Small: the entry after the first of the third column; else the fourth column's first.
    assert_eq!(colours("B P B", "small"), "");
    assert_eq!(colours("B P BB", "small"), "B");
    assert_eq!(colours("B P B P", "small"), "R");
    // Cockroach: the entry after the first of the fourth column; else the fifth column's first.
    assert_eq!(colours("B P B P", "cockroach"), "");
    assert_eq!(colours("B P B PP", "cockroach"), "B");
    assert_eq!(colours("B P B P B", "cockroach"), "R");
}

#[test]
fn derived_roads_read_the_big_road_as_infinitely_deep_and_skip_ties() {
    // Eight Bankers make a dragon tail; the derived roads still see a column of eight.
    assert_eq!(colours("BBBBBBBB PP", "big_eye"), "R");
    assert_eq!(colours("B T P T B", "big_eye"), "R");
}

#[test]
fn statistics_count_the_shoe() {
    // Seven coups: P, B, B, T (with a Player pair), b (a natural, Banker pair), P, p.
    let s = json_of(&statistics(&shoe("P B B T' b\" P p")));
    assert_eq!(s["coups"], 7);
    assert_eq!(s["player"], json!({"count": 3, "per_mille": 429}));
    assert_eq!(s["banker"], json!({"count": 3, "per_mille": 429}));
    assert_eq!(s["tie"], json!({"count": 1, "per_mille": 143}));
    assert_eq!(s["naturals"], 2);
    assert_eq!(s["player_pairs"], 1);
    assert_eq!(s["banker_pairs"], 1);
    // B B T b is one Banker streak of three: a tie does not break a streak.
    assert_eq!(
        s["longest_streak"],
        json!({"winner": "Banker", "length": 3})
    );
}

#[test]
fn an_empty_shoe_has_no_shares_and_no_streak() {
    let s = json_of(&statistics(&[]));
    assert_eq!(s["coups"], 0);
    assert_eq!(s["player"], json!({"count": 0, "per_mille": 0}));
    assert_eq!(s["longest_streak"], Value::Null);
    // The first streak to reach the longest length is the one reported.
    let s = json_of(&statistics(&shoe("PP BB")));
    assert_eq!(
        s["longest_streak"],
        json!({"winner": "Player", "length": 2})
    );
}

/// A whole eight-deck shoe dealt by the crate, coup by coup, until fewer than six cards remain.
fn dealt_shoe(seed: u64) -> Vec<CoupOutcome> {
    use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
    let mut cards: Vec<Card> = (0..8)
        .flat_map(|_| (0..4).flat_map(|suit| (1..=13).map(move |rank| Card { rank, suit })))
        .collect();
    cards.shuffle(&mut StdRng::seed_from_u64(seed));
    let mut cards = cards.into_iter().peekable();
    let mut out = Vec::new();
    while cards.len() >= 6 {
        let hand = deal(&mut cards).unwrap_or_else(|e| unreachable!("{e}"));
        out.push(CoupOutcome::from_hand(&hand));
    }
    out
}

const SEEDS: std::ops::Range<u64> = 0..200;

#[test]
fn property_the_bead_road_holds_every_outcome_in_order() {
    for seed in SEEDS {
        let shoe = dealt_shoe(seed);
        let r = roads(&shoe);
        assert_eq!(r.bead.cells.len(), shoe.len(), "seed {seed}");
        for (i, (bead, o)) in r.bead.cells.iter().zip(&shoe).enumerate() {
            assert_eq!(
                (bead.col, bead.row, bead.coup),
                (i / 6, i % 6, i + 1),
                "seed {seed}"
            );
            assert_eq!(
                (
                    bead.winner,
                    bead.player_pair,
                    bead.banker_pair,
                    bead.natural
                ),
                (o.winner, o.player_pair, o.banker_pair, o.natural),
                "seed {seed}"
            );
        }
    }
}

#[test]
fn property_big_road_entries_are_the_non_tie_outcomes_on_distinct_cells() {
    for seed in SEEDS {
        let shoe = dealt_shoe(seed);
        let r = roads(&shoe);
        let want: Vec<_> = shoe
            .iter()
            .enumerate()
            .filter(|(_, o)| o.winner != Winner::Tie)
            .map(|(i, o)| (Some(o.winner), Some(i + 1)))
            .collect();
        let got: Vec<_> = r.big.cells.iter().map(|c| (c.winner, c.coup)).collect();
        assert_eq!(got, want, "seed {seed}");
        let ties = shoe.iter().filter(|o| o.winner == Winner::Tie).count();
        assert_eq!(
            r.big.cells.iter().map(|c| c.ties).sum::<usize>(),
            ties,
            "seed {seed}"
        );
        for road in [
            r.big
                .cells
                .iter()
                .map(|c| (c.col, c.row))
                .collect::<Vec<_>>(),
            r.big_eye.cells.iter().map(|c| (c.col, c.row)).collect(),
            r.small.cells.iter().map(|c| (c.col, c.row)).collect(),
            r.cockroach.cells.iter().map(|c| (c.col, c.row)).collect(),
        ] {
            let distinct: std::collections::HashSet<_> = road.iter().collect();
            assert_eq!(
                distinct.len(),
                road.len(),
                "seed {seed}: two marks share a cell"
            );
            assert!(road.iter().all(|&(_, row)| row < 6), "seed {seed}");
        }
    }
}

#[test]
fn property_derived_roads_are_functions_of_the_big_road_alone() {
    for seed in SEEDS {
        let shoe = dealt_shoe(seed);
        let r = roads(&shoe);
        // Strip ties, pairs and naturals: the same big-road streaks give the same derived
        // roads, mark for mark, apart from which coup number each mark belongs to.
        let plain: Vec<CoupOutcome> = shoe
            .iter()
            .filter(|o| o.winner != Winner::Tie)
            .map(|o| CoupOutcome {
                winner: o.winner,
                player_pair: false,
                banker_pair: false,
                natural: false,
            })
            .collect();
        let p = roads(&plain);
        let shape = |road: &edge_table_server::games::baccarat::roads::DerivedRoad| {
            road.cells
                .iter()
                .map(|c| (c.col, c.row, c.colour))
                .collect::<Vec<_>>()
        };
        assert_eq!(shape(&r.big_eye), shape(&p.big_eye), "seed {seed}");
        assert_eq!(shape(&r.small), shape(&p.small), "seed {seed}");
        assert_eq!(shape(&r.cockroach), shape(&p.cockroach), "seed {seed}");
        assert_eq!(roads(&shoe), r, "seed {seed}: not deterministic");
        // Each derived road has one mark per big-road entry from its first entry on.
        assert!(r.big_eye.cells.len() >= r.small.cells.len(), "seed {seed}");
        assert!(
            r.small.cells.len() >= r.cockroach.cells.len(),
            "seed {seed}"
        );
    }
}

/// The acceptance sequences BA-16's roads panel renders and BA-11's journey compares against.
const FIXTURES: [(&str, &str, &str); 9] = [
    ("tie-first", "TTPPB", "Ties open the shoe: two ties wait on the first cell until Player fills it."),
    ("tie-after-streak", "BBBTTP", "Two ties after a Banker streak of three count on its last entry."),
    ("dragon-tail-sixth-row", "BBBBBBBB P", "Eight Bankers turn right at the sixth row."),
    (
        "dragon-tail-occupied-cell",
        "BBBBBBBB PPPPPP BBBBB",
        "Six Players turn right above the Banker tail; the next Bankers turn above both.",
    ),
    ("pairs", "B P'\" B T' b\"", "Pair dots: both pairs on a Player win, a tie's pair on its bead only, a natural Banker pair."),
    (
        "wizard-of-odds-worked",
        "B P BB P BBBB",
        "Wizard of Odds, Baccarat Score Boards: big eye R B B B B R R, small B B R R B R, cockroach R B R R.",
    ),
    ("big-eye-first-entry", "B PP", "Big eye starts at the second entry of the second column."),
    ("small-first-entry", "B P B P", "Small road starts at the fourth column's first entry when the third has one."),
    ("cockroach-first-entry", "B P B P B", "Cockroach starts at the fifth column's first entry when the fourth has one."),
];

/// The opening coups of the seed-7 shoe that BA-16 screenshots.
const PREFIXES: [usize; 3] = [10, 40, 80];

fn fixtures_json() -> String {
    let mut sequences: Vec<Value> = FIXTURES
        .iter()
        .map(|(name, text, about)| {
            let outcomes = shoe(text);
            json!({
                "name": name,
                "about": about,
                "notation": text,
                "outcomes": outcomes,
                "roads": roads(&outcomes),
                "statistics": statistics(&outcomes),
            })
        })
        .collect();
    let outcomes = dealt_shoe(7);
    // BA-16's screenshots of 10, 40 and 80 coups: the same shoe's opening coups, each a whole
    // road computed here, so the browser never cuts a prefix of a grid itself.
    for coups in PREFIXES {
        let opening = &outcomes[..coups];
        sequences.push(json!({
            "name": format!("dealt-shoe-seed-7-first-{coups}"),
            "about": format!("The first {coups} coups of the seed-7 shoe: BA-16's {coups}-coup screenshot."),
            "notation": Value::Null,
            "outcomes": opening,
            "roads": roads(opening),
            "statistics": statistics(opening),
        }));
    }
    sequences.push(json!({
        "name": "dealt-shoe-seed-7",
        "about": "A whole eight-deck shoe dealt by the crate's rules (seed 7): sizes the panel's scrolling.",
        "notation": Value::Null,
        "outcomes": outcomes,
        "roads": roads(&outcomes),
        "statistics": statistics(&outcomes),
    }));
    let doc = json!({
        "generated_by": "cargo test -p edge-table-server --test baccarat_roads the_checked_in_fixtures_are_the_generated_ones",
        "notation": "One coup per letter: P, B, T; lower case a natural; ' a Player pair, \" a Banker pair.",
        "sequences": sequences,
    });
    let mut text = serde_json::to_string_pretty(&doc).unwrap_or_else(|e| unreachable!("{e}"));
    text.push('\n');
    text
}

#[test]
fn the_fixtures_hold_the_panel_screenshot_prefixes() {
    let doc: Value = serde_json::from_str(&fixtures_json()).unwrap_or_else(|e| unreachable!("{e}"));
    let shoe = dealt_shoe(7);
    for coups in PREFIXES {
        let name = format!("dealt-shoe-seed-7-first-{coups}");
        let found = doc["sequences"]
            .as_array()
            .and_then(|s| s.iter().find(|q| q["name"] == name.as_str()))
            .unwrap_or_else(|| unreachable!("{name} missing"));
        assert_eq!(found["roads"], json!(roads(&shoe[..coups])), "{name}");
        assert_eq!(found["statistics"]["coups"], json!(coups), "{name}");
    }
}

#[test]
fn the_checked_in_fixtures_are_the_generated_ones() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/baccarat/validation/roads-fixtures.json"
    );
    let generated = fixtures_json();
    if std::env::var_os("EDGE_WRITE_ARTIFACTS").is_some() {
        std::fs::write(path, &generated).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let checked_in = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        checked_in == generated,
        "{path} is stale: regenerate with EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test baccarat_roads"
    );
}
