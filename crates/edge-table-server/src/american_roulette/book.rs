//! The UI-free American Roulette book model (ADR 0018): the table's book and every edit a
//! player can make to it, built over `Bet::roster()` and the table's rules, with each
//! refusal a value. The browser's keys and pointer, the MCP tools and the terminal's keys all
//! mean one [`BookCommand`]; a keystroke parity test drives the terminal `App` and this model
//! side by side and compares their books after every step.
//!
//! Money: the model is told the identity's spendable amount by the ledger backend
//! ([`BookModel::new`], [`BookModel::observe_spendable`]); the uncommitted book is reserved
//! from it, so [`BookModel::balance`] is what is left to place. The model never moves money.
//!
//! The edits keep the terminal table's exact semantics (`rules::Table`): a single chip is
//! clamped to the room left under its target's limit; a neighbour bundle is one chip on
//! each wheel neighbour, all or nothing; double clamps each target to its limit; rebet
//! restores the last settled book onto an empty one; every successful edit is one undo
//! step, and at most 128 are kept.
use craps_terminal::american_roulette::rules::{
    neighbours, Bet, Pocket, Round, CHIPS, STAKE_QUANTUM, TABLE_LIMIT,
};
use std::collections::BTreeMap;

/// A book: each target's stake in cents.
pub type Book = BTreeMap<Bet, i64>;

/// How many edits undo remembers.
pub const UNDO_DEPTH: usize = 128;

/// One player edit of the book, with the meaning of a key of the American Roulette key map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookCommand {
    /// `1`–`7` or the chip menu: the chip later placements use.
    SelectChip {
        value: i64,
    },
    /// Enter on a target, `chips` times (at least once), as one edit.
    Place {
        target: Bet,
        chips: u32,
    },
    /// Enter on a racetrack number: one chip on the centre and `count` wheel neighbours on
    /// each side.
    PlaceNeighbours {
        centre: Pocket,
        count: u8,
    },
    /// Delete on a target: one chip of the selected value off it, or what is left.
    Remove {
        target: Bet,
    },
    Undo,
    Clear,
    Rebet,
    Double,
}

/// Where the book is in its round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Bets are open: the book can be edited and committed.
    Open,
    /// The book is committed and closed to edits until it settles or is released.
    Committed,
}

/// Why a command changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The target is not on this table's roster.
    UnknownTarget,
    /// Below the stake step or minimum.
    BelowStep {
        quantum: i64,
    },
    InsufficientBalance,
    /// The target already holds its maximum.
    TargetLimit {
        limit: i64,
    },
    /// The whole book would exceed the table maximum.
    TableLimit {
        limit: i64,
    },
    /// More than nine neighbours each side.
    NeighbourCount {
        count: u8,
    },
    /// The complete bundle does not fit the balance or the table maximum.
    BundleCapacity,
    /// Doubling every target does not fit the balance or the table maximum.
    DoubleCapacity,
    NothingToUndo,
    /// Double, or commit, needs a book.
    EmptyBook,
    /// Rebet needs an empty book.
    BookNotEmpty,
    /// No previous book, or it costs more than the balance.
    NoAffordablePreviousBook,
    NothingOnTarget,
    /// Not one of the table's chips.
    ChipUnavailable {
        value: i64,
    },
    /// The chip is worth more than the balance.
    ChipUnaffordable {
        value: i64,
    },
    /// The book is committed.
    BetsClosed,
    /// Settling needs a committed book.
    NotCommitted,
}

impl Refusal {
    /// The stable rule name a refusal reply carries.
    #[must_use]
    pub fn rule(self) -> &'static str {
        match self {
            Self::UnknownTarget => "unknown_target",
            Self::BelowStep { .. } => "stake_step",
            Self::InsufficientBalance => "insufficient_balance",
            Self::TargetLimit { .. } => "target_limit",
            Self::TableLimit { .. } => "table_limit",
            Self::NeighbourCount { .. } => "neighbour_count",
            Self::BundleCapacity => "bundle_capacity",
            Self::DoubleCapacity => "double_capacity",
            Self::NothingToUndo => "nothing_to_undo",
            Self::EmptyBook => "empty_book",
            Self::BookNotEmpty => "book_not_empty",
            Self::NoAffordablePreviousBook => "no_affordable_previous_book",
            Self::NothingOnTarget => "nothing_on_target",
            Self::ChipUnavailable { .. } => "chip_unavailable",
            Self::ChipUnaffordable { .. } => "chip_unaffordable",
            Self::BetsClosed => "bets_closed",
            Self::NotCommitted => "not_committed",
        }
    }

    /// The live limit the refusal ran into, in cents, when it has one.
    #[must_use]
    pub fn live_limit(self) -> Option<i64> {
        match self {
            Self::TargetLimit { limit } | Self::TableLimit { limit } => Some(limit),
            Self::BelowStep { quantum } => Some(quantum),
            _ => None,
        }
    }
}

/// The refusal in words. No amount is written: the book model counts cents of whichever
/// unit the table uses, so the amount a refusal ran into travels as its value (the reply's
/// `live_limit`), which each surface writes in the table's unit.
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownTarget => write!(f, "Target is outside this American topology"),
            Self::BelowStep { .. } => write!(f, "Below the stake step"),
            Self::InsufficientBalance => write!(f, "Insufficient balance"),
            Self::TargetLimit { .. } => write!(f, "Per-target limit reached"),
            Self::TableLimit { .. } => write!(f, "Table limit reached"),
            Self::NeighbourCount { count } => {
                write!(f, "Neighbours are 0 to 9 each side, not {count}")
            }
            Self::BundleCapacity => write!(
                f,
                "Insufficient balance/table capacity for the complete bundle"
            ),
            Self::DoubleCapacity => {
                write!(f, "Insufficient balance/table capacity to double all bets")
            }
            Self::NothingToUndo => write!(f, "No edit to undo"),
            Self::EmptyBook => write!(f, "Place a bet first"),
            Self::BookNotEmpty => write!(f, "Clear the current book before rebetting"),
            Self::NoAffordablePreviousBook => write!(f, "No affordable previous book"),
            Self::NothingOnTarget => write!(f, "No chips on that target"),
            Self::ChipUnavailable { .. } => write!(f, "That chip is not offered at this table"),
            Self::ChipUnaffordable { .. } => write!(f, "That chip is above the balance"),
            Self::BetsClosed => write!(f, "Bets are closed"),
            Self::NotCommitted => write!(f, "No committed book to settle"),
        }
    }
}

impl std::error::Error for Refusal {}

/// One table's book, chip and round phase.
#[derive(Clone, Debug)]
pub struct BookModel {
    spendable: i64,
    chip: i64,
    book: Book,
    previous: Book,
    undo: Vec<Book>,
    phase: Phase,
}

impl BookModel {
    /// An open, empty book for an identity with `spendable` cents, on the smallest chip.
    #[must_use]
    pub fn new(spendable: i64) -> Self {
        Self {
            spendable,
            chip: CHIPS[0],
            book: Book::new(),
            previous: Book::new(),
            undo: Vec::new(),
            phase: Phase::Open,
        }
    }

    #[must_use]
    pub fn book(&self) -> &Book {
        &self.book
    }

    /// The selected chip in cents.
    #[must_use]
    pub fn chip(&self) -> i64 {
        self.chip
    }

    #[must_use]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The book's total stake.
    #[must_use]
    pub fn active(&self) -> i64 {
        self.book.values().sum()
    }

    /// What is left to place: the spendable amount less the book.
    #[must_use]
    pub fn balance(&self) -> i64 {
        self.spendable - self.active()
    }

    /// The last settled book, which rebet restores.
    #[must_use]
    pub fn previous(&self) -> &Book {
        &self.previous
    }

    /// Takes the backend's spendable amount (a deposit, a withdrawal, another table).
    pub fn observe_spendable(&mut self, spendable: i64) {
        self.spendable = spendable;
    }

    /// Applies one edit, or refuses it and changes nothing.
    ///
    /// # Errors
    /// The refusal, whose [`Refusal::rule`] names the rule that refused.
    pub fn apply(&mut self, command: BookCommand) -> Result<(), Refusal> {
        if self.phase == Phase::Committed {
            return Err(Refusal::BetsClosed);
        }
        if let BookCommand::SelectChip { value } = command {
            return self.select_chip(value);
        }
        if command == BookCommand::Undo {
            self.book = self.undo.pop().ok_or(Refusal::NothingToUndo)?;
            return Ok(());
        }
        if command == BookCommand::Clear && self.book.is_empty() {
            return Ok(());
        }
        let next = self.edited(command)?;
        self.remember();
        self.book = next;
        Ok(())
    }

    /// Adds every stake of `book` (a saved favourite) to the book as one edit and one undo
    /// step, all or nothing: each stake is checked as a placement of that amount on the book
    /// with the stakes before it added.
    ///
    /// # Errors
    /// `BetsClosed`, `EmptyBook`, or the first placement the table would refuse.
    pub fn place_book(&mut self, book: &Book) -> Result<(), Refusal> {
        if self.phase == Phase::Committed {
            return Err(Refusal::BetsClosed);
        }
        if book.is_empty() {
            return Err(Refusal::EmptyBook);
        }
        let mut next = self.book.clone();
        for (target, stake) in book {
            self.eligible(&next, *target, *stake)?;
            *next.entry(*target).or_default() += stake;
        }
        self.remember();
        self.book = next;
        Ok(())
    }

    /// Commits the book: it is closed to edits until [`Self::settle`] or [`Self::release`].
    ///
    /// # Errors
    /// `EmptyBook` with nothing on the table, `BetsClosed` when already committed.
    pub fn commit(&mut self) -> Result<Book, Refusal> {
        if self.phase == Phase::Committed {
            return Err(Refusal::BetsClosed);
        }
        if self.book.is_empty() {
            return Err(Refusal::EmptyBook);
        }
        self.phase = Phase::Committed;
        Ok(self.book.clone())
    }

    /// The committed book settles on `pocket`: its return is added to the spendable amount,
    /// the book becomes the previous book, the table is cleared and undo forgets. Returns
    /// the gross returned.
    ///
    /// # Errors
    /// `NotCommitted` when no book is committed.
    pub fn settle(&mut self, pocket: Pocket) -> Result<i64, Refusal> {
        if self.phase != Phase::Committed {
            return Err(Refusal::NotCommitted);
        }
        let round = Round { number: pocket };
        let gross = self
            .book
            .iter()
            .map(|(bet, stake)| stake * i64::from(round.return_multiple(*bet)))
            .sum();
        self.spendable = self.spendable - self.active() + gross;
        self.previous = std::mem::take(&mut self.book);
        self.undo.clear();
        self.phase = Phase::Open;
        Ok(gross)
    }

    /// The commit was refused or voided: the book stays on the table and bets reopen.
    pub fn release(&mut self) {
        self.phase = Phase::Open;
    }

    fn select_chip(&mut self, value: i64) -> Result<(), Refusal> {
        if !CHIPS.contains(&value) {
            return Err(Refusal::ChipUnavailable { value });
        }
        if value > self.balance() {
            return Err(Refusal::ChipUnaffordable { value });
        }
        self.chip = value;
        Ok(())
    }

    fn remember(&mut self) {
        if self.undo.len() >= UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.undo.push(self.book.clone());
    }

    /// The book after `command`, which is neither a chip selection nor undo.
    fn edited(&self, command: BookCommand) -> Result<Book, Refusal> {
        let mut book = self.book.clone();
        match command {
            BookCommand::Place { target, chips } => {
                if chips == 0 {
                    return Err(Refusal::BelowStep {
                        quantum: STAKE_QUANTUM,
                    });
                }
                for _ in 0..chips {
                    self.place_one(&mut book, target)?;
                }
            }
            BookCommand::PlaceNeighbours { centre, count } => {
                let bets =
                    neighbours(centre, count).map_err(|_| Refusal::NeighbourCount { count })?;
                self.place_bundle(&mut book, &bets)?;
            }
            BookCommand::Remove { target } => {
                let stake = book.get(&target).copied().ok_or(Refusal::NothingOnTarget)?;
                let left = stake - stake.min(self.chip);
                if left == 0 {
                    book.remove(&target);
                } else {
                    book.insert(target, left);
                }
            }
            BookCommand::Clear => book.clear(),
            BookCommand::Double => book = self.doubled()?,
            BookCommand::Rebet => book = self.rebet()?,
            BookCommand::SelectChip { .. } | BookCommand::Undo => {}
        }
        Ok(book)
    }

    fn room(&self, book: &Book) -> i64 {
        self.spendable - book.values().sum::<i64>()
    }

    /// Checks one placement of `amount` on `target` against `book`, as the table does.
    fn eligible(&self, book: &Book, target: Bet, amount: i64) -> Result<(), Refusal> {
        if !target.valid() {
            return Err(Refusal::UnknownTarget);
        }
        let stake = book.get(&target).copied().unwrap_or(0);
        if stake >= target.limit() {
            return Err(Refusal::TargetLimit {
                limit: target.limit(),
            });
        }
        if amount < STAKE_QUANTUM || amount % STAKE_QUANTUM != 0 {
            return Err(Refusal::BelowStep {
                quantum: STAKE_QUANTUM,
            });
        }
        if amount > self.room(book) {
            return Err(Refusal::InsufficientBalance);
        }
        if stake + amount > target.limit() {
            return Err(Refusal::TargetLimit {
                limit: target.limit(),
            });
        }
        if book.values().sum::<i64>() + amount > TABLE_LIMIT {
            return Err(Refusal::TableLimit { limit: TABLE_LIMIT });
        }
        Ok(())
    }

    fn place_one(&self, book: &mut Book, target: Bet) -> Result<(), Refusal> {
        let stake = book.get(&target).copied().unwrap_or(0);
        let amount = self.chip.min(target.limit() - stake);
        self.eligible(book, target, amount)?;
        *book.entry(target).or_default() += amount;
        Ok(())
    }

    fn place_bundle(&self, book: &mut Book, bets: &[Bet]) -> Result<(), Refusal> {
        for bet in bets {
            self.eligible(book, *bet, self.chip)?;
        }
        let cost = self.chip * i64::try_from(bets.len()).unwrap_or(i64::MAX);
        if cost > self.room(book) || book.values().sum::<i64>() + cost > TABLE_LIMIT {
            return Err(Refusal::BundleCapacity);
        }
        for bet in bets {
            *book.entry(*bet).or_default() += self.chip;
        }
        Ok(())
    }

    fn doubled(&self) -> Result<Book, Refusal> {
        if self.book.is_empty() {
            return Err(Refusal::EmptyBook);
        }
        let doubled: Book = self
            .book
            .iter()
            .map(|(bet, stake)| (*bet, (stake * 2).min(bet.limit())))
            .collect();
        let cost = doubled.values().sum::<i64>() - self.active();
        if cost > self.balance() || self.active() + cost > TABLE_LIMIT {
            return Err(Refusal::DoubleCapacity);
        }
        Ok(doubled)
    }

    fn rebet(&self) -> Result<Book, Refusal> {
        if !self.book.is_empty() {
            return Err(Refusal::BookNotEmpty);
        }
        let cost = self.previous.values().sum::<i64>();
        if cost == 0 || cost > self.balance() {
            return Err(Refusal::NoAffordablePreviousBook);
        }
        Ok(self.previous.clone())
    }
}
