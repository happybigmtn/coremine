//! The refusal codes of the boosted book (grill Q39, Q40). The rule crate decides
//! every book edit and refuses with its own strings, some of which carry the reference's
//! marks or another currency (Q10). The module never forwards them: after the crate has
//! refused, [`name`] asks the crate's own public predicates, in the crate's order, which
//! rule refused, and the refusal carries EDGE's text. The crate decides; this file only
//! names. A property test drives random edits against the crate's `Table` and checks that
//! [`name`] finds a code exactly when the crate refuses.
use craps_terminal::boosted_baccarat::rules::{Bet, Table};
use std::collections::BTreeMap;

/// The card count (burns included) from which the crate holds each Pair to a fifth of the
/// main book: the literal in the crate table's `eligibility`, `remove` and `add_book`
/// (`craps_terminal::boosted_baccarat::rules::Table`). A test drives the crate's table across it and checks that the crate's first
/// over-fifth refusal comes on the coup this flag first holds (grill F10).
pub const LATE_SHOE_CARDS: usize = 312;

/// The share of the main book a Pair may hold late in the shoe: a fifth.
pub const PAIR_SHARE_DIVISOR: i64 = 5;

/// The stake step and minimum: whole CHIP (`Rules::stake_allowed`).
pub const STAKE_QUANTUM: i64 = 100;

/// Why an edit changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The target is not on the table's roster.
    UnknownTarget,
    /// The target would pass its maximum stake.
    TargetLimit {
        limit: i64,
    },
    /// Below the stake step or minimum.
    BelowStep {
        quantum: i64,
    },
    /// The balance does not cover the stake and its fee.
    InsufficientBalance,
    /// Late in the shoe a Pair may hold no more than a fifth of the main book.
    PairLateShoe {
        limit: i64,
    },
    /// Late in the shoe, removing this main stake would leave a Pair above its fifth.
    PairDependent,
    NothingOnTarget,
    NothingToUndo,
    /// Double, a favourite or a commit needs a book.
    EmptyBook,
    /// Rebet needs an empty book.
    BookNotEmpty,
    /// Rebet needs a settled book.
    NoPreviousBook,
    /// The book is committed.
    BetsClosed,
    /// Not one of the table's chips.
    ChipUnavailable {
        value: i64,
    },
    /// A command of another table's grammar (the racetrack's neighbours).
    NotAtThisTable,
    /// The crate refused an edit no predicate names: a bug the property test guards.
    Unnamed,
}

impl Refusal {
    /// The stable code a refusal reply carries (its `rule`).
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::UnknownTarget => "unknown_target",
            Self::TargetLimit { .. } => "target_limit",
            Self::BelowStep { .. } => "below_step",
            Self::InsufficientBalance => "insufficient_balance",
            Self::PairLateShoe { .. } => "pair_late_shoe",
            Self::PairDependent => "pair_dependent",
            Self::NothingOnTarget => "nothing_on_target",
            Self::NothingToUndo => "nothing_to_undo",
            Self::EmptyBook => "empty_book",
            Self::BookNotEmpty => "book_not_empty",
            Self::NoPreviousBook => "no_previous_book",
            Self::BetsClosed => "bets_closed",
            Self::ChipUnavailable { .. } => "chip_unavailable",
            Self::NotAtThisTable => "not_at_this_table",
            Self::Unnamed => "table_refused",
        }
    }

    /// The amount the refusal ran into, in cents, when it has one (the reply's
    /// `live_limit`, which each surface writes in the table's unit).
    #[must_use]
    pub fn live_limit(self) -> Option<i64> {
        match self {
            Self::TargetLimit { limit } | Self::PairLateShoe { limit } => Some(limit),
            Self::BelowStep { quantum } => Some(quantum),
            Self::ChipUnavailable { value } => Some(value),
            _ => None,
        }
    }
}

/// EDGE's words for each refusal. No amount is written: it travels as `live_limit`.
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnknownTarget => "That spot is not on this table",
            Self::TargetLimit { .. } => "Over this spot's limit",
            Self::BelowStep { .. } => "Stakes are whole chips of at least 1",
            Self::InsufficientBalance => "The balance must cover the stake and its 20% fee",
            Self::PairLateShoe { .. } => {
                "Late in the shoe a Pair may hold at most a fifth of the main bets"
            }
            Self::PairDependent => "Late in the shoe, remove the Pair before this main bet",
            Self::NothingOnTarget => "No chips on that spot",
            Self::NothingToUndo => "No edit to undo",
            Self::EmptyBook => "Place a bet first",
            Self::BookNotEmpty => "Clear the felt before rebetting",
            Self::NoPreviousBook => "No previous book to rebet",
            Self::BetsClosed => "Bets are closed",
            Self::ChipUnavailable { .. } => "That chip is not offered at this table",
            Self::NotAtThisTable => "Not offered at this table",
            Self::Unnamed => "The table refused that edit",
        })
    }
}

impl std::error::Error for Refusal {}

/// Which book edit the crate is asked to make, so that [`name`] can ask its predicates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrateEdit {
    /// `Table::place(bet, amount)`.
    Place { bet: Bet, amount: i64 },
    /// `Table::remove(bet, amount)`.
    Remove { bet: Bet, amount: i64 },
    /// `Table::double`: the crate's `add_book` of the book onto itself.
    Double,
    /// `Table::repeat`: the crate's `add_book` of its last book.
    Repeat,
    /// A favourite through `Table::repeat`, with the favourite standing in as the last book
    /// for that one call (grill Q35): the crate's `add_book`, all or nothing, one undo step.
    Favourite(BTreeMap<Bet, i64>),
}

impl CrateEdit {
    /// Asks the crate's `table` to make the edit.
    ///
    /// # Errors
    /// The crate's own refusal string, which never leaves the module.
    pub fn apply(&self, table: &mut Table) -> Result<(), String> {
        match self {
            Self::Place { bet, amount } => table.place(*bet, *amount),
            Self::Remove { bet, amount } => table.remove(*bet, *amount),
            Self::Double => table.double(),
            Self::Repeat => table.repeat(),
            Self::Favourite(book) => {
                let last = std::mem::replace(&mut table.last_book, book.clone());
                let added = table.repeat();
                table.last_book = last;
                added
            }
        }
    }

    /// The book the crate's `add_book` adds, and the refusal of an empty one.
    fn added(&self, table: &Table) -> Option<(BTreeMap<Bet, i64>, Refusal)> {
        match self {
            Self::Double => Some((table.book.clone(), Refusal::EmptyBook)),
            Self::Repeat => Some((table.last_book.clone(), Refusal::NoPreviousBook)),
            Self::Favourite(book) => Some((book.clone(), Refusal::EmptyBook)),
            Self::Place { .. } | Self::Remove { .. } => None,
        }
    }
}

/// Whether the crate's late-shoe Pair rule is in force at `table`: its own card count,
/// burns included, never the shoe view's numbers (grill F10).
#[must_use]
pub fn late_shoe(table: &Table) -> bool {
    table.cards_dealt >= LATE_SHOE_CARDS
}

/// The main book's stake: Player, Banker and Tie.
fn main_book(book: &BTreeMap<Bet, i64>) -> i64 {
    [Bet::Player, Bet::Banker, Bet::Tie]
        .iter()
        .map(|bet| book.get(bet).copied().unwrap_or(0))
        .sum()
}

/// The most a Pair may hold over `book` late in the shoe.
#[must_use]
pub fn pair_cap(book: &BTreeMap<Bet, i64>) -> i64 {
    main_book(book) / PAIR_SHARE_DIVISOR
}

/// The rule that refuses `edit` at `table`, asked of the crate's public predicates in the
/// crate's order (`Rules::max`, `Rules::stake_allowed`, `Rules::fee` against the balance,
/// the late-shoe count with the main book); `None` when none holds. The caller asks only
/// after the crate refused.
#[must_use]
pub fn name(table: &Table, edit: &CrateEdit) -> Option<Refusal> {
    let rules = table.rules;
    let late = late_shoe(table);
    match edit {
        CrateEdit::Place { bet, amount } => {
            let stake = table.book.get(bet).copied().unwrap_or(0) + amount;
            if stake > rules.max(*bet) {
                return Some(Refusal::TargetLimit {
                    limit: rules.max(*bet),
                });
            }
            if *amount <= 0 || !rules.stake_allowed(*bet, stake) {
                return Some(Refusal::BelowStep {
                    quantum: STAKE_QUANTUM,
                });
            }
            if amount + rules.fee(*amount) > table.balance {
                return Some(Refusal::InsufficientBalance);
            }
            let cap = pair_cap(&table.book);
            (late && bet.pair() && stake > cap).then_some(Refusal::PairLateShoe { limit: cap })
        }
        CrateEdit::Remove { bet, amount } => {
            let current = table.book.get(bet).copied().unwrap_or(0);
            let removed = current.min(*amount);
            if removed <= 0 {
                return None;
            }
            let mut next = table.book.clone();
            if removed == current {
                next.remove(bet);
            } else {
                next.insert(*bet, current - removed);
            }
            let cap = pair_cap(&next);
            (late && next.iter().any(|(b, s)| b.pair() && *s > cap))
                .then_some(Refusal::PairDependent)
        }
        CrateEdit::Double | CrateEdit::Repeat | CrateEdit::Favourite(_) => {
            let (book, empty) = edit.added(table)?;
            if book.is_empty() {
                return Some(empty);
            }
            let amount: i64 = book.values().map(|s| s + rules.fee(*s)).sum();
            if amount > table.balance {
                return Some(Refusal::InsufficientBalance);
            }
            let mut candidate = table.book.clone();
            for (bet, stake) in &book {
                *candidate.entry(*bet).or_default() += stake;
            }
            if let Some((bet, _)) = candidate.iter().find(|(b, s)| **s > rules.max(**b)) {
                return Some(Refusal::TargetLimit {
                    limit: rules.max(*bet),
                });
            }
            let cap = pair_cap(&candidate);
            (late && candidate.iter().any(|(b, s)| b.pair() && *s > cap))
                .then_some(Refusal::PairLateShoe { limit: cap })
        }
    }
}
