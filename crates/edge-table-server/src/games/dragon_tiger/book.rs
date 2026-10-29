//! Meridian Dragon Tiger's book model (spec "The slot and the module"; grill Q57–Q68, F2,
//! F3, C6): the shared command grammar over one `dragon_tiger::rules::Table`, which owns
//! every edit, the undo stack and the last book. The model judges no rule. It sets the
//! crate's balance from the identity's spendable amount before every edit, calls the crate,
//! and when the crate refuses it names the refusal from the crate's public facts (`Bet::max`,
//! `STAKE_QUANTUM`, the book's stake, the balance it set) in the crate's order. No crate
//! string is forwarded: they carry "$" and "captured" (grill Q13); EDGE writes its own.
//!
//! Book facts the crate answers silently are named before it is called: `nothing_on_target`
//! and `nothing_to_undo`, from a count of the crate's undo snapshots (every accepted edit
//! pushes exactly one, capped at the crate's 128, zeroed at settle).
use super::roster::{self, target_id, DEFAULT_CHIP};
use crate::{
    favourites::BookFacts,
    game::{Edit, GameCommand},
    protocol::{EventBody, PublicBook, Refusal},
};
use craps_terminal::dragon_tiger::rules::{Bet, Round, Table, CHIPS, STAKE_QUANTUM};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// The crate's book: each target's stake in cents.
pub type Stakes = BTreeMap<Bet, i64>;

/// How many undo snapshots the crate keeps (`rules::Table::snapshot`).
pub const UNDO_DEPTH: usize = 128;

/// What a balance refusal could not cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    Chip,
    Double,
    Favourite,
}

/// Why a command changed nothing. [`BookRefusal::code`] is the stable rule name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookRefusal {
    UnknownTarget,
    ChipUnavailable,
    StakeStep,
    TargetLimit { bet: Bet, limit: i64 },
    InsufficientBalance { balance: i64, cover: Cover },
    NothingOnTarget { bet: Bet },
    NothingToUndo,
    EmptyBook,
    BookNotEmpty,
    NoPreviousBook,
    NoAffordablePreviousBook,
    BetsClosed,
    NotAtThisTable,
}

impl BookRefusal {
    /// The stable rule name a refusal reply carries.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::UnknownTarget => "unknown_target",
            Self::ChipUnavailable => "chip_unavailable",
            Self::StakeStep => "stake_step",
            Self::TargetLimit { .. } => "target_limit",
            Self::InsufficientBalance { .. } => "insufficient_balance",
            Self::NothingOnTarget { .. } => "nothing_on_target",
            Self::NothingToUndo => "nothing_to_undo",
            Self::EmptyBook => "empty_book",
            Self::BookNotEmpty => "book_not_empty",
            Self::NoPreviousBook => "no_previous_book",
            Self::NoAffordablePreviousBook => "no_affordable_previous_book",
            Self::BetsClosed => "bets_closed",
            Self::NotAtThisTable => "not_at_this_table",
        }
    }

    /// The amount the refusal ran into, in cents, when it has one.
    #[must_use]
    pub fn live_limit(self) -> Option<i64> {
        match self {
            Self::TargetLimit { limit, .. } => Some(limit),
            Self::StakeStep => Some(STAKE_QUANTUM),
            _ => None,
        }
    }

    /// EDGE's text (grill Q68). Amounts are written in whole units with two decimals.
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::UnknownTarget => {
                "Not a target at this table · Dragon, Tiger, Tie or Suited Tie".into()
            }
            Self::ChipUnavailable => {
                let chips: Vec<String> = CHIPS.iter().map(|c| amount(*c)).collect();
                let (last, rest) = chips.split_last().map_or(("", &[][..]), |(l, r)| (l, r));
                format!("Chips are {} or {last}", rest.join(", "))
            }
            // Q68 (DECIDED) and Q143 (the spot callout shows EDGE's text with the limit): the
            // amount stays in the words. The shell's quote line also appends `live_limit`; that
            // doubling is an S6 request, not a reason to change these texts.
            Self::StakeStep => format!("Steps of {}", amount(STAKE_QUANTUM)),
            Self::TargetLimit { bet, limit } => format!("{} limit {}", bet.name(), amount(limit)),
            Self::InsufficientBalance { balance, cover } => format!(
                "Balance {} cannot cover {}",
                amount(balance),
                match cover {
                    Cover::Chip => "this chip",
                    Cover::Double => "doubling the book",
                    Cover::Favourite => "this favourite",
                }
            ),
            Self::NothingOnTarget { bet } => format!("Nothing on {}", bet.name()),
            Self::NothingToUndo => "Nothing to undo".into(),
            Self::EmptyBook => "Place a bet first".into(),
            Self::BookNotEmpty => "Clear the book to rebet".into(),
            Self::NoPreviousBook => "No previous hand to rebet".into(),
            Self::NoAffordablePreviousBook => "Balance cannot cover the last book".into(),
            Self::BetsClosed => "Bets are closed".into(),
            Self::NotAtThisTable => "Neighbour bets are not offered at this table".into(),
        }
    }
}

impl From<BookRefusal> for Refusal {
    fn from(refusal: BookRefusal) -> Self {
        Refusal::new(refusal.code(), refusal.text(), refusal.live_limit())
    }
}

/// `cents` as whole units with two decimals and thousands separators: `500000` is
/// "5,000.00". The table's unit is 100 atomic units per chip unit (spec: `ensure_native_unit`).
#[must_use]
pub fn amount(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    let whole = (cents / 100).to_string();
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{sign}{grouped}.{:02}", cents % 100)
}

/// Where the book is in its hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Open,
    Committed,
}

/// One target as the hover shows it before the ledger is asked: the static part of the
/// target quote (DT-02 adds the cost, the live room and admissibility).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetFacts {
    pub id: String,
    pub name: String,
    pub payout: u16,
    pub payout_line: String,
    pub note: String,
    pub stake: i64,
    pub chip: i64,
    pub limit: i64,
}

/// One table's book over the crate's `Table`.
pub struct BookModel {
    table: Table,
    spendable: i64,
    chip: i64,
    snapshots: usize,
    phase: Phase,
}

impl BookModel {
    /// An open book over `table` for an identity with `spendable` cents, on the 1.00 chip.
    #[must_use]
    pub fn new(mut table: Table, spendable: i64) -> Self {
        table.balance = spendable - table.active();
        Self {
            table,
            spendable,
            chip: DEFAULT_CHIP,
            snapshots: 0,
            phase: Phase::Open,
        }
    }

    /// The crate's table, for the round's path (DT-02).
    #[must_use]
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// The crate's book.
    #[must_use]
    pub fn stakes(&self) -> &Stakes {
        &self.table.book
    }

    /// The book by roster target ID.
    #[must_use]
    pub fn book(&self) -> PublicBook {
        public(&self.table.book)
    }

    /// The last settled book, which rebet restores.
    #[must_use]
    pub fn previous_book(&self) -> PublicBook {
        public(&self.table.last_book)
    }

    #[must_use]
    pub fn chip(&self) -> i64 {
        self.chip
    }

    #[must_use]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The sum of the stakes; no fee exists (grill Q26).
    #[must_use]
    pub fn total_bet(&self) -> i64 {
        self.table.active()
    }

    /// What is left to place: the spendable amount less the book, never the crate's field.
    #[must_use]
    pub fn balance(&self) -> i64 {
        self.spendable - self.table.active()
    }

    /// How many edits undo can still take back.
    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.snapshots
    }

    /// Takes the backend's spendable amount (a deposit, a credit, another table).
    pub fn observe_spendable(&mut self, spendable: i64) {
        self.spendable = spendable;
        self.table.balance = self.balance();
    }

    /// Applies one edit in the shared grammar, or refuses it and changes nothing.
    ///
    /// # Errors
    /// The refusal, named after the crate refused or from a fact of the book.
    pub fn command(&mut self, command: &GameCommand) -> Result<Edit, BookRefusal> {
        if self.phase == Phase::Committed {
            return Err(BookRefusal::BetsClosed);
        }
        self.table.balance = self.balance();
        let name = match command {
            GameCommand::SelectChip { value } => {
                if !CHIPS.contains(value) {
                    return Err(BookRefusal::ChipUnavailable);
                }
                self.chip = *value;
                return Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]));
            }
            GameCommand::Place { target, chips } => {
                self.place(target_bet(target)?, *chips)?;
                "place"
            }
            GameCommand::PlaceNeighbours { .. } => return Err(BookRefusal::NotAtThisTable),
            GameCommand::Remove { target } => {
                self.remove(target_bet(target)?)?;
                "remove"
            }
            GameCommand::Undo => {
                if self.snapshots == 0 {
                    return Err(BookRefusal::NothingToUndo);
                }
                self.table.undo();
                self.snapshots -= 1;
                "undo"
            }
            GameCommand::Clear => {
                if !self.table.book.is_empty() {
                    self.table.clear();
                    self.pushed();
                }
                "clear"
            }
            GameCommand::Double => {
                self.double()?;
                "double"
            }
            GameCommand::Rebet => {
                self.rebet()?;
                "rebet"
            }
            GameCommand::PlaceFavourite { book } => {
                self.place_favourite(book)?;
                "place_favourite"
            }
        };
        // Undo restores the crate's saved balance as well as its book. Wallet changes
        // since that edit still govern the next hover quote and placement.
        self.table.balance = self.balance();
        Ok(Edit::events(vec![self.book_changed(name)]))
    }

    /// Closes the book to edits and returns it.
    ///
    /// # Errors
    /// `empty_book` with nothing on the table, `bets_closed` when already committed.
    pub fn commit(&mut self) -> Result<PublicBook, BookRefusal> {
        if self.phase == Phase::Committed {
            return Err(BookRefusal::BetsClosed);
        }
        if self.table.book.is_empty() {
            return Err(BookRefusal::EmptyBook);
        }
        self.phase = Phase::Committed;
        Ok(self.book())
    }

    /// The commit was refused: the book stays on the table and bets reopen.
    pub fn release(&mut self) {
        self.phase = Phase::Open;
    }

    /// The committed book settles on `round` at the crate: it becomes the last book, the
    /// crate's undo stack and the model's count are cleared and bets reopen. The spendable
    /// amount moves only when the backend reports the credit ([`Self::observe_spendable`]).
    ///
    /// # Errors
    /// The crate's settlement refusal, as text for the server's log, never for a player.
    pub fn settle(&mut self, round: Round) -> Result<(), String> {
        self.table.settle(round)?;
        self.snapshots = 0;
        self.phase = Phase::Open;
        Ok(())
    }

    /// Installs an accepted staged transition at the crate (`install_continuation`): the
    /// hand's two cards, the shoe moved on.
    ///
    /// # Errors
    /// The crate's refusal (an invalid or stale transition), which changes nothing.
    pub fn install(
        &mut self,
        prepared: &craps_terminal::dragon_tiger::rules::continuation::PreparedContinuation,
    ) -> Result<Round, String> {
        self.table
            .install_continuation(prepared)
            .map_err(|error| error.to_string())
    }

    /// The spendable amount the model last observed: the balance plus the book.
    #[must_use]
    pub fn spendable(&self) -> i64 {
        self.spendable
    }

    /// Continues the crate's table on a recovered shoe (`restore_continuation`, private shoe
    /// state only), with `last` as the book REBET repeats. The book on the table and its undo
    /// snapshots stay: a recovery is no edit (DT-21).
    ///
    /// # Errors
    /// The crate's refusal of the continuation, which changes nothing.
    pub fn restore_continuation(
        &mut self,
        after: &craps_terminal::dragon_tiger::rules::continuation::ShoeContinuation,
        last: Stakes,
    ) -> Result<(), String> {
        self.table
            .restore_continuation(after)
            .map_err(|error| error.to_string())?;
        self.table.last_book = last;
        Ok(())
    }

    /// The book with the selected chip added to `bet`, as `place(bet, 1)` would make it, or
    /// the refusal it would meet; changes nothing.
    ///
    /// # Errors
    /// `bets_closed`, or the placement's refusal named as [`Self::command`] names it.
    pub fn added(&self, bet: Bet) -> Result<Stakes, BookRefusal> {
        if self.phase == Phase::Committed {
            return Err(BookRefusal::BetsClosed);
        }
        // Quote-only rule table: preview_place reads just book and balance, and
        // never deals from this scratch shoe or edits the authoritative table.
        let mut table = Table::new(0);
        table.book.clone_from(&self.table.book);
        table.balance = self.balance();
        table
            .preview_place(bet, self.chip)
            .map_err(|_| self.name_placement(bet, self.chip))
    }

    /// The static part of `target`'s quote.
    ///
    /// # Errors
    /// `unknown_target`.
    pub fn target_facts(&self, target: &str) -> Result<TargetFacts, BookRefusal> {
        let bet = target_bet(target)?;
        Ok(TargetFacts {
            id: target_id(bet).into(),
            name: bet.name().into(),
            payout: roster::payout(bet),
            payout_line: roster::payout_line(bet).into(),
            note: roster::note(bet).into(),
            stake: self.table.book.get(&bet).copied().unwrap_or(0),
            chip: self.chip,
            limit: bet.max(),
        })
    }

    fn book_changed(&self, command: &str) -> EventBody {
        EventBody::BookChanged {
            command: command.into(),
            book: self.book(),
            // A hand's book never outlives it: no target is ever held by an open ledger book.
            locked: BTreeSet::new(),
            total_bet: self.total_bet(),
            balance: self.balance(),
            // An edit shows at once: it is no round's step.
            reveal_at: None,
        }
    }

    /// The crate pushed one undo snapshot.
    fn pushed(&mut self) {
        self.snapshots = (self.snapshots + 1).min(UNDO_DEPTH);
    }

    fn stake(&self, bet: Bet) -> i64 {
        self.table.book.get(&bet).copied().unwrap_or(0)
    }

    fn place(&mut self, bet: Bet, chips: u32) -> Result<(), BookRefusal> {
        if chips == 0 {
            return Err(BookRefusal::StakeStep);
        }
        let amount = i64::from(chips) * self.chip;
        if self.table.place(bet, amount).is_err() {
            return Err(self.name_placement(bet, amount));
        }
        self.pushed();
        Ok(())
    }

    /// Names a refused `Table::place(bet, amount)` from the crate's facts, in the order
    /// `Table::eligibility` checks them: the step, the target maximum, the balance.
    fn name_placement(&self, bet: Bet, amount: i64) -> BookRefusal {
        if amount <= 0 || amount % STAKE_QUANTUM != 0 {
            BookRefusal::StakeStep
        } else if self.stake(bet) + amount > bet.max() {
            BookRefusal::TargetLimit {
                bet,
                limit: bet.max(),
            }
        } else {
            BookRefusal::InsufficientBalance {
                balance: self.balance(),
                cover: Cover::Chip,
            }
        }
    }

    fn remove(&mut self, bet: Bet) -> Result<(), BookRefusal> {
        if self.stake(bet) == 0 {
            return Err(BookRefusal::NothingOnTarget { bet });
        }
        // The chip is always a positive multiple of the step, which is all the crate checks.
        if self.table.remove(bet, self.chip).is_err() {
            return Err(BookRefusal::StakeStep);
        }
        self.pushed();
        Ok(())
    }

    fn double(&mut self) -> Result<(), BookRefusal> {
        let added = self.table.book.clone();
        if self.table.double().is_err() {
            return Err(self.name_added(&added, BookRefusal::EmptyBook, Cover::Double));
        }
        self.pushed();
        Ok(())
    }

    fn rebet(&mut self) -> Result<(), BookRefusal> {
        if !self.table.book.is_empty() {
            return Err(BookRefusal::BookNotEmpty);
        }
        let added = self.table.last_book.clone();
        if self.table.repeat().is_err() {
            return Err(
                match self.name_added(&added, BookRefusal::NoPreviousBook, Cover::Chip) {
                    BookRefusal::InsufficientBalance { .. } => {
                        BookRefusal::NoAffordablePreviousBook
                    }
                    other => other,
                },
            );
        }
        self.pushed();
        Ok(())
    }

    /// The favourite becomes the crate's last book, `repeat` adds it as one undo step, and
    /// the real last book is put back, accepted or not.
    fn place_favourite(&mut self, favourite: &PublicBook) -> Result<(), BookRefusal> {
        let added = favourite
            .iter()
            .map(|(id, stake)| Ok((target_bet(id)?, *stake)))
            .collect::<Result<Stakes, BookRefusal>>()?;
        // The crate's `add_book` checks no step; a favourite arrives from outside the table.
        if added
            .values()
            .any(|stake| *stake <= 0 || stake % STAKE_QUANTUM != 0)
        {
            return Err(BookRefusal::StakeStep);
        }
        // A stake over its target's maximum is one the crate refuses; it is named here, so
        // the crate never sums stakes near the integer limit.
        if added.iter().any(|(bet, stake)| *stake > Bet::max(*bet)) {
            return Err(self.name_added(&added, BookRefusal::EmptyBook, Cover::Favourite));
        }
        let last = std::mem::replace(&mut self.table.last_book, added.clone());
        let result = self.table.repeat();
        self.table.last_book = last;
        if result.is_err() {
            return Err(self.name_added(&added, BookRefusal::EmptyBook, Cover::Favourite));
        }
        self.pushed();
        Ok(())
    }

    /// Names a refused `Table::add_book(added)` (double, repeat) from the crate's facts, in
    /// its order: an empty book, the cost against the balance, the first target over its
    /// maximum.
    fn name_added(&self, added: &Stakes, empty: BookRefusal, cover: Cover) -> BookRefusal {
        if added.is_empty() {
            return empty;
        }
        let cost = added
            .values()
            .fold(0_i64, |sum, stake| sum.saturating_add(*stake));
        if cost > self.table.balance {
            return BookRefusal::InsufficientBalance {
                balance: self.table.balance,
                cover,
            };
        }
        Bet::ALL
            .into_iter()
            .find(|bet| {
                self.stake(*bet)
                    .saturating_add(added.get(bet).copied().unwrap_or(0))
                    > Bet::max(*bet)
            })
            .map_or(empty, |bet| BookRefusal::TargetLimit {
                bet,
                limit: bet.max(),
            })
    }
}

/// The roster target `id`.
///
/// # Errors
/// `unknown_target`.
pub fn target_bet(id: &str) -> Result<Bet, BookRefusal> {
    roster::bet(id).ok_or(BookRefusal::UnknownTarget)
}

/// `stakes` by roster target ID.
#[must_use]
pub fn public(stakes: &Stakes) -> PublicBook {
    stakes
        .iter()
        .map(|(bet, stake)| (target_id(*bet).to_owned(), *stake))
        .collect()
}

/// What a favourite of `book` shows: the fewest of the table's chips that make it up (the
/// chips are a canonical system, so the largest that fits first is fewest); Dragon Tiger
/// covers no numbers.
///
/// # Errors
/// `unknown_target`.
pub fn describe(book: &PublicBook) -> Result<BookFacts, BookRefusal> {
    // The felt's order (and Tab's): Dragon, Tie, Suited Tie, Tiger.
    const FELT: [Bet; 4] = [Bet::Dragon, Bet::Tie, Bet::SuitedTie, Bet::Tiger];
    let mut chips = 0_u32;
    let mut backed = Vec::new();
    for (id, stake) in book {
        backed.push(target_bet(id)?);
        let mut left = *stake;
        for chip in CHIPS.iter().rev() {
            chips = chips.saturating_add(u32::try_from(left / chip).unwrap_or(u32::MAX));
            left %= chip;
        }
    }
    // The drawer's "numbers": the targets the book backs, by name (DT-04).
    let numbers = FELT
        .iter()
        .filter(|bet| backed.contains(bet))
        .map(|bet| bet.name().to_owned())
        .collect();
    Ok(BookFacts { chips, numbers })
}

/// One spot of a book as a favourite or the drawer reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SpotSummary {
    pub target: String,
    pub name: String,
    pub stake: i64,
    /// The spot's own maximum stake (`Bet::max`).
    pub limit: i64,
}

/// What a book says about itself, from its own facts: each staked spot in the table's
/// order (`Bet::ALL`), the total and the table's limit (the sum of the spots' maxima).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BookSummary {
    pub spots: Vec<SpotSummary>,
    pub total: i64,
    pub table_limit: i64,
}

/// The summary of `book`, a book from outside the table (a favourite, a saved hand).
///
/// # Errors
/// `unknown_target`, `stake_step` for a stake that is not a positive multiple of the step,
/// and `target_limit` (with the limit) for a stake over its spot's maximum, in that order.
pub fn book_summary(book: &PublicBook) -> Result<BookSummary, BookRefusal> {
    let stakes = book
        .iter()
        .map(|(id, stake)| Ok((target_bet(id)?, *stake)))
        .collect::<Result<Stakes, BookRefusal>>()?;
    if stakes
        .values()
        .any(|stake| *stake <= 0 || stake % STAKE_QUANTUM != 0)
    {
        return Err(BookRefusal::StakeStep);
    }
    if let Some((bet, _)) = stakes.iter().find(|(bet, stake)| **stake > Bet::max(**bet)) {
        return Err(BookRefusal::TargetLimit {
            bet: *bet,
            limit: Bet::max(*bet),
        });
    }
    Ok(BookSummary {
        spots: stakes
            .iter()
            .map(|(bet, stake)| SpotSummary {
                target: target_id(*bet).into(),
                name: bet.name().into(),
                stake: *stake,
                limit: Bet::max(*bet),
            })
            .collect(),
        total: stakes.values().sum(),
        table_limit: Bet::ALL.into_iter().map(Bet::max).sum(),
    })
}

/// `GameModule::describe_book` for this table (DT-02 wires it): the facts a favourite of
/// `book` carries, once [`book_summary`] has found the book one the table could hold. The
/// stakes and total travel in the favourite's own `book` and `amount`.
///
/// # Errors
/// [`book_summary`]'s refusals, as refusal values.
pub fn describe_book(book: &PublicBook) -> Result<BookFacts, Refusal> {
    book_summary(book)?;
    Ok(describe(book)?)
}
