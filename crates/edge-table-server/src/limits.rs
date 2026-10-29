//! Per-identity limits (spec "The agent protocol": limits per identity; "Identity budgets"):
//! the command rate (20 a second sustained, bursts of 40) and the books-per-EDGE-hour
//! budget. Both refuse as values that name the remaining room: the rate as
//! `refused{rule: "rate_limit", live_limit: 0}` with the wait in its reason (a rate limit
//! counts commands, not money, so it is not a budget), the budget as
//! `budget{rule, used, remaining, resets_at}`.
//!
//! Time is passed in: a monotonic [`Instant`] for the rate, the economy's [`UnixTime`] for
//! EDGE hours (UTC-aligned, `HOUR_SECONDS` long), so the bounds are exact under test.
use crate::{
    backend::IdentityId,
    protocol::{Budget, Refusal},
};
use craps_terminal::economy::clock::{UnixTime, HOUR_SECONDS};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// Commands a second, sustained.
pub const RATE: u32 = 20;
/// Commands in one burst.
pub const BURST: u32 = 40;

const NANOS: u128 = 1_000_000_000;

#[derive(Clone, Copy, Debug)]
struct Bucket {
    /// Room in billionths of a command.
    room: u128,
    at: Instant,
}

/// The rate limit and books budget of every identity on a node.
#[derive(Debug)]
pub struct Limits {
    rate: u32,
    burst: u32,
    buckets: BTreeMap<IdentityId, Bucket>,
    /// Books admitted in the current EDGE hour: (hour start, count).
    books: BTreeMap<IdentityId, (i64, u64)>,
}

impl Default for Limits {
    fn default() -> Self {
        Self::new(RATE, BURST)
    }
}

/// The start of the EDGE hour holding `now`.
#[must_use]
pub fn hour_start(now: UnixTime) -> i64 {
    now.0.div_euclid(HOUR_SECONDS) * HOUR_SECONDS
}

impl Limits {
    #[must_use]
    pub fn new(rate: u32, burst: u32) -> Self {
        Self {
            rate: rate.max(1),
            burst: burst.max(1),
            buckets: BTreeMap::new(),
            books: BTreeMap::new(),
        }
    }

    /// Takes one command's room for `identity` at `now`, or refuses with the wait.
    ///
    /// # Errors
    /// The identity's burst is spent: `rate_limit`, live limit 0.
    pub fn command(&mut self, identity: IdentityId, now: Instant) -> Result<(), Refusal> {
        let capacity = u128::from(self.burst) * NANOS;
        let rate = u128::from(self.rate);
        let bucket = self.buckets.entry(identity).or_insert(Bucket {
            room: capacity,
            at: now,
        });
        let elapsed = now.saturating_duration_since(bucket.at).as_nanos();
        bucket.room = (bucket.room + elapsed * rate).min(capacity);
        bucket.at = bucket.at.max(now);
        if bucket.room >= NANOS {
            bucket.room -= NANOS;
            return Ok(());
        }
        let wait = (NANOS - bucket.room).div_ceil(rate);
        let wait = Duration::from_nanos(u64::try_from(wait).unwrap_or(u64::MAX));
        Err(Refusal::new(
            "rate_limit",
            format!(
                "Rate limit: {} commands a second, bursts of {}; retry in {} ms",
                self.rate,
                self.burst,
                wait.as_millis().max(1)
            ),
            Some(0),
        ))
    }

    /// Books `identity` has had admitted in the EDGE hour holding `now`.
    #[must_use]
    pub fn books_used(&self, identity: IdentityId, now: UnixTime) -> u64 {
        match self.books.get(&identity) {
            Some((start, used)) if *start == hour_start(now) => *used,
            _ => 0,
        }
    }

    /// Whether `books` more books fit `identity`'s budget of `per_hour` in this EDGE hour.
    ///
    /// # Errors
    /// They do not: `budget{books_per_edge_hour, used, remaining, resets_at}`.
    pub fn books_fit(
        &self,
        identity: IdentityId,
        per_hour: u64,
        books: u64,
        now: UnixTime,
    ) -> Result<(), Budget> {
        let used = self.books_used(identity, now);
        let remaining = per_hour.saturating_sub(used);
        if books <= remaining {
            return Ok(());
        }
        Err(Budget {
            rule: "books_per_edge_hour".into(),
            used,
            remaining,
            resets_at: Some(hour_start(now) + HOUR_SECONDS),
        })
    }

    /// Counts `books` admitted for `identity` at `now`.
    pub fn count_books(&mut self, identity: IdentityId, books: u64, now: UnixTime) {
        let start = hour_start(now);
        let entry = self.books.entry(identity).or_insert((start, 0));
        if entry.0 != start {
            *entry = (start, 0);
        }
        entry.1 += books;
    }
}
