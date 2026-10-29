//! The book: an ordered list of Main placements, validated by replaying it through the rule
//! crate's `Table::place` on a scratch table (the card-table book model, grill log Q92), each
//! placement also reserving its equal fee as the terminal's `App::place` does
//! (`src/lightning_blackjack/app.rs:129-192`). Undo, clear, double, rebet and favourites each
//! produce a candidate list; the candidate is adopted only if its whole replay succeeds,
//! otherwise the edit is refused, named from the public predicates in [`predicates`], and
//! nothing changes.
//!
//! Money: the book is told the identity's spendable amount; `balance` is spendable less what
//! the book holds back, the Main and its fee
//! (`craps_terminal::blackjack::economy::Variant::reserved`). The book never moves money.
use super::{carry, refusals::BookRefusal};
use craps_terminal::blackjack::economy::{Boost, Variant, LIGHTNING_MAXIMUM, LIGHTNING_QUANTUM};
use craps_terminal::blackjack::rules::{Bet, Table};
use craps_terminal::lightning_blackjack::rules::{Lightning, CHIPS, MAX_HANDS};
use serde::Serialize;

/// How many edits undo remembers (the terminal keeps 128, `app.rs:146-148`).
pub const UNDO_DEPTH: usize = 128;

/// The smallest Main and its maximum: the terminal's range check (`app.rs:136-138`) over the
/// economy's quantum and limit (`craps_terminal::blackjack::economy::LIGHTNING_QUANTUM`,
/// `LIGHTNING_MAXIMUM`).
pub const MINIMUM: i64 = LIGHTNING_QUANTUM;
pub const MAXIMUM: i64 = LIGHTNING_MAXIMUM;

/// One card table and its carry state, configured exactly as the terminal configures them in
/// `App::new` (`src/lightning_blackjack/app.rs:56-65`): one split (`rules::MAX_HANDS`), no
/// double after a split, a fresh shoe every round, the table and its offer draw from one
/// seed (grill log Q90, Q91). The economics lane owns these values; a test compares them with
/// the terminal's `App` (F2).
#[must_use]
pub fn configured(seed: u64) -> (Table, Lightning) {
    let mut table = Table::new(seed);
    table.max_hands = MAX_HANDS;
    table.double_after_split = false;
    table.reshuffle_every_round = true;
    (table, Lightning::new(seed))
}

/// The fee a Main placement reserves: equal to the stake (`app.rs:160`, `pending_fee +=
/// amount`; the row's `fee_per_unit` is 1).
#[must_use]
pub fn fee_of(stake: i64) -> i64 {
    stake
}

/// Whether `stake` and its fee fit `balance`: the terminal's check (`app.rs:139-141`).
#[must_use]
pub fn fits(stake: i64, balance: i64) -> bool {
    stake.saturating_add(fee_of(stake)) <= balance
}

/// The spendable a book is replayed with when only its range and the table's own checks
/// apply: far above any Main and its fee, far below overflow.
const UNBOUNDED: i64 = i64::MAX / 4;

/// One chip on the spot and the part of it the cover pays at the carried multiplier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct SpotChip {
    pub value: i64,
    pub covered: i64,
}

/// A replayed book: its Main, its fee, what it holds back and each chip's covered part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Replay {
    pub main: i64,
    pub fee: i64,
    pub reserved: i64,
    pub spot: Vec<SpotChip>,
}

/// Replays `placements` onto a scratch table holding `spendable`, with a cover of `limit`:
/// each placement passes the terminal's range and fee checks and the crate's
/// `Table::can_place`, is placed, reserves its fee, and takes its covered part from what is
/// left of the cover (`app.rs:160-165`). The error is the first failure (never shown).
///
/// # Errors
/// A placement the table refuses.
pub fn replay(placements: &[i64], spendable: i64, limit: i64) -> Result<Replay, String> {
    let (mut table, mut lightning) = configured(0);
    table.balance = spendable;
    lightning.eligible_limit = limit;
    let mut spot = Vec::with_capacity(placements.len());
    for &amount in placements {
        if !(MINIMUM..=MAXIMUM).contains(&amount) {
            return Err("range".into());
        }
        if !fits(amount, table.balance) {
            return Err("fee".into());
        }
        table.place(0, Bet::Main, amount)?;
        table.balance -= fee_of(amount);
        lightning.pending_fee += fee_of(amount);
        let covered = (lightning.eligible_limit - lightning.allocated_lightning)
            .max(0)
            .min(amount);
        lightning.allocated_lightning += covered;
        spot.push(SpotChip {
            value: amount,
            covered,
        });
    }
    let reserved = Variant::Lightning(Boost::default()).reserved(&table);
    let main = table.seats[0].stakes[Bet::Main.index()];
    Ok(Replay {
        main,
        fee: reserved - table.active(),
        reserved,
        spot,
    })
}

/// Every refusal predicate that holds for adding `added` chips to a Main of `main` with
/// `balance` left (grill log Q134). They exclude one another by construction, so after the
/// crate refuses an edit exactly one holds, and none holds for an edit it accepts (a
/// property test asserts both).
#[must_use]
pub fn predicates(main: i64, balance: i64, added: &[i64]) -> Vec<BookRefusal> {
    let sum = added
        .iter()
        .fold(0_i64, |sum, chip| sum.saturating_add(*chip));
    let below = added.iter().any(|chip| *chip < MINIMUM) || sum % MINIMUM != 0;
    let over = !below && main.saturating_add(sum) > MAXIMUM;
    let short = !below && !over && !fits(sum, balance);
    let mut held = Vec::new();
    if below {
        held.push(BookRefusal::BelowMinimum { minimum: MINIMUM });
    }
    if over {
        held.push(BookRefusal::TargetLimit { limit: MAXIMUM });
    }
    if short {
        held.push(BookRefusal::InsufficientBalance {
            added: sum,
            needed: sum + fee_of(sum),
            available: balance,
        });
    }
    held
}

/// Where the book is in its hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Bets are open.
    Open,
    /// DEAL closed the book; the ledger has not answered.
    Committed,
    /// The ledger accepted the book; the hand is being played.
    Accepted,
}

/// A selection the book lowered because its chip and fee no longer fit the balance (F16).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Lowered {
    pub from: i64,
    pub to: i64,
}

/// One table's book, chip and phase.
#[derive(Clone, Debug)]
pub struct Book {
    spendable: i64,
    limit: i64,
    chip: i64,
    placements: Vec<i64>,
    history: Vec<Vec<i64>>,
    previous: Vec<i64>,
    /// What rebet repeated before the hand in play was accepted, restored if it is voided.
    prior: Vec<i64>,
    phase: Phase,
    current: Replay,
}

impl Book {
    /// An open, empty book for `spendable` cents, on the smallest affordable chip.
    #[must_use]
    pub fn new(spendable: i64) -> Self {
        let mut book = Self {
            spendable,
            limit: 0,
            chip: CHIPS[0],
            placements: Vec::new(),
            history: Vec::new(),
            previous: Vec::new(),
            prior: Vec::new(),
            phase: Phase::Open,
            current: Replay::default(),
        };
        book.refresh();
        book
    }

    #[must_use]
    pub fn chip(&self) -> i64 {
        self.chip
    }

    #[must_use]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    #[must_use]
    pub fn main(&self) -> i64 {
        self.current.main
    }

    #[must_use]
    pub fn fee(&self) -> i64 {
        self.current.fee
    }

    /// The cover the book was last replayed with (the held carry's L, or 0).
    #[must_use]
    pub fn limit(&self) -> i64 {
        self.limit
    }

    /// The covered part of the Main, min(Main, L).
    #[must_use]
    pub fn qualified(&self) -> i64 {
        carry::covered(self.current.main, self.limit)
    }

    #[must_use]
    pub fn spot(&self) -> &[SpotChip] {
        &self.current.spot
    }

    /// What is left to place: spendable less the Main and its fee.
    #[must_use]
    pub fn balance(&self) -> i64 {
        self.spendable - self.current.reserved
    }

    /// The last accepted Main's placements, which rebet repeats.
    #[must_use]
    pub fn previous(&self) -> &[i64] {
        &self.previous
    }

    /// Whether `chip` and its fee fit the balance now (grill log Q97).
    #[must_use]
    pub fn affordable(&self, chip: i64) -> bool {
        fits(chip, self.balance())
    }

    /// The identity's spendable amount changed (a deposit, a withdrawal, a credit).
    pub fn observe_spendable(&mut self, spendable: i64) -> Option<Lowered> {
        self.spendable = spendable;
        self.lower_chip()
    }

    /// The held carry's limit changed: the covered parts are allocated again.
    pub fn observe_cover(&mut self, limit: i64) {
        if limit != self.limit {
            self.limit = limit;
            self.refresh();
        }
    }

    /// Selects `value`, lowered to the largest affordable chip when it does not fit.
    ///
    /// # Errors
    /// Not one of the table's chips.
    pub fn select(&mut self, value: i64) -> Result<Option<Lowered>, BookRefusal> {
        if !CHIPS.contains(&value) {
            return Err(BookRefusal::ChipUnavailable { value });
        }
        self.chip = value;
        Ok(self.lower_chip())
    }

    /// `chips` of the selected chip on the Main (at least one), as one edit.
    ///
    /// # Errors
    /// The refusal that changed nothing.
    pub fn place(&mut self, chips: u32) -> Result<Option<Lowered>, BookRefusal> {
        // The count is the wire's: capped before allocating at one chip past the limit, so a
        // huge count is refused by the replay at `target_limit` like any other over-limit edit.
        let past_limit = (MAXIMUM - self.current.main).max(0) / self.chip + 1;
        let count = i64::from(chips.max(1)).min(past_limit);
        let added = vec![self.chip; usize::try_from(count).unwrap_or(1)];
        self.append(&added)
    }

    /// One chip of the selected value off the Main, or what is left of it (grill log Q93):
    /// the topmost chip of that value when the stack holds one, otherwise taken off the top
    /// with the change given back in the fewest chips.
    ///
    /// # Errors
    /// Nothing on the Main, or bets are closed.
    pub fn remove(&mut self) -> Result<Option<Lowered>, BookRefusal> {
        self.open()?;
        if self.placements.is_empty() {
            return Err(BookRefusal::NothingOnTarget);
        }
        let mut candidate = self.placements.clone();
        if let Some(at) = candidate.iter().rposition(|chip| *chip == self.chip) {
            candidate.remove(at);
        } else {
            let mut left = self.chip.min(self.current.main);
            while left > 0 {
                let Some(top) = candidate.pop() else { break };
                if top > left {
                    candidate.extend(fewest_chips(top - left));
                    left = 0;
                } else {
                    left -= top;
                }
            }
        }
        self.adopt(candidate, &[])
    }

    /// Restores the book before the last edit.
    ///
    /// # Errors
    /// No edit to undo, bets are closed, or the earlier book no longer fits the balance.
    pub fn undo(&mut self) -> Result<Option<Lowered>, BookRefusal> {
        self.open()?;
        let Some(candidate) = self.history.last().cloned() else {
            return Err(BookRefusal::NothingToUndo);
        };
        let grows: i64 = candidate.iter().sum::<i64>() - self.current.main;
        let added = if grows > 0 { vec![grows] } else { Vec::new() };
        self.try_candidate(&candidate, &added)?;
        self.history.pop();
        self.placements = candidate;
        self.refresh();
        Ok(self.lower_chip())
    }

    /// Takes the Main and its fee off the table, as one undo step.
    ///
    /// # Errors
    /// An empty book, or bets are closed.
    pub fn clear(&mut self) -> Result<Option<Lowered>, BookRefusal> {
        self.open()?;
        if self.placements.is_empty() {
            return Err(BookRefusal::EmptyBook);
        }
        self.adopt(Vec::new(), &[])
    }

    /// The Main twice over, all or nothing.
    ///
    /// # Errors
    /// An empty book, the Main's limit, the balance, or bets are closed.
    pub fn double(&mut self) -> Result<Option<Lowered>, BookRefusal> {
        self.open()?;
        if self.placements.is_empty() {
            return Err(BookRefusal::EmptyBook);
        }
        let added = self.placements.clone();
        self.append(&added)
    }

    /// The last accepted Main again, onto an empty book (grill log Q94).
    ///
    /// # Errors
    /// The book holds a Main, there is no earlier Main, it does not fit, or bets are closed.
    pub fn rebet(&mut self) -> Result<Option<Lowered>, BookRefusal> {
        self.open()?;
        if !self.placements.is_empty() {
            return Err(BookRefusal::BookNotEmpty);
        }
        if self.previous.is_empty() {
            return Err(BookRefusal::NoPreviousBook);
        }
        let added = self.previous.clone();
        self.append(&added)
    }

    /// A saved Main of `amount` added to the book in the fewest chips, as one edit, all or
    /// nothing.
    ///
    /// # Errors
    /// The amount is below the smallest Main, does not fit, or bets are closed.
    pub fn place_amount(&mut self, amount: i64) -> Result<Option<Lowered>, BookRefusal> {
        // `fewest_chips` keeps a favourite larger than any Main (a hand-edited file) whole.
        let added = if amount < MINIMUM {
            vec![amount]
        } else {
            fewest_chips(amount)
        };
        self.append(&added)
    }

    /// DEAL closes the book.
    ///
    /// # Errors
    /// An empty book, or one already closed.
    pub fn commit(&mut self) -> Result<(), BookRefusal> {
        self.open()?;
        if self.placements.is_empty() {
            return Err(BookRefusal::EmptyBook);
        }
        self.phase = Phase::Committed;
        Ok(())
    }

    /// The ledger refused the book: it stays on the table and bets reopen.
    pub fn release(&mut self) {
        if self.phase == Phase::Committed {
            self.phase = Phase::Open;
        }
    }

    /// The ledger accepted the book: it becomes the Main rebet repeats.
    pub fn accept(&mut self) {
        if self.phase == Phase::Committed {
            self.prior = std::mem::replace(&mut self.previous, self.placements.clone());
            self.phase = Phase::Accepted;
        }
    }

    /// The ledger voided the accepted book before any card of its hand was public: the wager
    /// is on the felt again, open, and rebet repeats what it did before (Codex 518956ab B2).
    pub fn void(&mut self) {
        if self.phase == Phase::Accepted {
            self.previous = std::mem::take(&mut self.prior);
            self.phase = Phase::Open;
        }
    }

    /// The hand is over: bets reopen on an empty book.
    pub fn finish(&mut self) -> Option<Lowered> {
        if self.phase == Phase::Accepted {
            self.placements.clear();
            self.history.clear();
            self.phase = Phase::Open;
            self.refresh();
        }
        self.lower_chip()
    }

    fn open(&self) -> Result<(), BookRefusal> {
        if self.phase == Phase::Open {
            Ok(())
        } else {
            Err(BookRefusal::BetsClosed)
        }
    }

    fn append(&mut self, added: &[i64]) -> Result<Option<Lowered>, BookRefusal> {
        self.open()?;
        let mut candidate = self.placements.clone();
        candidate.extend_from_slice(added);
        self.adopt(candidate, added)
    }

    /// Replays `candidate`, naming the crate's refusal from the predicates.
    ///
    /// The book is replayed with the money it already holds back plus the balance, so a
    /// placement passes the terminal's fee check only for money the edit adds. An edit that
    /// adds no money (remove, clear, an undo to a smaller book) never fails on the balance,
    /// even when a withdrawal has left less spendable than the book holds back (review of
    /// LJ-01): only the range and the table's own checks apply to it, as in [`Self::refresh`].
    fn try_candidate(&self, candidate: &[i64], added: &[i64]) -> Result<Replay, BookRefusal> {
        let refusal = || {
            predicates(self.current.main, self.balance(), added)
                .first()
                .copied()
                .unwrap_or(BookRefusal::Unnamed)
        };
        let replayed = replay(candidate, UNBOUNDED, self.limit).map_err(|_| refusal())?;
        if replayed.reserved > self.current.reserved
            && replayed.reserved - self.current.reserved > self.balance()
        {
            return Err(refusal());
        }
        Ok(replayed)
    }

    fn adopt(
        &mut self,
        candidate: Vec<i64>,
        added: &[i64],
    ) -> Result<Option<Lowered>, BookRefusal> {
        let replayed = self.try_candidate(&candidate, added)?;
        if self.history.len() == UNDO_DEPTH {
            self.history.remove(0);
        }
        self.history
            .push(std::mem::replace(&mut self.placements, candidate));
        self.current = replayed;
        Ok(self.lower_chip())
    }

    /// Recomputes the book's figures after a change of spendable or cover. An adopted list
    /// always passes the range and limit checks, so it is replayed without the balance.
    fn refresh(&mut self) {
        self.current = replay(&self.placements, UNBOUNDED, self.limit).unwrap_or_default();
    }

    /// The largest affordable chip in place of a selection that no longer fits; the smallest
    /// chip when none fits.
    fn lower_chip(&mut self) -> Option<Lowered> {
        if self.affordable(self.chip) {
            return None;
        }
        let to = CHIPS
            .iter()
            .rev()
            .copied()
            .find(|chip| self.affordable(*chip))
            .unwrap_or(CHIPS[0]);
        let from = std::mem::replace(&mut self.chip, to);
        (from != to).then_some(Lowered { from, to })
    }
}

/// How many placements `fewest_chips(amount)` makes, counted arithmetically so a Main of any
/// size (a hand-edited favourite) costs nothing to describe.
#[must_use]
pub fn fewest_chip_count(amount: i64) -> u64 {
    let mut left = amount.max(0);
    let mut count = 0_u64;
    for chip in CHIPS.iter().rev() {
        count = count.saturating_add(u64::try_from(left / chip).unwrap_or(u64::MAX));
        left %= chip;
    }
    count + u64::from(left > 0)
}

/// `amount` in the fewest of the table's chips, largest first; a remainder below the smallest
/// chip stays as one odd placement for the replay to refuse. An amount above the largest Main
/// stays one placement, so the list never outgrows the largest Main's.
#[must_use]
pub fn fewest_chips(amount: i64) -> Vec<i64> {
    if amount > MAXIMUM {
        return vec![amount];
    }
    let mut left = amount;
    let mut chips = Vec::new();
    for chip in CHIPS.iter().rev() {
        while left >= *chip {
            chips.push(*chip);
            left -= chip;
        }
    }
    if left > 0 {
        chips.push(left);
    }
    chips
}
