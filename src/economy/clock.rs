//! Economic time (ECONOMY §3.10 "Time", D10): an injected clock and the genesis timeline.
//!
//! The economy never reads the wall clock directly. The binary injects [`SystemClock`]; tests
//! and agent runs inject a [`ScriptedClock`], so a replay is reproducible. Hours and epochs
//! are half-open intervals counted from the genesis origin g, 00:00 UTC of the genesis date,
//! so an instant exactly on a boundary belongs to the new period and epoch 0 may be short.
use crate::economy::units::{Epoch, Tranche};
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// Seconds in one economic hour.
pub const HOUR_SECONDS: i64 = 3_600;
/// Seconds in one economic epoch (a UTC day).
pub const EPOCH_SECONDS: i64 = 86_400;
/// Hours in one epoch.
pub const HOURS_PER_EPOCH: u64 = 24;

/// A UTC instant in whole seconds since the Unix epoch.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct UnixTime(pub i64);

/// The source of economic time.
pub trait Clock: Send {
    /// The current UTC instant.
    fn now(&self) -> UnixTime;
}

/// The UTC wall clock, for the binary.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> UnixTime {
        let seconds = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(since) => i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
            Err(before) => i64::try_from(before.duration().as_secs()).map_or(i64::MIN, |s| -s),
        };
        UnixTime(seconds)
    }
}

/// A clock that moves only when told to. Clones share one instant, so a test keeps a handle
/// while the economy owns another.
#[derive(Clone, Debug, Default)]
pub struct ScriptedClock(Arc<AtomicI64>);

impl ScriptedClock {
    #[must_use]
    pub fn at(start: UnixTime) -> Self {
        Self(Arc::new(AtomicI64::new(start.0)))
    }

    pub fn set(&self, instant: UnixTime) {
        self.0.store(instant.0, Ordering::SeqCst);
    }

    /// Moves the clock forward (or back, for a negative step) by `seconds`.
    pub fn advance(&self, seconds: i64) {
        self.0.fetch_add(seconds, Ordering::SeqCst);
    }
}

impl Clock for ScriptedClock {
    fn now(&self) -> UnixTime {
        UnixTime(self.0.load(Ordering::SeqCst))
    }
}

/// The genesis timeline: hour and epoch indices of an instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timeline {
    /// The genesis instant.
    pub genesis: UnixTime,
}

impl Timeline {
    /// g: 00:00 UTC of the genesis date.
    #[must_use]
    pub fn origin(self) -> UnixTime {
        UnixTime(self.genesis.0.div_euclid(EPOCH_SECONDS) * EPOCH_SECONDS)
    }

    /// The hour containing `instant`; `None` before the origin.
    #[must_use]
    pub fn hour_of(self, instant: UnixTime) -> Option<Tranche> {
        let since = instant.0.checked_sub(self.origin().0)?;
        u64::try_from(since.div_euclid(HOUR_SECONDS))
            .ok()
            .map(Tranche)
    }

    /// The first hour the economy lives through: the hour of genesis.
    #[must_use]
    pub fn first_hour(self) -> Tranche {
        Tranche(u64::try_from((self.genesis.0 - self.origin().0) / HOUR_SECONDS).unwrap_or(0))
    }

    /// The epoch an hour belongs to.
    #[must_use]
    pub fn epoch_of_hour(hour: Tranche) -> Option<Epoch> {
        u32::try_from(hour.0 / HOURS_PER_EPOCH).ok().map(Epoch)
    }

    /// Whether the end of `hour` is also the end of its epoch.
    #[must_use]
    pub fn ends_epoch(hour: Tranche) -> bool {
        (hour.0 + 1).is_multiple_of(HOURS_PER_EPOCH)
    }
}
