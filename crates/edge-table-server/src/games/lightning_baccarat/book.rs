//! The book of a boosted table (grill Q33–Q40), generic over the rule crate's
//! `&'static Rules`: one crate `Table` holds the shoe, the book, its undo stack and the last
//! book, and owns every edit. This model only maps the shared grammar onto it, keeps the
//! selected chip and the round phase, and names the crate's refusals ([`super::refusals`]).
//! It holds no presentation: names and payout lines are the roster's.
//!
//! Money (Q34, Q38): the ledger tells the model the identity's spendable amount
//! ([`BookModel::observe_spendable`]). Before every edit the crate's `balance` is set to
//! `spendable − active()` (stakes plus fees), because the crate's undo restores a stale
//! balance snapshot (grill F2); the model reports [`BookModel::balance`] from the
//! spendable, never the crate's `balance` read back. A 1.00 chip moves the total bet by
//! 1.00 and the balance by 1.20.
use super::refusals::{self, CrateEdit, Refusal, STAKE_QUANTUM};
use craps_terminal::boosted_baccarat::rules::{Bet, Round, Rules, Table};
use std::collections::BTreeMap;

/// A book: each target's stake in cents.
pub type Book = BTreeMap<Bet, i64>;

/// One edit of the book in the shared grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookCommand {
    SelectChip {
        value: i64,
    },
    /// `chips` of the selected chip on `target`, as one edit.
    Place {
        target: Bet,
        chips: u32,
    },
    /// One selected chip off `target`, or what is left of its stake.
    Remove {
        target: Bet,
    },
    Undo,
    Clear,
    /// Every stake doubled as one edit, refused whole if any would pass a limit (Q36).
    Double,
    /// The last settled book onto an empty felt.
    Rebet,
}

/// Where the book is in its round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Open,
    /// Committed: closed to edits until it settles or is released.
    Committed,
}

/// One boosted table's book, chip and phase.
pub struct BookModel {
    table: Table,
    spendable: i64,
    chip: i64,
    phase: Phase,
}

impl BookModel {
    /// A table of `rules` on the crate's shoe of `seed`, for an identity with `spendable`
    /// cents, on the smallest chip.
    #[must_use]
    pub fn new(rules: &'static Rules, seed: u64, spendable: i64) -> Self {
        Self::from_table(Table::new(seed, rules), spendable)
    }

    /// The model over an existing crate table (its shoe, history and last book kept).
    #[must_use]
    pub fn from_table(table: Table, spendable: i64) -> Self {
        let chip = table.rules.chips.first().copied().unwrap_or(STAKE_QUANTUM);
        let mut model = Self {
            table,
            spendable,
            chip,
            phase: Phase::Open,
        };
        model.sync();
        model
    }

    /// The crate's table, read only (its shoe for quotes, its counts for the shoe view).
    #[must_use]
    pub fn table(&self) -> &Table {
        &self.table
    }

    #[must_use]
    pub fn rules(&self) -> &'static Rules {
        self.table.rules
    }

    #[must_use]
    pub fn book(&self) -> &Book {
        &self.table.book
    }

    /// The last settled book, which rebet restores.
    #[must_use]
    pub fn previous(&self) -> &Book {
        &self.table.last_book
    }

    #[must_use]
    pub fn chip(&self) -> i64 {
        self.chip
    }

    #[must_use]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The sum of stakes (`total_bet`).
    #[must_use]
    pub fn total_bet(&self) -> i64 {
        self.table.principal()
    }

    /// The fees on the book: a fifth of each stake.
    #[must_use]
    pub fn fees(&self) -> i64 {
        self.table.fees()
    }

    /// What is left to place: the spendable amount less stakes and fees.
    #[must_use]
    pub fn balance(&self) -> i64 {
        self.spendable - self.table.active()
    }

    /// Whether the late-shoe Pair rule is in force (the crate's own card count).
    #[must_use]
    pub fn late_shoe(&self) -> bool {
        refusals::late_shoe(&self.table)
    }

    /// The most `target` may hold now: its maximum, and late in the shoe a Pair's fifth of
    /// the main book.
    #[must_use]
    pub fn live_max(&self, target: Bet) -> i64 {
        let max = self.table.rules.max(target);
        if target.pair() && self.late_shoe() {
            max.min(refusals::pair_cap(&self.table.book))
        } else {
            max
        }
    }

    /// Takes the ledger's spendable amount (a deposit, a credit, another table).
    pub fn observe_spendable(&mut self, spendable: i64) {
        self.spendable = spendable;
        self.sync();
    }

    /// The crate's balance as the spendable amount less the book (grill Q34, F2).
    fn sync(&mut self) {
        self.table.balance = self.balance();
    }

    /// Applies one edit, or refuses it and changes nothing.
    ///
    /// # Errors
    /// The refusal, named from the crate's predicates.
    pub fn apply(&mut self, command: BookCommand) -> Result<(), Refusal> {
        if self.phase == Phase::Committed {
            return Err(Refusal::BetsClosed);
        }
        match command {
            BookCommand::SelectChip { value } => {
                if !self.table.rules.chips.contains(&value) {
                    return Err(Refusal::ChipUnavailable { value });
                }
                self.chip = value;
                Ok(())
            }
            BookCommand::Place { target, chips } => self.crate_edit(&CrateEdit::Place {
                bet: target,
                amount: self.chip * i64::from(chips),
            }),
            BookCommand::Remove { target } => {
                // The crate takes nothing off an empty spot and says nothing; the shared
                // grammar refuses it.
                if !self.table.book.contains_key(&target) {
                    return Err(Refusal::NothingOnTarget);
                }
                self.crate_edit(&CrateEdit::Remove {
                    bet: target,
                    amount: self.chip,
                })
            }
            BookCommand::Undo => {
                // Every crate edit that records an undo step changes the book, so an undo
                // that leaves the book as it was found the crate's stack empty.
                let before = self.table.book.clone();
                self.sync();
                self.table.undo();
                self.sync();
                if self.table.book == before {
                    return Err(Refusal::NothingToUndo);
                }
                Ok(())
            }
            BookCommand::Clear => {
                self.sync();
                self.table.clear();
                self.sync();
                Ok(())
            }
            BookCommand::Double => self.crate_edit(&CrateEdit::Double),
            BookCommand::Rebet => {
                if !self.table.book.is_empty() {
                    return Err(Refusal::BookNotEmpty);
                }
                self.crate_edit(&CrateEdit::Repeat)
            }
        }
    }

    /// Adds a saved favourite's `book` to the felt as one edit and one undo step, all or
    /// nothing, through the crate's own `repeat` (grill Q35, F3). Each stake must be one
    /// the crate settles (`Rules::stake_allowed`).
    ///
    /// # Errors
    /// `BetsClosed`, `EmptyBook`, a stake off the step or over its maximum, or the crate's
    /// refusal of the whole book.
    pub fn place_book(&mut self, book: &Book) -> Result<(), Refusal> {
        if self.phase == Phase::Committed {
            return Err(Refusal::BetsClosed);
        }
        let rules = self.table.rules;
        if let Some((bet, stake)) = book
            .iter()
            .find(|(bet, stake)| !rules.stake_allowed(**bet, **stake))
        {
            return Err(if *stake > rules.max(*bet) {
                Refusal::TargetLimit {
                    limit: rules.max(*bet),
                }
            } else {
                Refusal::BelowStep {
                    quantum: STAKE_QUANTUM,
                }
            });
        }
        self.crate_edit(&CrateEdit::Favourite(book.clone()))
    }

    /// Closes the book to edits and returns it.
    ///
    /// # Errors
    /// `EmptyBook` with nothing on the felt, `BetsClosed` when already committed.
    pub fn commit(&mut self) -> Result<Book, Refusal> {
        if self.phase == Phase::Committed {
            return Err(Refusal::BetsClosed);
        }
        if self.table.book.is_empty() {
            return Err(Refusal::EmptyBook);
        }
        self.phase = Phase::Committed;
        Ok(self.table.book.clone())
    }

    /// The ledger refused the committed book: it stays on the felt and bets reopen.
    pub fn release(&mut self) {
        self.phase = Phase::Open;
    }

    /// The crate's own reshuffle before a quote (D72): a new shoe when fewer than six cards
    /// remain. Whether a new shoe began: the crate restarts its card count at the burn.
    pub fn reshuffle_if_short(&mut self) -> bool {
        let before = self.table.cards_dealt;
        self.table.reshuffle_if_short();
        self.table.cards_dealt < before
    }

    /// The crate's coup off the shoe: the hand, then the charged cards (`Table::next_round`).
    pub fn next_round(&mut self) -> Round {
        self.table.next_round()
    }

    /// The crate's settlement of the committed book on `round` (`Table::settle`): the book
    /// becomes the previous book and bets reopen. Should the crate refuse (it cannot for a
    /// book the economy accepted on a round it dealt, grill Q45), the felt is cleared all the
    /// same, since the ledger has already settled it.
    ///
    /// # Errors
    /// The crate's refusal.
    pub fn settle(&mut self, round: Round) -> Result<(), String> {
        let settled = self.table.settle(round);
        if settled.is_err() {
            self.table.clear();
        }
        self.phase = Phase::Open;
        self.sync();
        settled
    }

    /// Asks the crate to make `edit` on a balance synced from the spendable amount, and
    /// names its refusal.
    fn crate_edit(&mut self, edit: &CrateEdit) -> Result<(), Refusal> {
        self.sync();
        let outcome = edit.apply(&mut self.table);
        let named = outcome
            .as_ref()
            .err()
            .map(|_| refusals::name(&self.table, edit).unwrap_or(Refusal::Unnamed));
        self.sync();
        named.map_or(Ok(()), Err)
    }
}
