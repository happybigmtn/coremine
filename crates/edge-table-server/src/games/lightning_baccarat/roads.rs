//! Pure roads from public winners, independent of wagers, cards and the rule crate.
//!
//! LB-11/Q98: six-row bead chronology and a big-road column per streak, with ties
//! marked on the latest entry and dragon tails turning right at the bottom or a
//! collision. Kit candidate (grill F11); extraction waits for a second consumer.
use serde::{Deserialize, Serialize};

const ROWS: usize = 6;

/// A public coup's winning side, as reported by the outcome.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Winner {
    Player,
    Banker,
    Tie,
}

/// One occupied road cell. In the big road, ties mark a side's latest entry.
/// Ties before the shoe's first Player or Banker decision mark the first cell, which
/// reads `Tie` (tie marks on an empty cell) until the first side wins; that result then
/// takes the same cell and keeps the marks (builder decision, LB-11, 2026-10-22).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RoadEntry {
    pub winner: Winner,
    pub ties: u64,
}

/// Columns, each containing six rows, with unoccupied cells represented by `None`.
pub type RoadGrid = Vec<Vec<Option<RoadEntry>>>;

/// Every coup in chronological order, down six rows and then into the next column.
#[must_use]
pub fn bead_road(winners: &[Winner]) -> RoadGrid {
    winners
        .chunks(ROWS)
        .map(|coups| {
            let mut column = vec![None; ROWS];
            for (row, winner) in coups.iter().enumerate() {
                column[row] = Some(RoadEntry {
                    winner: *winner,
                    ties: 0,
                });
            }
            column
        })
        .collect()
}

/// Winning-side streaks, with ties attached to the last entry. Leading ties mark
/// the first cell and remain there when the first winning side is known.
#[must_use]
pub fn big_road(winners: &[Winner]) -> RoadGrid {
    big_road_with_latest(winners).0
}

/// Where the newest result (or the ties marking it) stands in the big road as `(column,
/// row)`: after a dragon tail this is an earlier column than the grid's last. `None` before
/// the shoe's first coup. A view too narrow for the grid keeps this cell in sight.
#[must_use]
pub fn big_road_latest(winners: &[Winner]) -> Option<(usize, usize)> {
    big_road_with_latest(winners).1
}

fn big_road_with_latest(winners: &[Winner]) -> (RoadGrid, Option<(usize, usize)>) {
    let mut grid = RoadGrid::new();
    let mut latest: Option<(Winner, usize, usize)> = None;
    let mut streak_column = 0;
    let mut tail = false;
    let mut leading_ties = 0;

    for &winner in winners {
        if winner == Winner::Tie {
            if let Some((_, column, row)) = latest {
                if let Some(entry) = &mut grid[column][row] {
                    entry.ties += 1;
                }
            } else {
                leading_ties += 1;
                put(&mut grid, 0, 0, Winner::Tie, leading_ties);
            }
            continue;
        }

        let (column, row) = match latest {
            None => (0, 0),
            Some((previous, column, row)) if previous == winner => {
                if !tail && row + 1 < ROWS && !occupied(&grid, column, row + 1) {
                    (column, row + 1)
                } else {
                    tail = true;
                    let mut next_column = column + 1;
                    while occupied(&grid, next_column, row) {
                        next_column += 1;
                    }
                    (next_column, row)
                }
            }
            Some(_) => {
                streak_column += 1;
                while occupied(&grid, streak_column, 0) {
                    streak_column += 1;
                }
                tail = false;
                (streak_column, 0)
            }
        };
        put(&mut grid, column, row, winner, leading_ties);
        leading_ties = 0;
        latest = Some((winner, column, row));
    }
    let at = latest.map(|(_, column, row)| (column, row)).or((leading_ties > 0).then_some((0, 0)));
    (grid, at)
}

fn occupied(grid: &RoadGrid, column: usize, row: usize) -> bool {
    grid.get(column).is_some_and(|column| column[row].is_some())
}

fn put(grid: &mut RoadGrid, column: usize, row: usize, winner: Winner, ties: u64) {
    if column >= grid.len() {
        grid.resize_with(column + 1, || vec![None; ROWS]);
    }
    grid[column][row] = Some(RoadEntry { winner, ties });
}
