//! Touchstone's roads and statistics (GW-11, spec "Statistics, roads and favourites",
//! grill Q150-Q153): pure computations over public outcomes, newest first as the core keeps
//! history. Every expected grid below was drawn by hand on squared paper from the coup string,
//! not recomputed the way the code does.
use edge_table_server::games::golden_wealth_baccarat::boosted::{
    roads::{roads, RoadCoup, Winner},
    statistics::{statistics, CoupFacts},
};
use serde_json::{json, Value};

/// Coups of `shoe` from a string read oldest first: `P`, `B`, `T`; a lowercase letter is a
/// natural; `+` after a coup's letter marks a Player pair, `*` a Banker pair.
fn coups(shoe: u32, script: &str) -> Vec<RoadCoup> {
    let mut out: Vec<RoadCoup> = Vec::new();
    for c in script.chars() {
        match c {
            '+' => {
                out.last_mut()
                    .unwrap_or_else(|| unreachable!("a coup before its pair"))
                    .player_pair = true;
            }
            '*' => {
                out.last_mut()
                    .unwrap_or_else(|| unreachable!("a coup before its pair"))
                    .banker_pair = true;
            }
            ' ' => {}
            letter => out.push(RoadCoup {
                shoe,
                winner: match letter.to_ascii_uppercase() {
                    'P' => Winner::Player,
                    'B' => Winner::Banker,
                    'T' => Winner::Tie,
                    other => unreachable!("not a coup letter: {other}"),
                },
                natural: letter.is_ascii_lowercase(),
                player_pair: false,
                banker_pair: false,
            }),
        }
    }
    out
}

/// History newest first, from shoes given oldest first.
fn history(shoes: &[Vec<RoadCoup>]) -> Vec<RoadCoup> {
    let mut all: Vec<RoadCoup> = shoes.iter().flatten().cloned().collect();
    all.reverse();
    all
}

fn of(history: &[RoadCoup]) -> Value {
    serde_json::to_value(roads(history)).unwrap_or_else(|e| unreachable!("{e}"))
}

/// The big road as `(coup, col, row, winner letter, ties)` for compact hand-drawn fixtures.
fn big(road: &Value) -> Vec<(u64, u64, u64, String, u64)> {
    road["big"]["cells"]
        .as_array()
        .unwrap_or_else(|| unreachable!("cells"))
        .iter()
        .map(|c| {
            (
                c["coup"].as_u64().unwrap_or_else(|| unreachable!("coup")),
                c["col"].as_u64().unwrap_or_else(|| unreachable!("col")),
                c["row"].as_u64().unwrap_or_else(|| unreachable!("row")),
                c["winner"]
                    .as_str()
                    .unwrap_or_else(|| unreachable!("winner"))
                    .to_owned(),
                c["ties"].as_u64().unwrap_or_else(|| unreachable!("ties")),
            )
        })
        .collect()
}

#[test]
fn the_bead_road_fills_six_to_a_column_in_coup_order() {
    let road = of(&history(&[coups(1, "PPBBBTPb+")]));
    assert_eq!(road["shoe"], 1);
    assert_eq!(road["coups"], 8);
    assert_eq!(road["counts"], json!({"player": 3, "banker": 4, "tie": 1}));
    let columns = road["bead"]["columns"]
        .as_array()
        .unwrap_or_else(|| unreachable!("columns"));
    assert_eq!(road["bead"]["rows"], 6);
    assert_eq!(columns.len(), 2);
    let letters: Vec<Vec<&str>> = columns
        .iter()
        .map(|col| {
            col.as_array()
                .unwrap_or_else(|| unreachable!("column"))
                .iter()
                .map(|b| {
                    b["winner"]
                        .as_str()
                        .unwrap_or_else(|| unreachable!("winner"))
                })
                .collect()
        })
        .collect();
    assert_eq!(
        letters,
        vec![
            vec!["player", "player", "banker", "banker", "banker", "tie"],
            vec!["player", "banker"],
        ]
    );
    assert_eq!(
        columns[1][1],
        json!({"coup": 8, "winner": "banker", "natural": true, "player_pair": true, "banker_pair": false})
    );
}

#[test]
fn a_streak_runs_down_one_column_and_a_change_of_side_starts_the_next() {
    let road = of(&history(&[coups(1, "PPPBBP")]));
    assert_eq!(
        big(&road),
        vec![
            (1, 0, 0, "player".into(), 0),
            (2, 0, 1, "player".into(), 0),
            (3, 0, 2, "player".into(), 0),
            (4, 1, 0, "banker".into(), 0),
            (5, 1, 1, "banker".into(), 0),
            (6, 2, 0, "player".into(), 0),
        ]
    );
    assert_eq!(road["big"]["columns"], 3);
    assert_eq!(road["big"]["rows"], 6);
    assert_eq!(road["big"]["leading_ties"], 0);
}

#[test]
fn ties_at_the_shoe_start_wait_for_the_first_cell_and_mid_streak_ties_mark_the_last_entry() {
    // T T P T P B T T B: two leading ties, a tie inside the Player streak, two after a Banker.
    let road = of(&history(&[coups(1, "TTPTPBTTB")]));
    assert_eq!(road["big"]["leading_ties"], 2);
    assert_eq!(
        big(&road),
        vec![
            (3, 0, 0, "player".into(), 1),
            (5, 0, 1, "player".into(), 0),
            (6, 1, 0, "banker".into(), 2),
            (9, 1, 1, "banker".into(), 0),
        ]
    );
    assert_eq!(road["counts"], json!({"player": 2, "banker": 2, "tie": 5}));
    assert_eq!(road["bead"]["columns"][0][0]["winner"], "tie");
}

#[test]
fn a_shoe_of_only_ties_has_no_big_road_cell_yet() {
    let road = of(&history(&[coups(1, "TT")]));
    assert_eq!(road["big"]["leading_ties"], 2);
    assert_eq!(road["big"]["cells"], json!([]));
    assert_eq!(road["big"]["columns"], 0);
    assert_eq!(road["coups"], 2);
}

#[test]
fn a_streak_longer_than_six_turns_right_as_a_dragon_tail() {
    // Eight Bankers, seven Players, a Banker. The Bankers fill column 0 and tail along row 5;
    // the Players meet that tail at (1, 5) and turn right along row 4.
    let road = of(&history(&[coups(1, "BBBBBBBB PPPPPPP B")]));
    assert_eq!(
        big(&road),
        vec![
            (1, 0, 0, "banker".into(), 0),
            (2, 0, 1, "banker".into(), 0),
            (3, 0, 2, "banker".into(), 0),
            (4, 0, 3, "banker".into(), 0),
            (5, 0, 4, "banker".into(), 0),
            (6, 0, 5, "banker".into(), 0),
            (7, 1, 5, "banker".into(), 0),
            (8, 2, 5, "banker".into(), 0),
            (9, 1, 0, "player".into(), 0),
            (10, 1, 1, "player".into(), 0),
            (11, 1, 2, "player".into(), 0),
            (12, 1, 3, "player".into(), 0),
            (13, 1, 4, "player".into(), 0),
            (14, 2, 4, "player".into(), 0),
            (15, 3, 4, "player".into(), 0),
            (16, 2, 0, "banker".into(), 0),
        ]
    );
    assert_eq!(road["big"]["columns"], 4);
}

#[test]
fn nested_tails_never_overlap_and_a_blocked_start_moves_to_the_next_free_column() {
    // Six streaks, each tail one row higher than the last, until the sixth (four Players)
    // tails along row 0 from (5, 0) to (8, 0); the seventh streak's natural start (6, 0) is
    // taken, so it opens at the first free top cell, column 9.
    let script = "BBBBBBBB PPPPPPPP BBBBBBB PPPPPP BBBBB PPPP B";
    let road = of(&history(&[coups(1, script)]));
    let cells = big(&road);
    let mut seen = std::collections::BTreeSet::new();
    for (coup, col, row, _, _) in &cells {
        assert!(
            seen.insert((*col, *row)),
            "coup {coup} overlaps at ({col}, {row})"
        );
    }
    assert_eq!(
        cells[cells.len() - 5..].to_vec(),
        vec![
            (35, 5, 0, "player".into(), 0),
            (36, 6, 0, "player".into(), 0),
            (37, 7, 0, "player".into(), 0),
            (38, 8, 0, "player".into(), 0),
            (39, 9, 0, "banker".into(), 0),
        ]
    );
    assert_eq!(road["big"]["columns"], 10);
}

#[test]
fn a_new_shoe_clears_the_roads_and_counts_from_its_first_coup() {
    let road = of(&history(&[coups(1, "PPBBBPT"), coups(2, "TB")]));
    assert_eq!(road["shoe"], 2);
    assert_eq!(road["coups"], 2);
    assert_eq!(road["counts"], json!({"player": 0, "banker": 1, "tie": 1}));
    assert_eq!(road["big"]["leading_ties"], 1);
    assert_eq!(big(&road), vec![(2, 0, 0, "banker".into(), 0)]);
    assert_eq!(
        road["bead"]["columns"]
            .as_array()
            .unwrap_or_else(|| unreachable!("columns"))
            .len(),
        1
    );
}

#[test]
fn before_the_first_coup_the_roads_are_empty() {
    let road = of(&[]);
    assert_eq!(road["shoe"], Value::Null);
    assert_eq!(road["coups"], 0);
    assert_eq!(road["bead"], json!({"rows": 6, "columns": []}));
    assert_eq!(
        road["big"],
        json!({"rows": 6, "columns": 0, "leading_ties": 0, "cells": []})
    );
}

/// A coup for the statistics fixtures: its road facts, the hallmarked dealt cards in each hand
/// and the winning target's compound mark (`charges` of the winner, the Tie's on a tie); its
/// number since the table opened is set by [`opened`].
fn fact(
    road: RoadCoup,
    player_charged: u32,
    banker_charged: u32,
    winning_charge: u32,
) -> CoupFacts {
    CoupFacts {
        road,
        player_charged,
        banker_charged,
        winning_charge,
        coup: 0,
    }
}

/// Numbers `coups` (oldest first) from 1 as one opening of the table deals them.
fn opened(mut coups: Vec<CoupFacts>) -> Vec<CoupFacts> {
    for (n, coup) in coups.iter_mut().enumerate() {
        coup.coup = u32::try_from(n + 1).unwrap_or(u32::MAX);
    }
    coups
}

fn one(shoe: u32, script: &str) -> RoadCoup {
    coups(shoe, script).remove(0)
}

#[test]
fn statistics_count_the_session_and_draw_the_current_shoe() {
    // Oldest first, counted by hand:
    //   1 shoe 1  Player natural, Player pair; one Player hallmark, Player x2      hallmarked
    //   2 shoe 1  Banker, Banker pair; two Player hallmarks, Banker x1             2 tarnished
    //   3 shoe 1  Tie; one hallmark in each hand, Tie x9                          both on the Tie
    //   4 shoe 2  Banker natural; one Banker hallmark, Banker x5                   hallmarked
    //   5 shoe 2  Player; no hallmark, Player x1
    let mut session = opened(vec![
        fact(one(1, "p+"), 1, 0, 2),
        fact(one(1, "B*"), 2, 0, 1),
        fact(one(1, "T"), 1, 1, 9),
        fact(one(2, "b"), 0, 1, 5),
        fact(one(2, "P"), 0, 0, 1),
    ]);
    session.reverse();
    let stats = serde_json::to_value(statistics(&session)).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(stats["coups"], 5);
    assert_eq!(stats["wins"], json!({"player": 2, "banker": 2, "tie": 1}));
    assert_eq!(stats["naturals"], 2);
    assert_eq!(stats["pairs"], json!({"player": 1, "banker": 1}));
    assert_eq!(
        stats["charges"],
        json!({"struck": 6, "winning": 4, "lost": 2})
    );
    assert_eq!(stats["charged_coups"], 3);
    assert_eq!(stats["highest_winning_mark"], 9);
    assert_eq!(stats["roads"]["shoe"], 2);
    assert_eq!(stats["roads"]["coups"], 2);
    assert_eq!(stats["roads"]["charged"], json!([1]));
}

#[test]
fn a_session_without_a_hallmarked_winner_has_no_highest_mark() {
    let stats = serde_json::to_value(statistics(&[fact(one(1, "B"), 1, 0, 1)]))
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(
        stats["charges"],
        json!({"struck": 1, "winning": 0, "lost": 1})
    );
    assert_eq!(stats["charged_coups"], 0);
    assert_eq!(stats["highest_winning_mark"], Value::Null);
    assert_eq!(stats["roads"]["charged"], json!([]));
}
