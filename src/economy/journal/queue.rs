//! The payout queue's ledger rules (ECONOMY §3.5, §10 "Queue view", §12 invariant 3).
//!
//! Each tranche w keeps `T_w` owed and `P_w` paid; each account keeps one entry per tranche.
//! A tranche is sealed once its hour has ended. `queue_paid` must pay the head (the oldest
//! live tranche), so tranches are paid oldest first and the head never passes an open
//! tranche; a win never queues into a sealed tranche; and an entry pulls only after the seal,
//! at most `⌊owed·P_w/T_w⌋ − claimed`.
use crate::economy::{
    clock::{Timeline, UnixTime, HOUR_SECONDS},
    journal::{
        custody::TrancheRecord,
        events::{FundingSource, QueuePaid},
        ledger::{add, non_negative, take, DomainError, LedgerState},
    },
    units::{AccountId, Cents, Tranche},
};
use serde::{Deserialize, Serialize};

/// Hours in the trailing harvest-inflow window of the queue view.
pub const INFLOW_HOURS: u64 = 24;

/// One account's claim in one tranche.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueEntry {
    /// Profit this account queued in the tranche.
    pub owed: Cents,
    /// What it has pulled from the tranche so far.
    pub claimed: Cents,
}

impl QueueEntry {
    /// The entry's share of the tranche's payments, `⌊owed·P_w/T_w⌋`; it never falls.
    ///
    /// # Errors
    ///
    /// Overflow if the share does not fit in `i64` cents.
    pub fn due(self, tranche: TrancheRecord) -> Result<Cents, DomainError> {
        if tranche.owed.0 <= 0 {
            return Ok(Cents::ZERO);
        }
        let share =
            i128::from(self.owed.0) * i128::from(tranche.paid.0) / i128::from(tranche.owed.0);
        i64::try_from(share)
            .map(Cents)
            .map_err(|_| DomainError::Overflow)
    }

    /// Owed but not yet pulled.
    ///
    /// # Errors
    ///
    /// Overflow if more was pulled than owed (impossible after validation).
    pub fn unpulled(self) -> Result<Cents, DomainError> {
        self.owed
            .checked_sub(self.claimed)
            .ok_or(DomainError::Overflow)
    }
}

/// The head of the queue as the queue view shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadView {
    pub tranche: Tranche,
    /// `P_head`.
    pub paid: Cents,
    /// `T_head − P_head`.
    pub unpaid: Cents,
    /// Seconds since the head's window opened; never an expected wait.
    pub age_seconds: i64,
}

/// One of the account's entries as the queue view shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryView {
    /// The entry's window.
    pub tranche: Tranche,
    /// 1 for the head tranche; one more for each earlier live tranche.
    pub rank: u32,
    /// Unpaid debt of the earlier tranches, all paid before this one.
    pub ahead: Cents,
    pub owed: Cents,
    /// `⌊owed·P_w/T_w⌋`.
    pub due: Cents,
    pub claimed: Cents,
    /// What a pull would credit now: 0 until the tranche is sealed.
    pub claimable: Cents,
    pub sealed: bool,
}

/// The queue view data of ECONOMY §10 for one account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueView {
    /// Total queue debt, `Σ (T_w − P_w)`.
    pub debt: Cents,
    pub head: Option<HeadView>,
    /// Income harvested into the queue in the current hour and the 23 before it.
    pub inflow_24h: Cents,
    /// The account's entries with something still to pull, oldest first.
    pub entries: Vec<EntryView>,
}

fn queue_rule(rule: &'static str) -> DomainError {
    DomainError::Queue(rule)
}

impl LedgerState {
    /// The hour events apply in: the one after the last hour end, or the genesis hour.
    #[must_use]
    pub fn current_hour(&self) -> Tranche {
        match (self.clock.last_hour, self.clock.genesis) {
            (Some(closed), _) => Tranche(closed.hour.0.saturating_add(1)),
            (None, Some(genesis)) => Timeline { genesis }.first_hour(),
            (None, None) => Tranche(0),
        }
    }

    /// Whether tranche `w`'s hour has ended, fixing `T_w`.
    #[must_use]
    pub fn is_sealed(&self, w: Tranche) -> bool {
        self.clock.last_hour.is_some_and(|closed| w <= closed.hour)
    }

    /// What `account` may pull from tranche `w` now: 0 before the seal.
    ///
    /// # Errors
    ///
    /// Overflow in the pro-rata share.
    pub fn claimable(&self, account: AccountId, w: Tranche) -> Result<Cents, DomainError> {
        let entry = self
            .accounts
            .get(&account)
            .and_then(|view| view.queued.get(&w))
            .copied()
            .unwrap_or_default();
        let tranche = self.tranches.get(&w).copied().unwrap_or_default();
        self.claimable_of(w, entry, tranche)
    }

    /// No overtaking: profit is paid at once only while the queue is empty, and a win
    /// queues only into the current hour's tranche (§3.5 "Entry", invariant 3).
    pub(crate) fn check_entry(
        &self,
        w: Tranche,
        queued: Cents,
        profit_now: bool,
    ) -> Result<(), DomainError> {
        if profit_now && !self.is_queue_empty()? {
            return Err(queue_rule(
                "profit is paid at once only while the queue is empty",
            ));
        }
        if queued.0 <= 0 {
            return Ok(());
        }
        if self.is_sealed(w) {
            return Err(queue_rule("a win never queues into a sealed tranche"));
        }
        if w != self.current_hour() {
            return Err(queue_rule(
                "a win queues only into the current hour's tranche",
            ));
        }
        Ok(())
    }

    /// Moves house cash into the head tranche's paid-but-unpulled credits.
    pub(crate) fn pay_queue(&mut self, e: &QueuePaid) -> Result<(), DomainError> {
        non_negative("queue_paid", e.amount)?;
        if self.queue_state()?.head != Some(e.tranche) {
            return Err(queue_rule("queue_paid pays the head tranche only"));
        }
        let mut tranche = self.tranches.get(&e.tranche).copied().unwrap_or_default();
        take("tranche unpaid amount", tranche.unpaid()?, e.amount)?;
        let house = take("house cash", self.custody.house_cash, e.amount)?;
        tranche.paid = add(tranche.paid, e.amount)?;
        let hour = self.current_hour();
        let inflow = match e.source {
            FundingSource::Income => {
                let held = self.queue_inflow.get(&hour).copied().unwrap_or_default();
                Some(add(held, e.amount)?)
            }
            FundingSource::Fund
            | FundingSource::Treasury
            | FundingSource::Note
            | FundingSource::Standby
            | FundingSource::Operator
            | FundingSource::Donation => None,
        };
        self.custody.house_cash = house;
        self.tranches.insert(e.tranche, tranche);
        if let Some(inflow) = inflow {
            self.queue_inflow.insert(hour, inflow);
        }
        Ok(())
    }

    /// The new entry after `account` pulls `amount` from tranche `w`.
    pub(crate) fn pulled_entry(
        &self,
        account: AccountId,
        w: Tranche,
        amount: Cents,
    ) -> Result<QueueEntry, DomainError> {
        let mut entry = self
            .accounts
            .get(&account)
            .and_then(|view| view.queued.get(&w))
            .copied()
            .ok_or(queue_rule("the account has no entry in the tranche"))?;
        if !self.is_sealed(w) {
            return Err(queue_rule(
                "no entry is claimed before its tranche is sealed",
            ));
        }
        take(
            "claimable pro-rata share",
            self.claimable(account, w)?,
            amount,
        )?;
        entry.claimed = add(entry.claimed, amount)?;
        Ok(entry)
    }

    /// Keeps only the inflow of the trailing window once `hour` has ended.
    pub(crate) fn prune_inflow(&mut self, hour: Tranche) {
        let oldest = hour.0.saturating_add(2).saturating_sub(INFLOW_HOURS);
        self.queue_inflow.retain(|kept, _| kept.0 >= oldest);
    }

    /// Income harvested in `now_hour` and the 23 hours before it.
    ///
    /// # Errors
    ///
    /// Overflow if the sum does not fit in `i64` cents.
    pub fn inflow_24h(&self, now_hour: Tranche) -> Result<Cents, DomainError> {
        let oldest = Tranche(now_hour.0.saturating_add(1).saturating_sub(INFLOW_HOURS));
        self.queue_inflow
            .range(oldest..=now_hour)
            .try_fold(Cents::ZERO, |total, (_, amount)| add(total, *amount))
    }

    fn entry_view(&self, w: Tranche, entry: QueueEntry) -> Result<EntryView, DomainError> {
        let mut rank = 1_u32;
        let mut ahead = Cents::ZERO;
        for (hour, earlier) in self.tranches.range(..w) {
            let unpaid = earlier.unpaid()?;
            if unpaid.0 > 0 || !self.is_sealed(*hour) {
                rank = rank.saturating_add(1);
                ahead = add(ahead, unpaid)?;
            }
        }
        let tranche = self.tranches.get(&w).copied().unwrap_or_default();
        Ok(EntryView {
            tranche: w,
            rank,
            ahead,
            owed: entry.owed,
            due: entry.due(tranche)?,
            claimed: entry.claimed,
            claimable: self.claimable_of(w, entry, tranche)?,
            sealed: self.is_sealed(w),
        })
    }

    fn claimable_of(
        &self,
        w: Tranche,
        entry: QueueEntry,
        tranche: TrancheRecord,
    ) -> Result<Cents, DomainError> {
        if !self.is_sealed(w) {
            return Ok(Cents::ZERO);
        }
        let due = entry.due(tranche)?;
        Ok(due
            .checked_sub(entry.claimed)
            .ok_or(DomainError::Overflow)?
            .max(Cents::ZERO))
    }

    /// The queue view of ECONOMY §10 for `account` at the instant `now`.
    ///
    /// # Errors
    ///
    /// Overflow in any of the sums.
    pub fn queue_view(&self, account: AccountId, now: UnixTime) -> Result<QueueView, DomainError> {
        let state = self.queue_state()?;
        let timeline = self.clock.genesis.map(|genesis| Timeline { genesis });
        let head = match state.head {
            Some(w) => {
                let tranche = self.tranches.get(&w).copied().unwrap_or_default();
                let opened = timeline.map_or(0, |t| t.origin().0)
                    + i64::try_from(w.0).map_err(|_| DomainError::Overflow)? * HOUR_SECONDS;
                Some(HeadView {
                    tranche: w,
                    paid: tranche.paid,
                    unpaid: tranche.unpaid()?,
                    age_seconds: now.0.saturating_sub(opened).max(0),
                })
            }
            None => None,
        };
        let now_hour = timeline
            .and_then(|t| t.hour_of(now))
            .unwrap_or_else(|| self.current_hour());
        let mut entries = Vec::new();
        if let Some(view) = self.accounts.get(&account) {
            for (w, entry) in &view.queued {
                if entry.unpulled()?.0 > 0 {
                    entries.push(self.entry_view(*w, *entry)?);
                }
            }
        }
        Ok(QueueView {
            debt: state.debt,
            head,
            inflow_24h: self.inflow_24h(now_hour)?,
            entries,
        })
    }
}

#[cfg(test)]
include!("../../../verification/edge/queue_funding_conservation.rs");
