//! The boosted book model (grill Q47–Q53, C6): the shared command grammar over one
//! `craps_terminal::boosted_baccarat::rules::Table`, which owns every book edit, the fee, the
//! limits, undo and the late-shoe Pair rule. The model only maps commands, keeps the wallet's
//! balance and names the crate's refusals ([`super::refusals`]).
//!
//! Balance (Q48, Q53): the wallet's spendable amount is the truth. Before each edit the model
//! sets `table.balance = spendable − table.active()`; it reports `balance = spendable −
//! active()` and `total_bet = principal()`, never `table.balance` read back (the crate's undo
//! restores a stale balance snapshot). A 1.00 chip moves `total_bet` by 1.00 and `balance` by
//! 1.20.
use super::{
    refusals::{self, Code, Stakes},
    roster::{self, target_id},
};
use crate::{
    favourites::BookFacts,
    game::{Edit, GameCommand},
    protocol::{EventBody, PublicBook, Refusal},
};
use craps_terminal::boosted_baccarat::rules::{Bet, Round, Rules, Settlement, Table};
use serde_json::{json, Value};

/// One target as the hover tooltip shows it before the seat prices it: the cost and the
/// ledger's live maximum are the seat's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetFacts {
    pub id: &'static str,
    pub name: &'static str,
    /// The base profit ratio before marks, `n` in `n:1`.
    pub payout: u16,
    /// The target's stake in the current book.
    pub stake: i64,
    /// The selected chip.
    pub chip: i64,
    /// The target's own maximum stake.
    pub limit: i64,
    /// What the table still lets the target take now, and the rule of whichever binds:
    /// `target_limit`, `insufficient_balance` or `pair_late_shoe`.
    pub room: i64,
    pub room_rule: &'static str,
}

/// One boosted table's book, chip and shoe.
pub struct Book {
    pub(super) table: Table,
    spendable: i64,
    chip: i64,
    closed: bool,
    late_shoe: bool,
    credit_pending: bool,
}

impl Book {
    /// An open, empty book on a fresh shoe of `Table::new(seed, rules)`, for an identity with
    /// `spendable` atomic units, on the smallest chip.
    #[must_use]
    pub fn new(seed: u64, rules: &'static Rules, spendable: i64) -> Self {
        let mut table = Table::new(seed, rules);
        table.reshuffle_if_short();
        let late_shoe = refusals::late_shoe(&mut table);
        let mut book = Self {
            table,
            spendable,
            chip: refusals::step(rules),
            closed: false,
            late_shoe,
            credit_pending: false,
        };
        book.sync();
        book
    }

    /// The table's rules.
    #[must_use]
    pub fn rules(&self) -> &'static Rules {
        self.table.rules
    }

    /// The book by roster ID.
    #[must_use]
    pub fn public_book(&self) -> PublicBook {
        public(&self.table.book)
    }

    /// The last settled book, which rebet restores.
    #[must_use]
    pub fn previous_book(&self) -> PublicBook {
        public(&self.table.last_book)
    }

    /// The sum of the stakes.
    #[must_use]
    pub fn total_bet(&self) -> i64 {
        self.table.principal()
    }

    /// The book's fees.
    #[must_use]
    pub fn fees(&self) -> i64 {
        self.table.fees()
    }

    /// What is left to place: spendable less the stakes and their fees.
    #[must_use]
    pub fn balance(&self) -> i64 {
        self.spendable - self.table.active()
    }

    /// The selected chip.
    #[must_use]
    pub fn chip(&self) -> i64 {
        self.chip
    }

    /// Whether the crate's late-shoe Pair rule is in force for the next coup, from the crate's
    /// own count of dealt cards.
    #[must_use]
    pub fn late_shoe(&self) -> bool {
        self.late_shoe
    }

    /// Whether the book is closed to edits.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// Takes the ledger's spendable amount (a deposit, a withdrawal, a credit).
    pub fn observe_spendable(&mut self, spendable: i64) {
        self.spendable = spendable;
        self.sync();
    }

    /// Applies one command of the shared grammar: a `book_changed` (or `chip_selected`) event,
    /// or the refusal that changed nothing.
    ///
    /// # Errors
    /// The refusal, named from the crate's predicates.
    pub fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        let rules = self.rules();
        self.sync();
        let result = self.apply(command);
        self.sync();
        result.map_err(|code| code.refusal(rules))
    }

    fn apply(&mut self, command: &GameCommand) -> Result<Edit, Code> {
        if self.closed {
            return Err(Code::BetsClosed);
        }
        let name = match command {
            GameCommand::SelectChip { value } => {
                if !self.rules().chips.contains(value) {
                    return Err(Code::ChipUnavailable);
                }
                self.chip = *value;
                return Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]));
            }
            GameCommand::PlaceNeighbours { .. } => return Err(Code::NotAtThisTable),
            GameCommand::Place { target, chips } => {
                let bet = target_of(target)?;
                let amount = i64::from(*chips) * self.chip;
                if self.table.place(bet, amount).is_err() {
                    return Err(refusals::name_place(&mut self.table, bet, amount));
                }
                "place"
            }
            GameCommand::Remove { target } => {
                let bet = target_of(target)?;
                let before = self.table.book.clone();
                if self.table.remove(bet, self.chip).is_err() {
                    return Err(refusals::name_remove(bet));
                }
                if self.table.book == before {
                    return Err(Code::NothingOnTarget { bet });
                }
                "remove"
            }
            GameCommand::Undo => {
                let before = self.table.book.clone();
                self.table.undo();
                if self.table.book == before {
                    return Err(Code::NothingToUndo);
                }
                "undo"
            }
            GameCommand::Clear => {
                if self.table.book.is_empty() {
                    return Err(Code::EmptyBook);
                }
                self.table.clear();
                "clear"
            }
            GameCommand::Double => {
                let added = self.table.book.clone();
                if self.table.double().is_err() {
                    return Err(refusals::name_add_book(
                        &mut self.table,
                        &added,
                        Code::EmptyBook,
                    ));
                }
                "double"
            }
            GameCommand::Rebet => {
                if !self.table.book.is_empty() {
                    return Err(Code::BookNotEmpty);
                }
                let added = self.table.last_book.clone();
                if self.table.repeat().is_err() {
                    return Err(refusals::name_add_book(
                        &mut self.table,
                        &added,
                        Code::NoPreviousBook,
                    ));
                }
                "rebet"
            }
            GameCommand::PlaceFavourite { book } => {
                let added = self.favourite(book)?;
                let last = std::mem::replace(&mut self.table.last_book, added.clone());
                let repeated = self.table.repeat();
                self.table.last_book = last;
                if repeated.is_err() {
                    return Err(refusals::name_add_book(
                        &mut self.table,
                        &added,
                        Code::EmptyBook,
                    ));
                }
                "place_favourite"
            }
        };
        Ok(Edit::events(vec![
            self.book_changed(name),
            self.game_state(),
        ]))
    }

    /// A favourite's book in the crate's terms. The crate's `add_book` checks maximums but not
    /// the step, so a stake that is not a whole chip of at least the minimum is refused here.
    fn favourite(&self, book: &PublicBook) -> Result<Stakes, Code> {
        let rules = self.rules();
        book.iter()
            .map(|(id, stake)| {
                let bet = target_of(id)?;
                if !rules.stake_allowed(bet, *stake) && *stake <= rules.max(bet) {
                    return Err(Code::BelowStep {
                        step: refusals::step(rules),
                    });
                }
                Ok((bet, *stake))
            })
            .collect()
    }

    /// The `book_changed` event of an accepted edit named `command`.
    #[must_use]
    pub fn book_changed(&self, command: &str) -> EventBody {
        EventBody::BookChanged {
            command: command.into(),
            book: self.public_book(),
            total_bet: self.total_bet(),
            balance: self.balance(),
            // No ledger book holds chips at this table: Runs are unavailable (the shoe is shared).
            locked: std::collections::BTreeSet::new(),
            reveal_at: None,
        }
    }

    /// The book on the felt as the fee line reads it: its stakes and their fees, the
    /// crate's `total_bet()` and `fees()`. The browser formats these and holds no fee rule.
    #[must_use]
    pub fn fee_line(&self) -> Value {
        json!({"stake": self.total_bet(), "fee": self.fees()})
    }

    /// This table's `game_state` between coups: no charged cards, the late-shoe badge and the
    /// book's stake and fee. It replaces the snapshot's `game` whole, so every state carries
    /// the book.
    #[must_use]
    pub fn state(&self) -> Value {
        json!({"charged": [], "late_shoe": self.late_shoe, "book": self.fee_line()})
    }

    /// The unpaced `game_state` an accepted edit or a movement emits beside its `book_changed`.
    #[must_use]
    pub fn game_state(&self) -> EventBody {
        EventBody::GameState {
            state: self.state(),
            reveal_at: None,
        }
    }

    /// Account movements update the felt at once; a coup's credit leaves its committed fee line
    /// visible until the scheduled clearing state.
    pub fn after_movement(&mut self) -> Vec<EventBody> {
        if std::mem::take(&mut self.credit_pending) {
            Vec::new()
        } else {
            vec![self.book_changed("credited"), self.game_state()]
        }
    }

    /// Closes the book to edits for a commit and returns it.
    ///
    /// # Errors
    /// `empty_book` with nothing on the table, `bets_closed` when already closed.
    pub fn close(&mut self) -> Result<PublicBook, Refusal> {
        let rules = self.rules();
        if self.closed {
            return Err(Code::BetsClosed.refusal(rules));
        }
        if self.table.book.is_empty() {
            return Err(Code::EmptyBook.refusal(rules));
        }
        self.closed = true;
        Ok(self.public_book())
    }

    /// The commit was refused: the book stays and bets reopen.
    pub fn reopen(&mut self) {
        self.closed = false;
    }

    /// Deals the next coup from the crate's shoe, settles the book on it (the book becomes the
    /// previous book), runs the crate's reshuffle check and reopens bets. Returns the round
    /// and the gross the crate returned. The ledger's credit reaches the model through
    /// [`Self::observe_spendable`].
    ///
    /// # Errors
    /// `settle_refused` if the crate refuses to settle its own round.
    pub fn settle_coup(&mut self) -> Result<(Round, i64), Refusal> {
        self.sync();
        let round = self.table.next_round();
        self.settle_drawn(round.clone())?;
        let gross = self.table.settlements.iter().map(|s| s.gross).sum();
        Ok((round, gross))
    }

    /// Finishes a round already drawn inside the seat's economy call. No second draw occurs.
    pub(super) fn settle_drawn(&mut self, round: Round) -> Result<(), Refusal> {
        self.table.settle(round).map_err(|_| {
            Refusal::new(
                "settle_refused",
                "The table could not settle this coup",
                None,
            )
        })?;
        self.table.reshuffle_if_short();
        self.late_shoe = refusals::late_shoe(&mut self.table);
        self.closed = false;
        self.credit_pending = true;
        self.sync();
        Ok(())
    }

    /// The crate's settlements of the last coup, per target.
    #[must_use]
    pub fn settlements(&self) -> &[Settlement] {
        &self.table.settlements
    }

    /// One target as the tooltip shows it before pricing.
    ///
    /// # Errors
    /// `unknown_target` for an ID that is not on the roster.
    pub fn target(&self, id: &str) -> Result<TargetFacts, Refusal> {
        let rules = self.rules();
        let bet = target_of(id).map_err(|code| code.refusal(rules))?;
        let step = refusals::step(rules);
        let stake = self.table.book.get(&bet).copied().unwrap_or(0);
        let fits = |amount: i64| self.table.eligibility(bet, amount).is_ok();
        let (mut low, mut high) = (0, rules.max(bet) / step);
        while low < high {
            let mid = (low + high + 1) / 2;
            if fits(mid * step) {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        let room = low * step;
        let by_limit = (rules.max(bet) - stake).max(0);
        let mut affordable = 0;
        while affordable + step + rules.fee(affordable + step) <= self.table.balance
            && affordable + step <= by_limit
        {
            affordable += step;
        }
        let room_rule = if room >= by_limit {
            "target_limit"
        } else if room >= affordable && affordable < by_limit {
            "insufficient_balance"
        } else {
            "pair_late_shoe"
        };
        Ok(TargetFacts {
            id: target_id(bet),
            name: bet.name(),
            payout: roster::payout(rules, bet),
            stake,
            chip: self.chip,
            limit: rules.max(bet),
            room,
            room_rule,
        })
    }

    /// What a favourite of `book` shows: the fewest of the table's chips that make each stake
    /// up, and the targets it covers by name in roster order.
    ///
    /// # Errors
    /// `unknown_target`, `target_limit` for a stake over its target's maximum (no favourite
    /// can hold one, and the chip count is sized by the stake), or `below_step` for a stake
    /// the chips cannot make up.
    pub fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        let rules = self.rules();
        let stakes = self.favourite(book).map_err(|code| code.refusal(rules))?;
        if let Some((bet, _)) = stakes
            .iter()
            .find(|(bet, stake)| **stake > rules.max(**bet))
        {
            return Err(Code::TargetLimit {
                bet: *bet,
                limit: rules.max(*bet),
            }
            .refusal(rules));
        }
        let mut chips = 0_u32;
        for stake in stakes.values() {
            chips += fewest_chips(rules.chips, *stake).ok_or_else(|| {
                Code::BelowStep {
                    step: refusals::step(rules),
                }
                .refusal(rules)
            })?;
        }
        let numbers = stakes.keys().map(|bet| bet.name().to_owned()).collect();
        Ok(BookFacts { chips, numbers })
    }

    fn sync(&mut self) {
        self.table.balance = self.spendable - self.table.active();
    }
}

fn target_of(id: &str) -> Result<Bet, Code> {
    roster::bet(id).ok_or(Code::UnknownTarget)
}

fn public(stakes: &Stakes) -> PublicBook {
    stakes
        .iter()
        .map(|(bet, stake)| (target_id(*bet).to_owned(), *stake))
        .collect()
}

/// The fewest of `chips` summing to `stake`, if they can.
fn fewest_chips(chips: &[i64], stake: i64) -> Option<u32> {
    let step = chips.iter().copied().min()?;
    if step <= 0 || stake < 0 || stake % step != 0 {
        return None;
    }
    let units = usize::try_from(stake / step).ok()?;
    let mut best: Vec<Option<u32>> = vec![None; units + 1];
    best[0] = Some(0);
    for total in 1..=units {
        best[total] = chips
            .iter()
            .filter_map(|chip| usize::try_from(chip / step).ok())
            .filter(|chip| *chip >= 1 && *chip <= total)
            .filter_map(|chip| best[total - chip].map(|n| n + 1))
            .min();
    }
    best[units]
}
