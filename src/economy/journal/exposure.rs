//! What admission reads from the projection (ECONOMY §3.4; ticket 13): the open books with
//! their draw and frozen terms (A3, A4 and the draw members of A5 and A6), the max profit
//! accepted at each table in the open hour (A2), and the capacity K at the start of the hour.
//!
//! A book is open from `accepted` until `settled` or `voided`. A book voided in the hour it
//! was accepted takes its max profit back out of that hour's A2 total, as a void takes its C
//! out of the hour's inputs (D98): accept-and-void cannot use up a table's hour. The hour
//! starts at genesis (the genesis floor) and after every `hour_closed`, and the capacity is
//! read again after a daily close, which ends the hour end that ends the epoch.
//!
//! An open Lightning Blackjack carry (ECONOMY §14) counts its exposure 2·m·L at the Lightning
//! Blackjack table (A3) and in the house's open total (A4), and its payable h(m)·L is held
//! back from X until settlement consumes it or its unused life ends. Acceptance moves it
//! into a pending redemption without releasing the payable: a pre-chance void can restore
//! it within its original life. A pending round cannot expire while chance is missing;
//! a late void releases its payable without reopening an expired carry.
use crate::economy::{
    journal::{
        events::CarryBooked,
        ledger::{add, DomainError, LedgerState},
    },
    quote::{
        carry::CarryModel,
        types::{Carry, GameId, QuoteTerms, TableId},
    },
    register::EDGE1_REGISTER,
    units::{AccountId, BookId, Cents, DrawKey, Epoch, Scaled, Tranche},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// EDGE-1's `K_min`, the smallest capacity: 25,000 CHIP in cents (ECONOMY §3.4). A ledger
/// applies its own register's ([`LedgerState::capacity`]).
pub const MIN_CAPACITY: Cents = Cents(EDGE1_REGISTER.minimum_capacity);
/// K counts this many days of `μ̂_slow` on top of equity.
const CAPACITY_DAYS: u128 = 3;
const SCALE: u128 = 1_000_000_000_000_000_000;

/// `K = max(K_min, E + ⌊3·μ̂_slow⌋)` at EDGE-1's `K_min` from equity E in cents and
/// `μ̂_slow` per day at scale
/// 10¹⁸ per cent, rounded down.
///
/// # Errors
///
/// Overflow if the sum does not fit in `i64` cents.
pub fn capacity(equity: Cents, mu_slow: Scaled) -> Result<Cents, DomainError> {
    capacity_with_floor(equity, mu_slow, MIN_CAPACITY)
}

fn capacity_with_floor(
    equity: Cents,
    mu_slow: Scaled,
    minimum: Cents,
) -> Result<Cents, DomainError> {
    let income = mu_slow
        .0
        .checked_mul(CAPACITY_DAYS)
        .ok_or(DomainError::Overflow)?
        / SCALE;
    let income = i64::try_from(income).map_err(|_| DomainError::Overflow)?;
    Ok(minimum.max(add(equity, Cents(income))?))
}

/// One accepted book that has not settled or voided.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenBook {
    pub table: TableId,
    pub draw: DrawKey,
    pub max_profit: Cents,
    /// The last hour closed when the book was accepted (`None` in the genesis hour).
    pub after_hour: Option<Tranche>,
    /// The frozen terms: the book's law, range and mean for the draws it joins.
    pub terms: QuoteTerms,
}

/// A Lightning Blackjack carry booked as a contract (ECONOMY §14).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenCarry {
    /// The fee round that earned it.
    pub book: BookId,
    pub account: AccountId,
    pub carry: Carry,
    /// ⌈h(m)·L⌉, held back from X while the carry is open.
    pub payable: Cents,
    /// Contract exposure 2·m·L; A3/A4 additionally reserve the reachable 50·L chain.
    pub exposure: Cents,
    /// The last epoch of its life: the close of this epoch forfeits it.
    pub forfeit_at: Epoch,
}

impl From<CarryBooked> for OpenCarry {
    fn from(award: CarryBooked) -> Self {
        Self {
            book: award.book,
            account: award.account,
            carry: award.carry,
            payable: award.payable,
            exposure: award.exposure,
            forfeit_at: award.forfeit_at,
        }
    }
}

impl From<OpenCarry> for CarryBooked {
    fn from(award: OpenCarry) -> Self {
        Self {
            book: award.book,
            account: award.account,
            carry: award.carry,
            payable: award.payable,
            exposure: award.exposure,
            forfeit_at: award.forfeit_at,
        }
    }
}

/// The admission view of the projection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exposure {
    /// Used identities also prevent a new Lightning round from joining another game's draw.
    #[serde(default)]
    pub used_draws: BTreeSet<DrawKey>,
    /// Every accepted Lightning round's identity, retained after settlement and void.
    #[serde(default)]
    pub lightning_draws: BTreeSet<DrawKey>,
    pub open: BTreeMap<BookId, OpenBook>,
    /// Max profit accepted at each table since the hour started (A2).
    pub hour_profit: BTreeMap<TableId, Cents>,
    /// K when the hour started (A2's base).
    pub hour_start_capacity: Cents,
    /// Open carries, at most one per account.
    #[serde(default)]
    pub carries: BTreeMap<AccountId, OpenCarry>,
    /// Carries redeemed by a Main that has not settled yet, by that Main's book.
    #[serde(default)]
    pub redeeming: BTreeMap<BookId, OpenCarry>,
    /// Drawn awards awaiting their canonical finalization and carry-booking records.
    /// They already reserve the payable and the entire pre-admitted successor chain.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pending_awards: BTreeMap<BookId, OpenCarry>,
}

fn carry_fault(book: BookId, detail: &'static str) -> DomainError {
    DomainError::Carry { book, detail }
}

/// Reserve both the current book and the mandatory-fee chain it can sell. The 2·m·L
/// contract exposure remains recorded separately; reservation cannot grow on redemption.
pub(crate) fn book_reserve(terms: &QuoteTerms) -> Result<Cents, DomainError> {
    if let Some(carry) = terms.redeemed_carry() {
        Ok(terms.max_profit.max(
            CarryModel::chain_reserve(terms.stake.max(carry.limit))
                .map_err(|_| DomainError::Overflow)?,
        ))
    } else {
        Ok(terms.max_profit)
    }
}

impl Exposure {
    pub(crate) fn check_draw(&self, table: TableId, draw: &DrawKey) -> Result<(), DomainError> {
        if self.lightning_draws.contains(draw)
            || (table == GameId::LightningBlackjack && self.used_draws.contains(draw))
        {
            return Err(DomainError::DuplicateLightningDraw(draw.clone()));
        }
        Ok(())
    }

    /// The open books whose outcome the draw `draw` decides or advances.
    pub fn members<'a>(&'a self, draw: &'a DrawKey) -> impl Iterator<Item = &'a OpenBook> {
        self.open.values().filter(move |book| &book.draw == draw)
    }

    /// Σ max profit of the open books at `table` (A3), with the open carries' exposure at the
    /// Lightning Blackjack table.
    ///
    /// # Errors
    ///
    /// Overflow if the sum does not fit in `i64` cents.
    pub fn table_open(&self, table: TableId) -> Result<Cents, DomainError> {
        let books = self
            .open
            .values()
            .filter(|book| book.table == table)
            .try_fold(Cents::ZERO, |total, book| {
                add(total, book_reserve(&book.terms)?)
            })?;
        if table == GameId::LightningBlackjack {
            add(books, self.carry_exposure()?)
        } else {
            Ok(books)
        }
    }

    /// Σ max profit of every open book and Σ exposure of every open carry (A4).
    ///
    /// # Errors
    ///
    /// Overflow if the sum does not fit in `i64` cents.
    pub fn open_total(&self) -> Result<Cents, DomainError> {
        self.open
            .values()
            .try_fold(self.carry_exposure()?, |total, book| {
                add(total, book_reserve(&book.terms)?)
            })
    }

    /// Σ max(current exposure 2·m·L, pre-admitted chain reserve 50·L).
    ///
    /// # Errors
    ///
    /// Overflow if the sum does not fit in `i64` cents.
    pub fn carry_exposure(&self) -> Result<Cents, DomainError> {
        self.carries
            .values()
            .chain(self.pending_awards.values())
            .try_fold(Cents::ZERO, |total, carry| {
                let chain = CarryModel::chain_reserve(carry.carry.limit)
                    .map_err(|_| DomainError::Overflow)?;
                add(total, carry.exposure.max(chain))
            })
    }

    /// Σ payable h(m)·L of open and pending-redemption carries, held back from X
    /// (ECONOMY §3.2). Acceptance cannot release a liability a pre-chance void can
    /// restore; only settlement or void resolves the pending redemption.
    ///
    /// # Errors
    ///
    /// Overflow if the sum does not fit in `i64` cents.
    pub fn carry_payables(&self) -> Result<Cents, DomainError> {
        self.carries
            .values()
            .chain(self.redeeming.values())
            .chain(self.pending_awards.values())
            .try_fold(Cents::ZERO, |total, carry| add(total, carry.payable))
    }

    /// The view after `account`'s book `id`, quoted on `terms`, is accepted: a Lightning
    /// Blackjack Main must name exactly the account's open carry (or none without one), which
    /// it redeems.
    pub(crate) fn redeemed(
        &self,
        account: AccountId,
        id: BookId,
        terms: &QuoteTerms,
    ) -> Result<Self, DomainError> {
        let Some(quoted) = terms.redeemed_carry() else {
            return Ok(self.clone());
        };
        let mut next = self.clone();
        match next.carries.remove(&account) {
            Some(open) if open.carry == quoted => {
                next.redeeming.insert(id, open);
                Ok(next)
            }
            None if !quoted.is_held() => Ok(next),
            Some(_) | None => Err(carry_fault(
                id,
                "the quote must name the account's open carry",
            )),
        }
    }

    /// The view after a carry is booked.
    pub(crate) fn booked(&self, carry: OpenCarry) -> Result<Self, DomainError> {
        if self.pending_awards.get(&carry.book) != Some(&carry) {
            return Err(carry_fault(
                carry.book,
                "the earned award must have an exact durable settlement intent",
            ));
        }
        if self.carries.contains_key(&carry.account) {
            return Err(carry_fault(carry.book, "the account already holds a carry"));
        }
        let mut next = self.clone();
        next.pending_awards.remove(&carry.book);
        next.carries.insert(carry.account, carry);
        Ok(next)
    }

    /// The view after `account`'s carry earned by `book` is forfeited.
    pub(crate) fn forfeited(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<(Self, OpenCarry), DomainError> {
        let mut next = self.clone();
        match next.carries.remove(&account) {
            Some(open) if open.book == book => Ok((next, open)),
            Some(_) | None => Err(carry_fault(book, "no such open carry")),
        }
    }

    /// Max profit accepted at `table` this hour (A2).
    #[must_use]
    pub fn accepted_this_hour(&self, table: TableId) -> Cents {
        self.hour_profit.get(&table).copied().unwrap_or_default()
    }

    /// The view after `book` is accepted.
    pub(crate) fn accepted(&self, id: BookId, book: OpenBook) -> Result<Self, DomainError> {
        self.check_draw(book.table, &book.draw)?;
        let mut next = self.clone();
        next.used_draws.insert(book.draw.clone());
        if book.table == GameId::LightningBlackjack {
            next.lightning_draws.insert(book.draw.clone());
        }
        let hour = add(next.accepted_this_hour(book.table), book.max_profit)?;
        next.hour_profit.insert(book.table, hour);
        next.open.insert(id, book);
        Ok(next)
    }

    /// The view after `book` is drawn: it is no longer open, and a carry it redeemed is spent.
    pub(crate) fn settled(&self, id: BookId) -> Self {
        let mut next = self.clone();
        next.open.remove(&id);
        next.redeeming.remove(&id);
        next
    }

    /// The view after `book` voids while `last_hour` is the last hour closed; a void in the
    /// hour of its acceptance takes its max profit back out of the hour's A2 total, and a
    /// carry the book redeemed is open again while its original life remains. A late void
    /// cannot resurrect an expired carry or renew its seven-close life.
    pub(crate) fn voided(
        &self,
        id: BookId,
        last_hour: Option<Tranche>,
        epoch: Epoch,
    ) -> Result<Self, DomainError> {
        let mut next = self.clone();
        if let Some(carry) = next.redeeming.remove(&id) {
            if carry.forfeit_at >= epoch {
                if next.carries.contains_key(&carry.account) {
                    return Err(carry_fault(id, "void cannot overwrite another carry"));
                }
                next.carries.insert(carry.account, carry);
            }
        }
        let Some(book) = next.open.remove(&id) else {
            return Ok(next);
        };
        if book.after_hour == last_hour {
            let hour = next
                .accepted_this_hour(book.table)
                .checked_sub(book.max_profit)
                .ok_or(DomainError::Overflow)?;
            next.hour_profit.insert(book.table, hour.max(Cents::ZERO));
        }
        Ok(next)
    }

    /// A new hour starts with capacity `capacity` and no profit accepted yet.
    pub(crate) fn start_hour(&mut self, capacity: Cents) {
        self.hour_profit.clear();
        self.hour_start_capacity = capacity;
    }
}

impl LedgerState {
    /// The live capacity K (ECONOMY §3.4): `max(K_min, E + 3·μ̂_slow)` with the register's
    /// `K_min`, read from the state
    /// just before a candidate is accepted.
    ///
    /// # Errors
    ///
    /// Overflow in the equity or the sum.
    pub fn capacity(&self) -> Result<Cents, DomainError> {
        capacity_with_floor(self.equity()?, self.model.mu_slow, self.minimum_capacity()?)
    }

    /// `K_min`, the smallest capacity: the register's, at the ledger's unit (ECONOMY §3.4).
    ///
    /// # Errors
    ///
    /// Overflow in the declared-unit amount.
    pub fn minimum_capacity(&self) -> Result<Cents, DomainError> {
        self.register_amount(self.register().minimum_capacity)
    }

    /// K with house cash `house_cash` and `μ̂_slow` `mu_slow`, the rest of the state as is.
    pub(crate) fn capacity_with(
        &self,
        house_cash: Cents,
        mu_slow: Scaled,
    ) -> Result<Cents, DomainError> {
        let equity = house_cash
            .checked_sub(self.queue_debt()?)
            .ok_or(DomainError::Overflow)?;
        capacity_with_floor(equity, mu_slow, self.minimum_capacity()?)
    }
}
