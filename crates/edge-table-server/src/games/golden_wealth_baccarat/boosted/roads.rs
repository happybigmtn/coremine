//! The roads (grill Q152-Q153): the current shoe's bead road and big road, computed by
//! the server from public outcomes and returned as grids, so an agent reads what the browser
//! draws. Written game-free: it reads only `{shoe, winner, natural, player_pair, banker_pair}`,
//! so the integrator's extraction can take it with the boosted core for any table that deals
//! a Player and a Banker hand.
//! Derived roads (big eye, small, cockroach), mode cycling and prediction are out of scope.
use serde::Serialize;

/// Rows of both roads: six to a column.
pub const ROWS: usize = 6;

/// Which side won a coup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Winner {
    Player,
    Banker,
    Tie,
}

/// The five public facts of a coup the roads read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RoadCoup {
    pub shoe: u32,
    pub winner: Winner,
    pub natural: bool,
    pub player_pair: bool,
    pub banker_pair: bool,
}

/// One bead: a coup as the bead road draws it. `coup` counts from 1 within the shoe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Bead {
    pub coup: u32,
    pub winner: Winner,
    pub natural: bool,
    pub player_pair: bool,
    pub banker_pair: bool,
}

/// The bead road: one bead per coup, ties included, filled down each column of [`ROWS`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BeadRoad {
    pub rows: usize,
    pub columns: Vec<Vec<Bead>>,
}

/// One cell of the big road: a Player or Banker coup at grid `(col, row)`, with the ties
/// dealt after it before the next Player or Banker coup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BigCell {
    pub coup: u32,
    pub col: usize,
    pub row: usize,
    pub winner: Winner,
    pub ties: u32,
    pub natural: bool,
    pub player_pair: bool,
    pub banker_pair: bool,
}

/// The big road: a column per streak of Player or Banker; `leading_ties` are the ties dealt
/// before the shoe's first Player or Banker coup (drawn on its first cell).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BigRoad {
    pub rows: usize,
    pub columns: usize,
    pub leading_ties: u32,
    pub cells: Vec<BigCell>,
}

/// Wins by side in the shoe.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub player: u32,
    pub banker: u32,
    pub tie: u32,
}

/// The current shoe's roads; `shoe` is `None` before the first coup.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Roads {
    pub shoe: Option<u32>,
    pub coups: u32,
    pub counts: Counts,
    pub bead: BeadRoad,
    pub big: BigRoad,
}

/// The roads of the newest shoe in `history` (newest first, as the core keeps it).
#[must_use]
pub fn roads(history: &[RoadCoup]) -> Roads {
    let Some(shoe) = history.first().map(|c| c.shoe) else {
        return Roads {
            bead: BeadRoad {
                rows: ROWS,
                columns: Vec::new(),
            },
            big: BigRoad {
                rows: ROWS,
                ..BigRoad::default()
            },
            ..Roads::default()
        };
    };
    let mut current: Vec<&RoadCoup> = history.iter().take_while(|c| c.shoe == shoe).collect();
    current.reverse();
    let beads: Vec<Bead> = current
        .iter()
        .zip(1..)
        .map(|(c, coup)| Bead {
            coup,
            winner: c.winner,
            natural: c.natural,
            player_pair: c.player_pair,
            banker_pair: c.banker_pair,
        })
        .collect();
    let mut counts = Counts::default();
    for bead in &beads {
        match bead.winner {
            Winner::Player => counts.player += 1,
            Winner::Banker => counts.banker += 1,
            Winner::Tie => counts.tie += 1,
        }
    }
    Roads {
        shoe: Some(shoe),
        coups: u32::try_from(beads.len()).unwrap_or(u32::MAX),
        counts,
        big: big_road(&beads),
        bead: BeadRoad {
            rows: ROWS,
            columns: beads.chunks(ROWS).map(<[Bead]>::to_vec).collect(),
        },
    }
}

/// Lays the shoe's beads (oldest first) on the big road. A streak runs down its column; when
/// the next cell down is off the grid or taken, it turns right along its row (the dragon tail)
/// and keeps going right. A new streak opens on the top row one column right of the last
/// streak's opening, or further right when that top cell is taken by a tail.
fn big_road(beads: &[Bead]) -> BigRoad {
    let mut road = BigRoad {
        rows: ROWS,
        ..BigRoad::default()
    };
    let mut taken = std::collections::BTreeSet::new();
    let mut start: Option<usize> = None;
    let mut tailing = false;
    for bead in beads {
        if bead.winner == Winner::Tie {
            match road.cells.last_mut() {
                Some(last) => last.ties += 1,
                None => road.leading_ties += 1,
            }
            continue;
        }
        let (col, row) = match road.cells.last() {
            Some(last) if last.winner == bead.winner => {
                if !tailing && last.row + 1 < ROWS && !taken.contains(&(last.col, last.row + 1)) {
                    (last.col, last.row + 1)
                } else {
                    tailing = true;
                    (last.col + 1, last.row)
                }
            }
            _ => {
                let mut col = start.map_or(0, |s| s + 1);
                while taken.contains(&(col, 0)) {
                    col += 1;
                }
                start = Some(col);
                tailing = false;
                (col, 0)
            }
        };
        taken.insert((col, row));
        road.columns = road.columns.max(col + 1);
        road.cells.push(BigCell {
            coup: bead.coup,
            col,
            row,
            winner: bead.winner,
            ties: 0,
            natural: bead.natural,
            player_pair: bead.player_pair,
            banker_pair: bead.banker_pair,
        });
    }
    road
}
