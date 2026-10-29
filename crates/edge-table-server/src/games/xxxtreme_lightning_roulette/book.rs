//! The UI-free Stormglass Roulette book model (ADR 0003 §3): the table's book and every edit
//! a player can make to it, keyed by the rule crate's `Bet`, with each refusal a value.
//! A parity test drives the terminal table (`rules::Table`) and this model side by side and
//! compares their books, totals and refusals after every step.
//!
//! Money: the model is told the identity's spendable amount by the ledger backend
//! ([`BookModel::new`], [`BookModel::observe_spendable`]), as American Roulette's book model
//! is; the uncommitted book is reserved from it, so [`BookModel::balance`] is what is left to
//! place. The model never moves money, and it holds no `rules::Table`, whose balance and undo
//! snapshots would go stale when the ledger credits or a deposit lands.
//!
//! The edits keep the terminal table's exact semantics: a stake is clamped to the room left
//! under its target's limit (`Table::preview_place`); refusals come in `Table::eligibility`'s
//! order; every successful edit, clear included, is one undo step and at most 128 are kept;
//! double clamps each target to its limit; rebet restores the last settled book onto an
//! empty one when it is affordable; settlement forgets undo. Limits are read from
//! `Bet::limit`, `STAKE_QUANTUM` and `TABLE_LIMIT`, never restated.
use craps_terminal::xxxtreme_lightning_roulette::rules::{
    Bet, Round, CHIPS, STAKE_QUANTUM, TABLE_LIMIT,
};
use std::collections::BTreeMap;

/// A book: each target's stake in cents.
pub type Book = BTreeMap<Bet, i64>;

/// How many edits undo remembers (the terminal table's depth).
pub const UNDO_DEPTH: usize = 128;

/// One player edit of the book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookCommand {
    /// The chip later placements use.
    SelectChip {
        value: i64,
    },
    /// The selected chip on a target, `chips` times (at least once), as one edit.
    Place {
        target: Bet,
        chips: u32,
    },
    /// One placement of `amount` on a target, as the terminal table's `place`: clamped to the
    /// room under the target's limit, then checked.
    Stake {
        target: Bet,
        amount: i64,
    },
    /// One chip of the selected value off a target, or what is left.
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

/// What a successful edit did beyond the book itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The targets a placement or a double held at their limit: each took less than asked.
    pub capped: Vec<Bet>,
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
    /// The target already holds, or would pass, its maximum.
    TargetLimit {
        limit: i64,
    },
    /// The whole book would exceed the table maximum.
    TableLimit {
        limit: i64,
    },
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
    /// The round fails `Round::validate` (off the wheel, a multiplier out of range, an
    /// undisclosed chain endpoint, double strikes that do not sum): nothing settles.
    InvalidRound,
}

impl Refusal {
    /// The stable rule name a refusal reply carries (American Roulette's vocabulary).
    #[must_use]
    pub fn rule(self) -> &'static str {
        match self {
            Self::UnknownTarget => "unknown_target",
            Self::BelowStep { .. } => "stake_step",
            Self::InsufficientBalance => "insufficient_balance",
            Self::TargetLimit { .. } => "target_limit",
            Self::TableLimit { .. } => "table_limit",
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
            Self::InvalidRound => "invalid_round",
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

/// The refusal in this table's words. No amount is written: the model counts cents of
/// whichever unit the table uses, so the amount travels as the reply's `live_limit`.
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnknownTarget => "Target is outside this European topology",
            Self::BelowStep { .. } => "Below the table's stake step",
            Self::InsufficientBalance => "Insufficient balance",
            Self::TargetLimit { .. } => "Per-target limit reached",
            Self::TableLimit { .. } => "Table limit reached",
            Self::DoubleCapacity => "Insufficient balance/table capacity to double all bets",
            Self::NothingToUndo => "No edit to undo",
            Self::EmptyBook => "Place a bet first",
            Self::BookNotEmpty => "Clear the current book before rebetting",
            Self::NoAffordablePreviousBook => "No affordable previous book",
            Self::NothingOnTarget => "No chips on that target",
            Self::ChipUnavailable { .. } => "That chip is not offered at this table",
            Self::ChipUnaffordable { .. } => "That chip is above the balance",
            Self::BetsClosed => "Bets are closed",
            Self::NotCommitted => "No committed book to settle",
            Self::InvalidRound => "The round is not a valid result for this table",
        })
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

    /// How many edits undo can take back.
    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// Takes the backend's spendable amount (a deposit, a withdrawal, a credit).
    pub fn observe_spendable(&mut self, spendable: i64) {
        self.spendable = spendable;
    }

    /// Applies one edit, or refuses it and changes nothing.
    ///
    /// # Errors
    /// The refusal, whose [`Refusal::rule`] names the rule that refused.
    pub fn apply(&mut self, command: BookCommand) -> Result<Applied, Refusal> {
        if self.phase == Phase::Committed {
            return Err(Refusal::BetsClosed);
        }
        match command {
            BookCommand::SelectChip { value } => {
                self.select_chip(value)?;
                Ok(Applied::default())
            }
            BookCommand::Undo => {
                // A withdrawal since the edit may leave too little for the book undo restores:
                // a costlier book than the spendable amount is refused and nothing changes.
                let restored = self.undo.last().ok_or(Refusal::NothingToUndo)?;
                let cost = restored.values().sum::<i64>();
                if cost > self.active() && cost > self.spendable {
                    return Err(Refusal::InsufficientBalance);
                }
                self.book = self.undo.pop().ok_or(Refusal::NothingToUndo)?;
                Ok(Applied::default())
            }
            BookCommand::Clear if self.book.is_empty() => Ok(Applied::default()),
            _ => {
                let (next, applied) = self.edited(command)?;
                self.remember();
                self.book = next;
                Ok(applied)
            }
        }
    }

    /// The book `command` would leave, refused exactly as [`Self::apply`] would refuse it,
    /// without changing the model or copying its undo history (a read-only preview).
    ///
    /// # Errors
    /// The refusal `apply` would give; `NothingToUndo` for a chip selection or undo, which
    /// leave no new book to preview.
    pub fn preview(&self, command: BookCommand) -> Result<Book, Refusal> {
        if self.phase == Phase::Committed {
            return Err(Refusal::BetsClosed);
        }
        match command {
            BookCommand::SelectChip { .. } | BookCommand::Undo => Err(Refusal::NothingToUndo),
            _ => self.edited(command).map(|(book, _)| book),
        }
    }

    /// Adds every stake of `book` (a saved favourite) to the book as one edit and one undo
    /// step, all or nothing: each stake is checked as one placement of that amount on the
    /// book with the stakes before it added, in `Table::eligibility`'s order. Unlike `place`,
    /// a stake is never clamped: a favourite that does not fit is refused whole.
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

    /// The committed book settles on `round`: its return (each stake times
    /// `Round::return_multiple`) is added to the spendable amount, the book becomes the
    /// previous book, the table is cleared and undo forgets. Returns the gross returned.
    ///
    /// # Errors
    /// `InvalidRound` when `round` fails `Round::validate` (checked first, as the terminal
    /// table does), `NotCommitted` when no book is committed. Either way nothing changes.
    pub fn settle(&mut self, round: &Round) -> Result<i64, Refusal> {
        if round.validate().is_err() {
            return Err(Refusal::InvalidRound);
        }
        if self.phase != Phase::Committed {
            return Err(Refusal::NotCommitted);
        }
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
    fn edited(&self, command: BookCommand) -> Result<(Book, Applied), Refusal> {
        let mut book = self.book.clone();
        let mut applied = Applied::default();
        match command {
            BookCommand::Place { target, chips } => {
                if chips == 0 {
                    return Err(Refusal::BelowStep {
                        quantum: STAKE_QUANTUM,
                    });
                }
                for _ in 0..chips {
                    if self.stake(&mut book, target, self.chip)?
                        && !applied.capped.contains(&target)
                    {
                        applied.capped.push(target);
                    }
                }
            }
            BookCommand::Stake { target, amount } => {
                if self.stake(&mut book, target, amount)? {
                    applied.capped.push(target);
                }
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
            BookCommand::Double => (book, applied.capped) = self.doubled()?,
            BookCommand::Rebet => book = self.rebet()?,
            BookCommand::SelectChip { .. } | BookCommand::Undo => {}
        }
        Ok((book, applied))
    }

    /// Checks one placement of `amount` on `target` against `book`, in
    /// `Table::eligibility`'s order.
    fn eligible(&self, book: &Book, target: Bet, amount: i64) -> Result<(), Refusal> {
        if !target.valid() {
            return Err(Refusal::UnknownTarget);
        }
        let limit = target.limit();
        let stake = book.get(&target).copied().unwrap_or(0);
        if stake >= limit {
            return Err(Refusal::TargetLimit { limit });
        }
        if amount < STAKE_QUANTUM || amount % STAKE_QUANTUM != 0 {
            return Err(Refusal::BelowStep {
                quantum: STAKE_QUANTUM,
            });
        }
        let total = book.values().sum::<i64>();
        if amount > self.spendable - total {
            return Err(Refusal::InsufficientBalance);
        }
        if stake + amount > limit {
            return Err(Refusal::TargetLimit { limit });
        }
        if total + amount > TABLE_LIMIT {
            return Err(Refusal::TableLimit { limit: TABLE_LIMIT });
        }
        Ok(())
    }

    /// Places `amount`, clamped to the room under the target's limit, on `book`; true when
    /// the clamp took less than `amount`.
    fn stake(&self, book: &mut Book, target: Bet, amount: i64) -> Result<bool, Refusal> {
        let stake = book.get(&target).copied().unwrap_or(0);
        let placed = amount.min(target.limit() - stake);
        self.eligible(book, target, placed)?;
        *book.entry(target).or_default() += placed;
        Ok(placed < amount)
    }

    fn doubled(&self) -> Result<(Book, Vec<Bet>), Refusal> {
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
        let capped = self
            .book
            .iter()
            .filter(|(bet, stake)| doubled[bet] < *stake * 2)
            .map(|(bet, _)| *bet)
            .collect();
        Ok((doubled, capped))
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
