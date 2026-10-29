//! Duty of care (S21 §6): the voluntary limits a player sets for themselves. Opt-in, set by the
//! player, held only by the Table Server that hosts the identity's session (never on chain,
//! never sent anywhere: no limit command calls the ledger backend), and deletable.
//!
//! - a **session time limit**, in minutes from the session's first table;
//! - a **loss limit**, on the session's realized net (Σ settled net), in atomic units;
//! - **reality checks** at an interval in minutes: once due, the next commit waits until the
//!   player dismisses the check's card (elapsed time, session cost, realized net);
//! - **self-exclusion** for a number of days.
//!
//! A reached limit refuses `commit` and a Run as a value that writes nothing
//! (`limit_reached`, or `reality_check` while a check waits). Lowering a limit (or setting a
//! new one, or extending self-exclusion) applies at once; raising or removing one, or ending
//! self-exclusion early, applies only after [`COOLING_OFF_SECS`]. A new choice for a limit
//! replaces its pending one. There is no streak, nudge or "come back" anywhere here.
use crate::protocol::{EventBody, PublicEvent, Refusal};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The cooling-off delay before raising or removing a limit, or ending self-exclusion early,
/// takes effect: 24 hours.
pub const COOLING_OFF_SECS: u64 = 24 * 3600;

const DAY_SECS: u64 = 86_400;

/// One kind of voluntary limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitKind {
    /// Minutes of play from the session's first table.
    SessionMinutes,
    /// The most the session's realized net may lose, in atomic units.
    Loss,
    /// Minutes between reality checks.
    RealityCheckMinutes,
    /// Days of self-exclusion from now.
    SelfExclusionDays,
}

/// A raise, a removal or an early end waiting out the cooling-off.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pending {
    pub limit: LimitKind,
    /// The new value; `None` removes the limit (or ends self-exclusion).
    pub value: Option<u64>,
    /// When it takes effect, Unix seconds.
    pub applies_at: u64,
    /// When it was asked for (self-exclusion's days count from then).
    #[serde(skip)]
    requested_at: u64,
}

/// One session's voluntary limits and what they read.
#[derive(Clone, Debug, Default)]
pub struct Care {
    /// The limits in force but self-exclusion.
    active: BTreeMap<LimitKind, u64>,
    excluded_until: Option<u64>,
    pending: Vec<Pending>,
    started_at: Option<u64>,
    checked_at: Option<u64>,
    net: i64,
}

impl Care {
    /// The session's first table opened at `now`: session time counts from here.
    pub fn begin(&mut self, now: u64) {
        self.started_at.get_or_insert(now);
    }

    /// Reads one public event of the session: a settlement adds to the realized net.
    pub fn observe(&mut self, event: &PublicEvent) {
        if let EventBody::Settled { net, .. } = &event.body {
            self.net += net;
        }
    }

    /// Whether any limit is set or waiting.
    #[must_use]
    pub fn any(&self) -> bool {
        !self.active.is_empty() || self.excluded_until.is_some() || !self.pending.is_empty()
    }

    /// Applies what has waited out its cooling-off, and ends a self-exclusion that has run.
    pub fn settle(&mut self, now: u64) {
        let (due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|pending| pending.applies_at <= now);
        self.pending = waiting;
        for pending in due {
            self.apply(pending.limit, pending.value, pending.requested_at);
        }
        if self.excluded_until.is_some_and(|until| until <= now) {
            self.excluded_until = None;
        }
    }

    fn apply(&mut self, limit: LimitKind, value: Option<u64>, from: u64) {
        match (limit, value) {
            (LimitKind::SelfExclusionDays, None) => self.excluded_until = None,
            (LimitKind::SelfExclusionDays, Some(days)) => {
                self.excluded_until = Some(from.saturating_add(days.saturating_mul(DAY_SECS)));
            }
            (_, None) => {
                self.active.remove(&limit);
            }
            (_, Some(value)) => {
                if limit == LimitKind::RealityCheckMinutes && !self.active.contains_key(&limit) {
                    self.checked_at = None;
                }
                self.active.insert(limit, value);
            }
        }
    }

    /// Whether `value` for `limit` is at least as strict as what is in force.
    fn stricter(&self, limit: LimitKind, value: Option<u64>, now: u64) -> bool {
        match limit {
            LimitKind::SelfExclusionDays => match (self.excluded_until, value) {
                (_, None) => self.excluded_until.is_none(),
                (None, Some(_)) => true,
                (Some(until), Some(days)) => {
                    now.saturating_add(days.saturating_mul(DAY_SECS)) >= until
                }
            },
            _ => match (self.active.get(&limit), value) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(old), Some(new)) => new <= *old,
            },
        }
    }

    /// The player sets `limit` to `value` (`None` removes it) at `now`.
    ///
    /// # Errors
    /// A value of zero, which would be no limit at all, is refused.
    pub fn set(&mut self, limit: LimitKind, value: Option<u64>, now: u64) -> Result<(), Refusal> {
        if value == Some(0) {
            return Err(Refusal::new(
                "invalid_limit",
                "A limit is a positive whole number; remove it with null",
                None,
            ));
        }
        self.settle(now);
        self.pending.retain(|pending| pending.limit != limit);
        if self.stricter(limit, value, now) {
            self.apply(limit, value, now);
        } else {
            self.pending.push(Pending {
                limit,
                value,
                applies_at: now + COOLING_OFF_SECS,
                requested_at: now,
            });
        }
        Ok(())
    }

    /// Every limit removed (and self-exclusion ended), each after the cooling-off like any
    /// removal; once they have all gone, nothing of them is held.
    pub fn delete(&mut self, now: u64) {
        self.settle(now);
        let kinds: Vec<LimitKind> = self
            .active
            .keys()
            .copied()
            .chain(self.excluded_until.map(|_| LimitKind::SelfExclusionDays))
            .collect();
        for limit in kinds {
            let _ = self.set(limit, None, now);
        }
    }

    /// The player dismissed the reality check's card.
    pub fn dismiss(&mut self, now: u64) {
        self.checked_at = Some(now);
    }

    fn reality_due(&self, now: u64) -> bool {
        let (Some(interval), Some(started)) = (
            self.active.get(&LimitKind::RealityCheckMinutes),
            self.started_at,
        ) else {
            return false;
        };
        now.saturating_sub(self.checked_at.unwrap_or(started)) >= interval.saturating_mul(60)
    }

    fn elapsed_minutes(&self, now: u64) -> u64 {
        self.started_at
            .map_or(0, |started| now.saturating_sub(started) / 60)
    }

    /// Whether a commit (or a Run) may start at `now`.
    ///
    /// # Errors
    /// A reached limit (`limit_reached`), or a reality check waiting (`reality_check`): the
    /// command writes nothing.
    pub fn admit(&mut self, now: u64) -> Result<(), Refusal> {
        self.settle(now);
        if let Some(until) = self.excluded_until {
            let hours = until.saturating_sub(now).div_ceil(3600);
            return Err(Refusal::new(
                "limit_reached",
                format!("Self-excluded: {hours} h left"),
                None,
            ));
        }
        if let (Some(minutes), Some(started)) =
            (self.active.get(&LimitKind::SessionMinutes), self.started_at)
        {
            if now.saturating_sub(started) >= minutes.saturating_mul(60) {
                return Err(Refusal::new(
                    "limit_reached",
                    format!("Session time limit reached: {minutes} min"),
                    None,
                ));
            }
        }
        if let Some(loss) = self.active.get(&LimitKind::Loss) {
            if self.net <= -i64::try_from(*loss).unwrap_or(i64::MAX) {
                return Err(Refusal::new("limit_reached", "Loss limit reached", None));
            }
        }
        if self.reality_due(now) {
            return Err(Refusal::new(
                "reality_check",
                "A reality check is waiting; dismiss it to play on",
                None,
            ));
        }
        Ok(())
    }

    /// What the player and their agent read (`limits`): the limits in force, the changes
    /// waiting and when they apply, the session's time and net, and the reality check's card
    /// with `cost_text` and `net_text` (the session's cost and realized net in coins).
    #[must_use]
    pub fn view(&self, now: u64, cost_text: &str, net_text: &str) -> Value {
        let mut active = Map::new();
        for (limit, value) in &self.active {
            if let Ok(Value::String(name)) = serde_json::to_value(limit) {
                active.insert(name, json!(value));
            }
        }
        let mut view = json!({
            "active": active,
            "pending": self.pending,
            "cooling_off_hours": COOLING_OFF_SECS / 3600,
            "session": {
                "elapsed_minutes": self.elapsed_minutes(now),
                "net": self.net,
            },
        });
        if let Some(until) = self.excluded_until {
            view["excluded_until"] = json!(until);
        }
        if let Some(interval) = self.active.get(&LimitKind::RealityCheckMinutes) {
            view["reality_check"] = json!({
                "interval_minutes": interval,
                "due": self.reality_due(now),
                "elapsed_minutes": self.elapsed_minutes(now),
                "expected_cost_text": cost_text,
                "net_text": net_text,
            });
        }
        view
    }
}
