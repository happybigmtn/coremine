//! The underwater boost (ECONOMY §3.7, §3.10 "What joins a bucket", §11 close step 6;
//! decisions D07, D13, D14, D65, D90, D111; ticket 16).
//!
//! - **Acceptance.** A book accepted in e with credit > 0 asks for its boost base
//!   `b = ⌊(m − 1)·C·10¹⁸⌋` (sub-atomic; m frozen in `accepted`). Σ is the sum over the open
//!   epoch's books; a void in the same epoch takes its b back out.
//! - **Close step 6.** The underwater test, the episode bookkeeping, the room, `f_e`, the
//!   extra allocated `⌈f_e·Σ⌉`, Û₅⁺ and m for e + 1 ([`LedgerState::boost_close`]); the
//!   projection derives them and refuses an `epoch_closed` that says otherwise.
//! - **Issue.** A book finalized after the close of its acceptance epoch a adds
//!   `⌊f_a·b⌋` to its finalization credit. A book finalized during a adds b to its bucket's
//!   boost base; close a adds `⌊f_a·Σ base⌋` to epoch a's supply total, and the account's
//!   next touch issues `⌊f_a·base⌋` into that bucket (lazily, like activation).
//!
//! Both budgets count allocation, never issue, and every issued boost is at most its
//! allocation, so the budgets bound what is issued.
use crate::economy::{
    journal::{
        edge::Supply,
        ledger::{AccountView, BookRecord, DomainError, LedgerState},
        split::SUNSET,
    },
    ratio::Ratio,
    units::{Cents, Epoch, Multiplier, SubAtomic, SUB_ATOMIC_PER_ATOMIC},
};
use edge_math::{Atomic, Fixed, UnitValue, UnitValueInputs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The rolling budget spans this many epochs, the closing one included.
const ROLLING_EPOCHS: u32 = 30;
const HOURS_PER_DAY: u128 = 24;

/// Where an episode stands at the end of a close.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpisodePhase {
    /// The last close was underwater.
    Underwater,
    /// The last close was the first one not underwater; the next calm close resets.
    Calm,
}

/// One underwater episode (ECONOMY §3.7): it starts at an underwater close and resets at
/// the second consecutive close that is not underwater.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Episode {
    /// The onset close's epoch. Hour ends are counted from the hour that ended at it (D90):
    /// at the close of e the episode has lasted `24·(e − onset) + 1` hours.
    pub onset: Epoch,
    /// `⌈deficit at onset / (μ̂_slow/24)⌉` hours; `None` (unbounded, so k = 0) when
    /// `μ̂_slow` was 0 at the onset.
    pub stall_hours: Option<u64>,
    /// max over the episode's underwater closes of max(deficit, queue), in cents (one for
    /// one with EDGE atomic units).
    pub peak_deficit: Cents,
    /// Extra allocated in this episode, in 10⁻¹⁸ atomic units.
    pub allocated: SubAtomic,
    pub phase: EpisodePhase,
}

/// What the projection keeps for the boost between closes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoostState {
    /// Σ, the boost bases of the non-voided books accepted in the open epoch.
    pub requested: SubAtomic,
    /// The boost bases of the books finalized in the open epoch, their acceptance epoch.
    pub base: SubAtomic,
    pub episode: Option<Episode>,
    /// Extra allocated by each of the last 29 closes (the rolling budget never resets).
    pub allocated: BTreeMap<Epoch, SubAtomic>,
}

/// Close step 6 as this state derives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoostClose {
    pub underwater: bool,
    pub next_multiplier: Multiplier,
    pub unit_value: UnitValue,
    /// `room_e`, in 10⁻¹⁸ atomic units.
    pub room: SubAtomic,
    /// `f_e` at scale 10¹⁸.
    pub pro_rata: Fixed,
    /// Extra allocated in e: `⌈f_e·Σ⌉`, never above the room.
    pub allocated: SubAtomic,
    /// The episode after this close.
    pub episode: Option<Episode>,
}

impl BoostClose {
    /// `f_e` as the exact ratio the close record keeps.
    ///
    /// # Errors
    ///
    /// Never in practice: the denominator is 10¹⁸.
    pub fn pro_rata_ratio(&self) -> Result<Ratio, DomainError> {
        scaled_ratio(self.pro_rata.raw())
    }

    /// Û₅⁺ as an exact ratio; `None` when Û₅ = ∞.
    ///
    /// # Errors
    ///
    /// Never in practice: the denominator is 10¹⁸.
    pub fn unit_value_ratio(&self) -> Result<Option<Ratio>, DomainError> {
        match self.unit_value {
            UnitValue::Bounded(value) => scaled_ratio(value.raw()).map(Some),
            UnitValue::Unbounded => Ok(None),
        }
    }

    /// The room in atomic units, as an exact ratio.
    ///
    /// # Errors
    ///
    /// Overflow if the room does not fit in `i128`.
    pub fn room_ratio(&self) -> Result<Ratio, DomainError> {
        let room = i128::try_from(self.room.0).map_err(|_| DomainError::Overflow)?;
        scaled_ratio(room)
    }
}

fn scaled_ratio(raw: i128) -> Result<Ratio, DomainError> {
    Ok(Ratio::new(raw, SUB_ATOMIC_PER_ATOMIC.cast_signed())?)
}

fn math(error: edge_math::MathError) -> DomainError {
    DomainError::ModelArithmetic(error)
}

fn sub_atomic_of(cents: Cents) -> Result<u128, DomainError> {
    u128::try_from(cents.0)
        .map_err(|_| DomainError::NegativeAmount("boost budget"))?
        .checked_mul(SUB_ATOMIC_PER_ATOMIC)
        .ok_or(DomainError::Overflow)
}

/// `⌊f·amount⌋` for f in [0, 1] as a ratio.
pub(crate) fn scale_by(fraction: Ratio, amount: SubAtomic) -> Result<SubAtomic, DomainError> {
    let numerator = u128::try_from(fraction.numer()).map_err(|_| DomainError::Overflow)?;
    let denominator = u128::try_from(fraction.denom()).map_err(|_| DomainError::Overflow)?;
    edge_math::mul_div_floor(amount.0, numerator, denominator)
        .map(SubAtomic)
        .map_err(math)
}

impl BookRecord {
    /// The book's boost base `⌊(m − 1)·max(0, C)·10¹⁸⌋`; 0 when its credit is 0 (D65).
    ///
    /// # Errors
    ///
    /// Overflow if the base does not fit.
    pub fn boost_base(&self) -> Result<SubAtomic, DomainError> {
        let cost = match self.raw_cost {
            Some(cost) if cost.is_positive() && self.credit.is_positive() => cost,
            Some(_) | None => return Ok(SubAtomic::ZERO),
        };
        let boost = self.multiplier.ratio()?.checked_sub(Ratio::ONE)?;
        Ok(SubAtomic::floor_of(boost.checked_mul(cost)?)?.0)
    }
}

impl Episode {
    fn starting(onset: Epoch, deficit: Cents, mu_slow: u128) -> Result<Self, DomainError> {
        let stall_hours = if mu_slow == 0 {
            None
        } else {
            let numerator = sub_atomic_of(deficit)?
                .checked_mul(HOURS_PER_DAY)
                .ok_or(DomainError::Overflow)?;
            Some(u64::try_from(numerator.div_ceil(mu_slow)).unwrap_or(u64::MAX))
        };
        Ok(Self {
            onset,
            stall_hours,
            peak_deficit: Cents::ZERO,
            allocated: SubAtomic::ZERO,
            phase: EpisodePhase::Underwater,
        })
    }

    /// k = ⌊max(0, hours underwater − stall)/24⌋ at the close of `epoch`.
    fn growth_steps(&self, epoch: Epoch) -> u32 {
        let Some(stall) = self.stall_hours else {
            return 0;
        };
        let hours = u128::from(epoch.0.saturating_sub(self.onset.0)) * HOURS_PER_DAY + 1;
        let past = hours.saturating_sub(u128::from(stall));
        u32::try_from(past / HOURS_PER_DAY).unwrap_or(u32::MAX)
    }
}

/// The underwater test's inputs at close step 6.
struct Standing {
    underwater: bool,
    deficit: Cents,
    queue: Cents,
}

impl LedgerState {
    /// The underwater test on the state after close step 3, whose split pays `paid_out`
    /// out of house cash: armed ∧ (queue > 0 ∨ E < 0.5·funded floor), E with the queue
    /// inside, and the deficit `⌈0.5·funded floor − E⌉⁺`.
    fn standing(&self, paid_out: Cents) -> Result<Standing, DomainError> {
        let queue = self.queue_debt()?;
        let equity =
            i128::from(self.custody.house_cash.0) - i128::from(paid_out.0) - i128::from(queue.0);
        let funded = i128::from(self.model.funded_floor.0);
        let half = funded.div_euclid(2) + funded.rem_euclid(2);
        let deficit = i64::try_from((half - equity).max(0)).map_err(|_| DomainError::Overflow)?;
        Ok(Standing {
            underwater: self.model.armed && (queue.0 > 0 || 2 * equity < funded),
            deficit: Cents(deficit),
            queue,
        })
    }

    /// The episode after the underwater test of this close (before its reset, which waits
    /// until the room of this close is taken).
    fn episode_at(&self, standing: &Standing) -> Result<Option<Episode>, DomainError> {
        let epoch = self.clock.open_epoch;
        let current = self.boost.episode;
        if !standing.underwater {
            return Ok(current.map(|episode| Episode {
                phase: EpisodePhase::Calm,
                ..episode
            }));
        }
        let episode = match current {
            Some(episode) => episode,
            None => Episode::starting(epoch, standing.deficit, self.model.mu_slow.0)?,
        };
        Ok(Some(Episode {
            peak_deficit: episode
                .peak_deficit
                .max(standing.deficit)
                .max(standing.queue),
            phase: EpisodePhase::Underwater,
            ..episode
        }))
    }

    /// `room_e = max(0, min(peak deficit − allocated this episode, ⌊S/20⌋ − allocated in
    /// e − 29 … e − 1))`, in 10⁻¹⁸ atomic units.
    fn room(&self, episode: Option<&Episode>, supply: i64) -> Result<u128, DomainError> {
        let Some(episode) = episode else {
            return Ok(0);
        };
        let quota = sub_atomic_of(episode.peak_deficit)?.saturating_sub(episode.allocated.0);
        let first = self.clock.open_epoch.0.saturating_sub(ROLLING_EPOCHS - 1);
        let rolling = self
            .boost
            .allocated
            .range(Epoch(first)..self.clock.open_epoch)
            .try_fold(0_u128, |sum, (_, allocated)| sum.checked_add(allocated.0))
            .ok_or(DomainError::Overflow)?;
        let budget = sub_atomic_of(Cents(supply / 20))?.saturating_sub(rolling);
        Ok(quota.min(budget))
    }

    /// Close step 6 (ECONOMY §3.7, §11): the underwater test and episode bookkeeping, then
    /// `f_e` for the books accepted in the open epoch, then Û₅⁺ and m for the next epoch.
    /// `paid_out` is what close step 3 takes out of house cash.
    ///
    /// # Errors
    ///
    /// Overflow, or a fixed-point failure in Û₅⁺.
    pub fn boost_close(&self, paid_out: Cents) -> Result<BoostClose, DomainError> {
        let standing = self.standing(paid_out)?;
        let episode = self.episode_at(&standing)?;
        let supply = self.supply_at_close()?.eligible()?;
        let room = self.room(episode.as_ref(), supply.0)?;
        let requested = self.boost.requested;
        let pro_rata = edge_math::pro_rata(room, requested.0).map_err(math)?;
        let raw = u128::try_from(pro_rata.raw()).map_err(|_| DomainError::Overflow)?;
        let allocated = edge_math::mul_div_ceil(raw, requested.0, SUB_ATOMIC_PER_ATOMIC)
            .map(SubAtomic)
            .map_err(math)?;
        let epoch = self.clock.open_epoch;
        let unit_value = edge_math::unit_value_up(UnitValueInputs {
            supply: Atomic(i128::from(supply.0)),
            genesis_stake: Atomic(i128::from(self.genesis_stake()?.0)),
            mu_per_day: Fixed::from_raw(
                i128::try_from(self.model.mu_slow.0).map_err(|_| DomainError::Overflow)?,
            ),
            days_to_sunset: SUNSET.0.saturating_sub(epoch.0).saturating_sub(1),
        })
        .map_err(math)?;
        let next_multiplier = match (standing.underwater, episode) {
            (true, Some(episode)) => Multiplier(edge_math::posted_multiplier(
                unit_value,
                episode.growth_steps(epoch),
            )),
            (true, None) | (false, _) => Multiplier::ONE,
        };
        let episode = after_close(self.boost.episode, episode, standing.underwater, allocated)?;
        Ok(BoostClose {
            underwater: standing.underwater,
            next_multiplier,
            unit_value,
            room: SubAtomic(room),
            pro_rata,
            allocated,
            episode,
        })
    }

    /// The boost state after close e, whose supply (after activation) is `supply`: the
    /// allocation joins the rolling budget, the boost base of the books finalized in e is
    /// resolved into epoch e's supply total, and Σ starts afresh.
    pub(crate) fn boost_after(
        &self,
        close: &BoostClose,
        supply: &mut Supply,
    ) -> Result<BoostState, DomainError> {
        let epoch = self.clock.open_epoch;
        let resolved = scale_by(close.pro_rata_ratio()?, self.boost.base)?;
        if resolved.0 > 0 {
            let total = supply.issuing.get(&epoch).copied().unwrap_or_default();
            let total = total.checked_add(resolved).ok_or(DomainError::Overflow)?;
            supply.issuing.insert(epoch, total);
        }
        let mut allocated = self.boost.allocated.clone();
        allocated.insert(epoch, close.allocated);
        let first = epoch.0.saturating_sub(ROLLING_EPOCHS - 2);
        allocated.retain(|kept, _| kept.0 >= first);
        Ok(BoostState {
            requested: SubAtomic::ZERO,
            base: SubAtomic::ZERO,
            episode: close.episode,
            allocated,
        })
    }

    /// Issues the boost of every pending bucket whose acceptance close has passed:
    /// `⌊f·base⌋` joins that bucket (ECONOMY §3.10). Part of every touch.
    pub(crate) fn resolve_boost(&self, view: &mut AccountView) -> Result<(), DomainError> {
        let mut buckets = view.holding.buckets.clone();
        for bucket in &mut buckets {
            if bucket.boost_base.0 == 0 || bucket.epoch >= self.clock.open_epoch {
                continue;
            }
            let close = self
                .supply
                .closes
                .get(&bucket.epoch)
                .ok_or(DomainError::MissingClose(bucket.epoch))?;
            let extra = scale_by(close.pro_rata, bucket.boost_base)?;
            let units = view.accrue(extra)?;
            view.boost = view.boost.checked_add(extra).ok_or(DomainError::Overflow)?;
            bucket.units.0 = bucket
                .units
                .0
                .checked_add(units.0)
                .ok_or(DomainError::Overflow)?;
            bucket.boost_base = SubAtomic::ZERO;
        }
        view.holding.buckets = buckets;
        Ok(())
    }
}

/// The episode after close step 6: the allocation joins its quota, and the second
/// consecutive close that is not underwater resets it (`previous` is the episode before the
/// close).
fn after_close(
    previous: Option<Episode>,
    episode: Option<Episode>,
    underwater: bool,
    allocated: SubAtomic,
) -> Result<Option<Episode>, DomainError> {
    let second_calm =
        !underwater && previous.is_some_and(|previous| previous.phase == EpisodePhase::Calm);
    match episode {
        Some(_) if second_calm => Ok(None),
        Some(episode) => Ok(Some(Episode {
            allocated: episode
                .allocated
                .checked_add(allocated)
                .ok_or(DomainError::Overflow)?,
            ..episode
        })),
        None => Ok(None),
    }
}
