//! Public-outcome road fixtures (LB-11/Q98). Columns contain six rows.
use edge_table_server::games::lightning_baccarat::roads::{
    bead_road, big_road, big_road_latest, RoadEntry, RoadGrid, Winner,
};
use serde::Deserialize;
use Winner::{Banker as B, Player as P, Tie as T};

#[expect(
    clippy::unnecessary_wraps,
    reason = "fixtures compare occupied cells beside empty cells"
)]
fn entry(winner: Winner, ties: u64) -> Option<RoadEntry> {
    Some(RoadEntry { winner, ties })
}

fn occupied(grid: &RoadGrid) -> Vec<(usize, usize, Winner, u64)> {
    grid.iter()
        .enumerate()
        .flat_map(|(column, rows)| {
            assert_eq!(rows.len(), 6);
            rows.iter().enumerate().filter_map(move |(row, cell)| {
                cell.as_ref()
                    .map(|cell| (column, row, cell.winner, cell.ties))
            })
        })
        .collect()
}

#[test]
fn empty_history_has_empty_roads() {
    assert!(bead_road(&[]).is_empty());
    assert!(big_road(&[]).is_empty());
}

#[test]
fn bead_road_keeps_every_coup_in_chronological_six_row_columns() {
    let road = bead_road(&[P, B, T, P, P, B, T, B]);
    assert_eq!(
        road,
        vec![
            vec![
                entry(P, 0),
                entry(B, 0),
                entry(T, 0),
                entry(P, 0),
                entry(P, 0),
                entry(B, 0)
            ],
            vec![entry(T, 0), entry(B, 0), None, None, None, None],
        ]
    );
}

#[test]
fn big_road_starts_a_column_per_streak_without_counting_ties_as_a_streak() {
    assert_eq!(
        occupied(&big_road(&[P, P, B, B, B, P, B])),
        vec![
            (0, 0, P, 0),
            (0, 1, P, 0),
            (1, 0, B, 0),
            (1, 1, B, 0),
            (1, 2, B, 0),
            (2, 0, P, 0),
            (3, 0, B, 0),
        ]
    );
}

#[test]
fn leading_ties_mark_the_first_winner_and_mid_streak_ties_mark_the_last_entry() {
    assert_eq!(
        occupied(&big_road(&[T, T, P, T, P, T, T, B, T])),
        vec![(0, 0, P, 3), (0, 1, P, 2), (1, 0, B, 1)]
    );
}

#[test]
fn a_tie_only_shoe_keeps_a_first_cell_mark_until_a_side_wins() {
    assert_eq!(occupied(&big_road(&[T, T, T])), vec![(0, 0, T, 3)]);
    assert_eq!(occupied(&big_road(&[T, T, T, B])), vec![(0, 0, B, 3)]);
}

#[test]
fn dragon_tail_turns_right_at_row_six_and_the_next_streak_starts_at_the_top() {
    assert_eq!(
        occupied(&big_road(&[P, P, P, P, P, P, P, P, T, B, B])),
        vec![
            (0, 0, P, 0),
            (0, 1, P, 0),
            (0, 2, P, 0),
            (0, 3, P, 0),
            (0, 4, P, 0),
            (0, 5, P, 0),
            (1, 0, B, 0),
            (1, 1, B, 0),
            (1, 5, P, 0),
            (2, 5, P, 1),
        ]
    );
}

#[test]
fn colliding_with_a_previous_tail_turns_right_without_overwriting_it() {
    let history = [P, P, P, P, P, P, P, P, P, B, B, B, B, B, B, B, T, P];
    assert_eq!(
        occupied(&big_road(&history)),
        vec![
            (0, 0, P, 0),
            (0, 1, P, 0),
            (0, 2, P, 0),
            (0, 3, P, 0),
            (0, 4, P, 0),
            (0, 5, P, 0),
            (1, 0, B, 0),
            (1, 1, B, 0),
            (1, 2, B, 0),
            (1, 3, B, 0),
            (1, 4, B, 0),
            (1, 5, P, 0),
            (2, 0, P, 0),
            (2, 4, B, 0),
            (2, 5, P, 0),
            (3, 4, B, 1),
            (3, 5, P, 0),
        ]
    );
}

#[test]
fn once_a_tail_turns_it_stays_horizontal_even_when_the_row_below_is_free() {
    let history = [P, P, P, P, P, P, P, P, B, B, B, B, B, B, B, B];
    let road = big_road(&history);
    assert_eq!(road[4][4], entry(B, 0));
    assert_eq!(road[3][5], None);
    assert_eq!(road[4][5], None);
    assert_eq!(occupied(&road).len(), history.len());
}

#[test]
fn a_tail_on_the_top_row_moves_the_next_streak_past_occupied_columns() {
    let mut history = Vec::new();
    for (winner, length) in [(P, 12), (B, 11), (P, 10), (B, 9), (P, 8), (B, 7)] {
        history.extend(std::iter::repeat_n(winner, length));
    }
    history.extend([P, P, T]);
    let road = big_road(&history);
    for column in &road[5..12] {
        assert_eq!(column[0], entry(B, 0));
    }
    assert_eq!(road[12][0], entry(P, 0));
    assert_eq!(road[12][1], entry(P, 1));
    assert_eq!(road.len(), 13);
    assert_eq!(occupied(&road).len(), 59);
    assert_eq!(occupied(&road).iter().map(|cell| cell.3).sum::<u64>(), 1);
}

#[test]
fn serialized_cells_keep_the_public_winner_words_and_tie_count() {
    let road = big_road(&[P, T, B]);
    assert_eq!(
        serde_json::to_value(road)
            .unwrap_or_else(|error| unreachable!("serialize public road: {error}")),
        serde_json::json!([
            [{"winner": "player", "ties": 1}, null, null, null, null, null],
            [{"winner": "banker", "ties": 0}, null, null, null, null, null],
        ])
    );
}

#[derive(Deserialize)]
struct Fixture {
    name: String,
    winners: Vec<Winner>,
    bead: Vec<(usize, usize, Winner, u64)>,
    big: Vec<(usize, usize, Winner, u64)>,
}

fn expected(cells: &[(usize, usize, Winner, u64)]) -> RoadGrid {
    let mut grid = vec![vec![None; 6]; cells.iter().map(|cell| cell.0 + 1).max().unwrap_or(0)];
    for &(column, row, winner, ties) in cells {
        assert!(grid[column][row].is_none(), "fixture cell repeated");
        grid[column][row] = Some(RoadEntry { winner, ties });
    }
    grid
}

#[test]
fn roads_match_the_public_winner_fixtures() {
    let fixtures: Vec<Fixture> =
        serde_json::from_str(include_str!("../fixtures/lightning-baccarat/roads.json"))
            .unwrap_or_else(|error| unreachable!("{error}"));
    for fixture in fixtures {
        assert_eq!(
            bead_road(&fixture.winners),
            expected(&fixture.bead),
            "{} bead",
            fixture.name
        );
        assert_eq!(
            big_road(&fixture.winners),
            expected(&fixture.big),
            "{} big",
            fixture.name
        );
    }
}

#[test]
fn roads_retain_every_coup_for_all_short_public_winner_sequences() {
    let sides = [Winner::Player, Winner::Banker, Winner::Tie];
    for encoded in 0..3_usize.pow(8) {
        let mut remaining = encoded;
        let winners: Vec<_> = (0..8)
            .map(|_| {
                let winner = sides[remaining % 3];
                remaining /= 3;
                winner
            })
            .collect();
        let beads: Vec<_> = bead_road(&winners)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.winner)
            .collect();
        assert_eq!(beads, winners);
        let entries: Vec<_> = big_road(&winners).into_iter().flatten().flatten().collect();
        for side in [Winner::Player, Winner::Banker] {
            assert_eq!(
                entries.iter().filter(|entry| entry.winner == side).count(),
                winners.iter().filter(|&&winner| winner == side).count(),
                "{winners:?}"
            );
        }
        let ties = winners
            .iter()
            .filter(|&&winner| winner == Winner::Tie)
            .count();
        assert_eq!(
            entries.iter().map(|entry| entry.ties).sum::<u64>(),
            u64::try_from(ties).unwrap_or_else(|error| unreachable!("{error}")),
            "{winners:?}"
        );
    }
}

// Codex 52567b12 (LB-CX9): the browser must keep the latest entry in view, so the server says where it is.
#[test]
fn the_latest_big_road_cell_is_where_the_newest_result_or_its_ties_stand() {
    assert_eq!(big_road_latest(&[]), None);
    assert_eq!(big_road_latest(&[T, T]), Some((0, 0)), "ties alone mark the first cell");
    assert_eq!(big_road_latest(&[P, P, T]), Some((0, 1)), "a tie marks the side's latest entry");
    assert_eq!(big_road_latest(&[P, B, B, B]), Some((1, 2)));
}

#[test]
fn after_a_dragon_tail_the_latest_cell_is_back_in_an_early_column() {
    let mut winners = vec![P; 33];
    winners.push(B);
    // six down column 0, then 27 more along row five to column 27; the Banker starts column 1
    assert_eq!(big_road_latest(&winners), Some((1, 0)));
    assert_eq!(big_road(&winners).len(), 28);
    winners.push(T);
    assert_eq!(big_road_latest(&winners), Some((1, 0)), "a tie stays on that entry");
    winners.push(B);
    assert_eq!(big_road_latest(&winners), Some((1, 1)));
}
