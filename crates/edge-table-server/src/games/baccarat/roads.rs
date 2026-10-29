//! The roads (grill Q166-Q172): the bead road, the big road and the three derived roads of the
//! current shoe, as pure functions of its public coup outcomes in deal order.
use craps_terminal::baccarat::rules::{payout, Bet, Hand, Winner};
use serde::{Deserialize, Serialize};

/// Every road is six rows deep.
pub const ROWS: usize = 6;

/// One coup's public outcome: what the dealt cards already showed everyone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoupOutcome {
    pub winner: Winner,
    pub player_pair: bool,
    pub banker_pair: bool,
    pub natural: bool,
}

impl CoupOutcome {
    /// Reads a dealt hand through the crate: its winner and natural, and its pairs as the
    /// crate's Player Pair and Banker Pair bets settle them. No rule is restated here.
    #[must_use]
    pub fn from_hand(hand: &Hand) -> Self {
        let wins = |bet| payout(bet, hand, false).0 .0 > 0;
        Self {
            winner: hand.winner,
            player_pair: wins(Bet::PlayerPair),
            banker_pair: wins(Bet::BankerPair),
            natural: hand.natural,
        }
    }
}

/// One bead per coup: column by column, six rows each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bead {
    pub col: usize,
    pub row: usize,
    /// The coup's number in the shoe, from 1.
    pub coup: usize,
    pub winner: Winner,
    pub player_pair: bool,
    pub banker_pair: bool,
    pub natural: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeadRoad {
    pub rows: usize,
    pub columns: usize,
    pub cells: Vec<Bead>,
}

/// One big-road entry: a non-tie coup, with the ties that followed it as a count. When the
/// shoe opens with ties the first cell holds them with no winner until the first non-tie coup
/// fills it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BigRoadCell {
    pub col: usize,
    pub row: usize,
    /// The streak (logical column, from 0) this entry belongs to.
    pub streak: usize,
    /// The entry's place in its streak (logical row, from 0); beyond 5 or after a turn it
    /// differs from `row` because the entry runs along a dragon tail.
    pub depth: usize,
    /// `Player` or `Banker`; `None` only for ties opening the shoe.
    pub winner: Option<Winner>,
    /// The coup's number in the shoe; `None` only for ties opening the shoe.
    pub coup: Option<usize>,
    pub ties: usize,
    pub player_pair: bool,
    pub banker_pair: bool,
    pub natural: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BigRoad {
    pub rows: usize,
    pub columns: usize,
    pub cells: Vec<BigRoadCell>,
}

/// A derived-road mark. The colours are the convention's names and say nothing about Player
/// or Banker: red where the big road repeats its pattern, blue where it breaks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Colour {
    Red,
    Blue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedCell {
    pub col: usize,
    pub row: usize,
    pub colour: Colour,
    /// The coup whose big-road entry produced this mark.
    pub coup: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedRoad {
    pub rows: usize,
    pub columns: usize,
    pub cells: Vec<DerivedCell>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roads {
    pub bead: BeadRoad,
    pub big: BigRoad,
    /// Compares each big-road entry with the column one back.
    pub big_eye: DerivedRoad,
    /// Two columns back.
    pub small: DerivedRoad,
    /// Three columns back.
    pub cockroach: DerivedRoad,
}

fn bead_road(outcomes: &[CoupOutcome]) -> BeadRoad {
    let cells: Vec<Bead> = outcomes
        .iter()
        .enumerate()
        .map(|(i, o)| Bead {
            col: i / ROWS,
            row: i % ROWS,
            coup: i + 1,
            winner: o.winner,
            player_pair: o.player_pair,
            banker_pair: o.banker_pair,
            natural: o.natural,
        })
        .collect();
    BeadRoad {
        rows: ROWS,
        columns: outcomes.len().div_ceil(ROWS),
        cells,
    }
}

/// Places entries given as `(streak, depth)` in deal order on a six-row grid. A streak starts
/// at the top of the column after the previous streak's first column (further right while that
/// top cell is taken) and runs down; at the sixth row or above an occupied cell it turns right
/// and runs along that row, the dragon tail.
fn place(entries: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut taken = std::collections::HashSet::new();
    let mut placed: Vec<(usize, usize)> = Vec::with_capacity(entries.len());
    let mut start: Option<usize> = None;
    let mut turned = false;
    for &(_, depth) in entries {
        let at = match placed.last() {
            Some(&(col, row)) if depth > 0 => {
                if !turned && row + 1 < ROWS && !taken.contains(&(col, row + 1)) {
                    (col, row + 1)
                } else {
                    turned = true;
                    let mut next = col + 1;
                    while taken.contains(&(next, row)) {
                        next += 1;
                    }
                    (next, row)
                }
            }
            _ => {
                turned = false;
                let mut col = start.map_or(0, |s| s + 1);
                while taken.contains(&(col, 0)) {
                    col += 1;
                }
                start = Some(col);
                (col, 0)
            }
        };
        taken.insert(at);
        placed.push(at);
    }
    placed
}

fn columns_of(cells: &[(usize, usize)]) -> usize {
    cells.iter().map(|&(col, _)| col + 1).max().unwrap_or(0)
}

fn big_road(outcomes: &[CoupOutcome]) -> BigRoad {
    let mut cells: Vec<BigRoadCell> = Vec::new();
    let mut leading_ties = 0;
    for (i, o) in outcomes.iter().enumerate() {
        if o.winner == Winner::Tie {
            match cells.last_mut() {
                Some(last) => last.ties += 1,
                None => leading_ties += 1,
            }
            continue;
        }
        let (streak, depth) = match cells.last() {
            None => (0, 0),
            Some(last) if last.winner == Some(o.winner) => (last.streak, last.depth + 1),
            Some(last) => (last.streak + 1, 0),
        };
        cells.push(BigRoadCell {
            col: 0,
            row: 0,
            streak,
            depth,
            winner: Some(o.winner),
            coup: Some(i + 1),
            ties: if cells.is_empty() { leading_ties } else { 0 },
            player_pair: o.player_pair,
            banker_pair: o.banker_pair,
            natural: o.natural,
        });
    }
    if cells.is_empty() && leading_ties > 0 {
        cells.push(BigRoadCell {
            col: 0,
            row: 0,
            streak: 0,
            depth: 0,
            winner: None,
            coup: None,
            ties: leading_ties,
            player_pair: false,
            banker_pair: false,
            natural: false,
        });
    }
    let logical: Vec<(usize, usize)> = cells.iter().map(|c| (c.streak, c.depth)).collect();
    let placed = place(&logical);
    for (c, &(col, row)) in cells.iter_mut().zip(&placed) {
        c.col = col;
        c.row = row;
    }
    BigRoad {
        rows: ROWS,
        columns: columns_of(&placed),
        cells,
    }
}

/// Derives a road comparing `back` columns to the left (1 big eye, 2 small, 3 cockroach),
/// reading the big road by streak and depth, as if infinitely deep. An entry opening a column
/// compares the two columns before it: red when equally long. Any other entry looks `back`
/// columns left at its own depth: red when that column reaches it or ended at least two
/// entries above it, blue when that column ended just above it. Entries with no column
/// that far back make no mark, which gives each road its conventional first entry.
fn derived_road(big: &BigRoad, back: usize) -> DerivedRoad {
    let entries: Vec<&BigRoadCell> = big.cells.iter().filter(|c| c.winner.is_some()).collect();
    let mut lengths: Vec<usize> = Vec::new();
    for c in &entries {
        if c.depth == 0 {
            lengths.push(1);
        } else if let Some(last) = lengths.last_mut() {
            *last += 1;
        }
    }
    let mut marks: Vec<(Colour, usize)> = Vec::new();
    for c in &entries {
        let colour = if c.depth == 0 {
            let (Some(near), Some(far)) = (c.streak.checked_sub(1), c.streak.checked_sub(1 + back))
            else {
                continue;
            };
            lengths[near] == lengths[far]
        } else {
            let Some(far) = c.streak.checked_sub(back) else {
                continue;
            };
            lengths[far] != c.depth
        };
        let colour = if colour { Colour::Red } else { Colour::Blue };
        marks.push((colour, c.coup.unwrap_or(0)));
    }
    let mut logical: Vec<(usize, usize)> = Vec::with_capacity(marks.len());
    for (i, &(colour, _)) in marks.iter().enumerate() {
        logical.push(match (i.checked_sub(1), logical.last()) {
            (Some(prev), Some(&(streak, depth))) if marks[prev].0 == colour => (streak, depth + 1),
            (_, Some(&(streak, _))) => (streak + 1, 0),
            _ => (0, 0),
        });
    }
    let placed = place(&logical);
    DerivedRoad {
        rows: ROWS,
        columns: columns_of(&placed),
        cells: marks
            .iter()
            .zip(&placed)
            .map(|(&(colour, coup), &(col, row))| DerivedCell {
                col,
                row,
                colour,
                coup,
            })
            .collect(),
    }
}

/// The current shoe's roads from its coups in deal order.
#[must_use]
pub fn roads(outcomes: &[CoupOutcome]) -> Roads {
    let big = big_road(outcomes);
    Roads {
        bead: bead_road(outcomes),
        big_eye: derived_road(&big, 1),
        small: derived_road(&big, 2),
        cockroach: derived_road(&big, 3),
        big,
    }
}
