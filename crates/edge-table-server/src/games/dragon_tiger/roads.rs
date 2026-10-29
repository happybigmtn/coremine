//! The bead road and the big road of the newest shoe (spec "Statistics and roads"; grill
//! Q147, Q148, C8), computed from public hand outcomes so an agent reads the same grids the
//! browser draws. Pure: no I/O, no clock, no rule of its own. Each hand's result is read
//! through the game's own [`Round::outcome`], so a hand marks Dragon here exactly when the
//! rules say Dragon won it.
//!
//! The session keeps outcomes newest first, at most [`SPINS_KEPT`]; a road reads only the
//! newest outcome's shoe, placed by its `hand` number, so a missing hand leaves a gap and no
//! hand is ever invented.
//!
//! Kit candidate (seam gap G3): the shared-shoe card tables need the same two roads over two
//! sides and a tie.
use crate::server::SPINS_KEPT;
use craps_terminal::baccarat::rules::Card;
use craps_terminal::dragon_tiger::rules::{Outcome, Round, DECKS};
use serde::{Deserialize, Serialize};

/// Rows in either road.
pub const ROWS: usize = 6;

/// Hands in a shoe: the native shoe's cards, two to a hand (`DECKS * 52 / 2`, 208). A hand
/// numbered above it is not a hand of this table.
pub const HANDS_PER_SHOE: u32 = DECKS as u32 * 52 / 2;

/// Why `hand` cannot be a hand number of a shoe, if it cannot: hands run 1 to
/// [`HANDS_PER_SHOE`].
#[must_use]
pub fn hand_number_refusal(hand: u32) -> Option<String> {
    (!(1..=HANDS_PER_SHOE).contains(&hand))
        .then(|| format!("hand {hand} is outside 1 to {HANDS_PER_SHOE}"))
}

/// One public hand outcome: its number in its shoe (from 1) and its two cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hand {
    /// The hand's number in its shoe, the first hand being 1.
    pub hand: u32,
    /// The shoe the hand was dealt from.
    pub shoe: u64,
    pub dragon: Card,
    pub tiger: Card,
}

impl Hand {
    fn round(self) -> Round {
        Round {
            dragon: self.dragon,
            tiger: self.tiger,
        }
    }

    /// What the hand marks on a road, as the rules decide it.
    #[must_use]
    pub fn mark(self) -> Mark {
        match self.round().outcome() {
            Outcome::Dragon => Mark::Dragon,
            Outcome::Tiger => Mark::Tiger,
            Outcome::Tie => Mark::Tie,
            Outcome::SuitedTie => Mark::SuitedTie,
        }
    }
}

/// A hand's result as a road marks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Dragon,
    Tiger,
    Tie,
    SuitedTie,
}

impl Mark {
    /// The accessible name (grill F12): never "equals".
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Dragon => "Dragon",
            Self::Tiger => "Tiger",
            Self::Tie => "Tie",
            Self::SuitedTie => "Suited Tie",
        }
    }
}

/// One bead of the bead road: the hand it records and how it read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bead {
    pub hand: u32,
    pub mark: Mark,
    /// The accessible name, "Dragon", "Tiger", "Tie" or "Suited Tie".
    pub name: String,
    /// The Dragon card's label, such as `Q♠`.
    pub dragon: String,
    /// The Tiger card's label.
    pub tiger: String,
}

/// The bead road: [`ROWS`] rows filled column by column, hand `n` at column `(n - 1) / 6`,
/// row `(n - 1) % 6`. A hand missing from the session leaves its cell empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeadRoad {
    /// The shoe drawn, `None` before any hand.
    pub shoe: Option<u64>,
    pub columns: Vec<[Option<Bead>; ROWS]>,
}

/// The newest outcome's shoe from the newest [`SPINS_KEPT`] of `history` (newest first), in
/// hand order with each hand once.
///
/// # Errors
/// A hand numbered 0 or above [`HANDS_PER_SHOE`], or a card outside the deck.
pub fn newest_shoe(history: &[Hand]) -> Result<Vec<Hand>, String> {
    let window = &history[..history.len().min(SPINS_KEPT)];
    for hand in window {
        if let Some(refusal) = hand_number_refusal(hand.hand) {
            return Err(format!("shoe {}: {refusal}", hand.shoe));
        }
        hand.round().validate()?;
    }
    let Some(newest) = window.first() else {
        return Ok(Vec::new());
    };
    let mut hands: Vec<Hand> = window
        .iter()
        .filter(|hand| hand.shoe == newest.shoe)
        .copied()
        .collect();
    // Newest first: a stable sort keeps the newest record of a repeated hand number first.
    hands.sort_by_key(|hand| hand.hand);
    hands.dedup_by_key(|hand| hand.hand);
    Ok(hands)
}

/// The bead road of the newest shoe in `history` (newest first).
///
/// # Errors
/// As [`newest_shoe`].
pub fn bead_road(history: &[Hand]) -> Result<BeadRoad, String> {
    let hands = newest_shoe(history)?;
    let mut columns: Vec<[Option<Bead>; ROWS]> = Vec::new();
    for hand in &hands {
        let index = usize::try_from(hand.hand - 1).map_err(|e| e.to_string())?;
        let (column, row) = (index / ROWS, index % ROWS);
        if columns.len() <= column {
            columns.resize_with(column + 1, Default::default);
        }
        let mark = hand.mark();
        columns[column][row] = Some(Bead {
            hand: hand.hand,
            mark,
            name: mark.name().to_owned(),
            dragon: hand.dragon.label(),
            tiger: hand.tiger.label(),
        });
    }
    Ok(BeadRoad {
        shoe: hands.first().map(|hand| hand.shoe),
        columns,
    })
}

/// The side a big road bead records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Dragon,
    Tiger,
}

/// One bead of the big road.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BigBead {
    pub hand: u32,
    pub side: Side,
    /// The ties dealt after this hand and before the next Dragon or Tiger hand (or, on the
    /// first bead of a segment, the ties held before it), in hand order; their number is the
    /// count drawn on the bead.
    pub ties: Vec<TieMark>,
}

/// A tie marked on a big road bead: a slash, sterling when suited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TieMark {
    pub hand: u32,
    pub suited: bool,
}

/// One column of the big road; a gap mark is a column of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BigColumn {
    pub gap: bool,
    pub rows: [Option<BigBead>; ROWS],
    /// On a gap mark only: ties dealt before the gap that no bead was there to carry.
    pub ties: Vec<TieMark>,
}

/// The big road.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BigRoad {
    pub shoe: Option<u64>,
    pub columns: Vec<BigColumn>,
    /// Ties dealt since the shoe's start (or the last gap mark) with no Dragon or Tiger hand
    /// yet to mark; they move onto the next bead.
    pub held: Vec<TieMark>,
}

/// Where the big road is drawing: the grid so far and the current streak.
struct Pen {
    columns: Vec<BigColumn>,
    /// The first column the current segment (after the shoe's start or a gap mark) may use.
    segment: usize,
    /// The current streak: its side, the column it started in and its last cell.
    streak: Option<(Side, usize, (usize, usize))>,
    /// Ties waiting for the segment's first bead.
    held: Vec<TieMark>,
}

impl Pen {
    fn cell(&mut self, column: usize, row: usize) -> &mut Option<BigBead> {
        while self.columns.len() <= column {
            self.columns.push(BigColumn {
                gap: false,
                rows: Default::default(),
                ties: Vec::new(),
            });
        }
        &mut self.columns[column].rows[row]
    }

    fn free(&self, column: usize, row: usize) -> bool {
        self.columns
            .get(column)
            .is_none_or(|c| !c.gap && c.rows[row].is_none())
    }

    /// Places a Dragon or Tiger hand: down its streak's column, turning right at the bottom or
    /// above an occupied cell; once turned, the tail stays on its row (Q148), since a streak
    /// only descends while it is still in the column it started in. A new streak starts at
    /// the top of the next column.
    fn place(&mut self, hand: u32, side: Side) {
        let (start, at) = match self.streak {
            Some((current, start, (column, row))) if current == side => {
                if column == start && row + 1 < ROWS && self.free(column, row + 1) {
                    (start, (column, row + 1))
                } else {
                    let mut next = column + 1;
                    while !self.free(next, row) {
                        next += 1;
                    }
                    (start, (next, row))
                }
            }
            Some((_, start, _)) => {
                let mut next = start + 1;
                while !self.free(next, 0) {
                    next += 1;
                }
                (next, (next, 0))
            }
            None => {
                let mut next = self.segment;
                while !self.free(next, 0) {
                    next += 1;
                }
                (next, (next, 0))
            }
        };
        let ties = std::mem::take(&mut self.held);
        *self.cell(at.0, at.1) = Some(BigBead { hand, side, ties });
        self.streak = Some((side, start, at));
    }

    /// Draws a gap mark after every column used so far; the next streak starts after it and
    /// nothing crosses it.
    fn gap(&mut self) {
        let ties = std::mem::take(&mut self.held);
        self.columns.push(BigColumn {
            gap: true,
            rows: Default::default(),
            ties,
        });
        self.segment = self.columns.len();
        self.streak = None;
    }

    /// Marks a tie on the last bead, or holds it until the segment has one.
    fn tie(&mut self, mark: TieMark) {
        match self.streak {
            Some((_, _, (column, row))) => {
                if let Some(bead) = self.cell(column, row) {
                    bead.ties.push(mark);
                }
            }
            None => self.held.push(mark),
        }
    }
}

/// The big road of the newest shoe in `history` (newest first).
///
/// # Errors
/// As [`newest_shoe`].
pub fn big_road(history: &[Hand]) -> Result<BigRoad, String> {
    let hands = newest_shoe(history)?;
    let mut pen = Pen {
        columns: Vec::new(),
        segment: 0,
        streak: None,
        held: Vec::new(),
    };
    let mut expected = 1;
    for hand in &hands {
        if hand.hand != expected {
            pen.gap();
        }
        expected = hand.hand + 1;
        match hand.mark() {
            Mark::Dragon => pen.place(hand.hand, Side::Dragon),
            Mark::Tiger => pen.place(hand.hand, Side::Tiger),
            Mark::Tie => pen.tie(TieMark {
                hand: hand.hand,
                suited: false,
            }),
            Mark::SuitedTie => pen.tie(TieMark {
                hand: hand.hand,
                suited: true,
            }),
        }
    }
    Ok(BigRoad {
        shoe: hands.first().map(|hand| hand.shoe),
        columns: pen.columns,
        held: pen.held,
    })
}
