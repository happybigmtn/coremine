//! Read-only queue-ahead forecasts with an explicit caller-supplied observation clock.
use crate::economy::{
    clock::{UnixTime, EPOCH_SECONDS, HOUR_SECONDS},
    journal::{
        ledger::DomainError,
        queue::{EntryView, HeadView},
    },
    owner::{Economy, EconomyError},
    ratio::Ratio,
    units::{AccountId, Cents, Epoch, Seq},
};

/// Live capped rooms, without assuming future refills, repayments or new commitments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackstopRoom {
    pub fund: Cents,
    pub treasury: Cents,
    pub notes: Cents,
    pub standby: Cents,
    pub total: Cents,
}

/// Availability of the already-funded part; distinct from the entry's unfunded right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FundedStatus {
    None,
    WaitingSeal(Cents),
    PayableNow(Cents),
}

/// First strictly future daily close whose frozen room plus trailing income covers ahead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseEstimate {
    pub epoch: Epoch,
    pub at: UnixTime,
    pub wait_seconds: i64,
}

/// Coverage of earlier-tranche unpaid debt, never a promise to pay this whole entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AheadEstimate {
    pub income_only_days: Option<Ratio>,
    pub backstop_close: Option<CloseEstimate>,
}

/// No estimate is needed for funded rights; a stale owner needs external clock catch-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forecast {
    NotNeeded,
    NeedsCatchUp,
    Ahead(AheadEstimate),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryProjection {
    pub entry: EntryView,
    pub unfunded: Cents,
    pub funded_unpulled: Cents,
    pub funded: FundedStatus,
    pub forecast: Forecast,
}

/// One immutable journal head with an explicitly untrusted caller observation context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueProjection {
    pub account: AccountId,
    pub seq: Option<Seq>,
    /// Caller supplied; this module does not attest that it equals the owner's clock.
    pub as_of: UnixTime,
    pub needs_catch_up: bool,
    pub room: BackstopRoom,
    pub debt: Cents,
    pub inflow_24h: Cents,
    pub head: Option<HeadView>,
    pub entries: Vec<EntryProjection>,
}

fn add(left: Cents, right: Cents) -> Result<Cents, DomainError> {
    left.checked_add(right).ok_or(DomainError::Overflow)
}

fn boundary(origin: i64, count: u64, seconds: i64) -> Result<i64, DomainError> {
    i64::try_from(count)
        .ok()
        .and_then(|value| value.checked_mul(seconds))
        .and_then(|offset| origin.checked_add(offset))
        .ok_or(DomainError::Overflow)
}

fn room(owner: &Economy) -> Result<BackstopRoom, DomainError> {
    let state = owner.state();
    let fund = state.custody.queue_fund;
    let treasury = state.treasury_spare()?;
    let notes = state.note_facility_left()?;
    let standby = state.standby_room()?;
    Ok(BackstopRoom {
        fund,
        treasury,
        notes,
        standby,
        total: add(add(fund, treasury)?, add(notes, standby)?)?,
    })
}

fn clock_context(owner: &Economy, as_of: UnixTime) -> Result<bool, EconomyError> {
    let timeline = owner.timeline();
    let hour = timeline
        .hour_of(as_of)
        .ok_or(EconomyError::ClockBeforeGenesis { now: as_of })?;
    let current = owner.state().current_hour();
    let epoch = owner.state().clock.open_epoch;
    let hour_start = boundary(timeline.origin().0, current.0, HOUR_SECONDS)?;
    let epoch_start = boundary(timeline.origin().0, u64::from(epoch.0), EPOCH_SECONDS)?;
    let minimum = timeline.genesis.0.max(hour_start).max(epoch_start);
    if as_of.0 < minimum {
        return Err(EconomyError::ClockRegressed {
            now: as_of,
            hour,
            next: current,
        });
    }
    Ok(hour > current || hour.0 / 24 > u64::from(epoch.0))
}

fn subtract(left: Cents, right: Cents) -> Result<Cents, DomainError> {
    left.checked_sub(right)
        .filter(|amount| amount.0 >= 0)
        .ok_or(DomainError::Overflow)
}

fn ceil_div(numerator: i128, denominator: i128) -> i128 {
    numerator / denominator + i128::from(numerator % denominator != 0)
}

struct ForecastContext {
    as_of: UnixTime,
    origin: UnixTime,
    room: Cents,
    inflow: Cents,
    stale: bool,
}

impl ForecastContext {
    fn close(&self, residual: Cents) -> Result<Option<CloseEstimate>, DomainError> {
        if residual.0 > 0 && self.inflow.0 == 0 {
            return Ok(None);
        }
        let seconds = if residual.0 == 0 {
            0
        } else {
            ceil_div(
                i128::from(residual.0) * i128::from(EPOCH_SECONDS),
                i128::from(self.inflow.0),
            )
        };
        let elapsed = i128::from(self.as_of.0) - i128::from(self.origin.0);
        let day = (elapsed / i128::from(EPOCH_SECONDS) + 1)
            .max(ceil_div(elapsed + seconds, i128::from(EPOCH_SECONDS)));
        let epoch = u32::try_from(day - 1).map_err(|_| DomainError::Overflow)?;
        let absolute = i128::from(self.origin.0) + day * i128::from(EPOCH_SECONDS);
        let at = i64::try_from(absolute).map_err(|_| DomainError::Overflow)?;
        let wait_seconds = at.checked_sub(self.as_of.0).ok_or(DomainError::Overflow)?;
        Ok(Some(CloseEstimate {
            epoch: Epoch(epoch),
            at: UnixTime(at),
            wait_seconds,
        }))
    }

    fn forecast(&self, entry: EntryView, unfunded: Cents) -> Result<Forecast, DomainError> {
        if unfunded.0 == 0 {
            return Ok(Forecast::NotNeeded);
        }
        if self.stale {
            return Ok(Forecast::NeedsCatchUp);
        }
        let residual = entry
            .ahead
            .checked_sub(self.room)
            .ok_or(DomainError::Overflow)?;
        let residual = residual.max(Cents::ZERO);
        let income_only_days = if self.inflow.0 == 0 {
            None
        } else {
            Some(Ratio::new(
                i128::from(residual.0),
                i128::from(self.inflow.0),
            )?)
        };
        Ok(Forecast::Ahead(AheadEstimate {
            income_only_days,
            backstop_close: self.close(residual)?,
        }))
    }

    fn entry(&self, entry: EntryView) -> Result<EntryProjection, DomainError> {
        let unfunded = subtract(entry.owed, entry.due)?;
        let funded_unpulled = subtract(entry.due, entry.claimed)?;
        let funded = match (funded_unpulled.0, entry.sealed) {
            (0, _) => FundedStatus::None,
            (_, true) => FundedStatus::PayableNow(funded_unpulled),
            (_, false) => FundedStatus::WaitingSeal(funded_unpulled),
        };
        Ok(EntryProjection {
            entry,
            unfunded,
            funded_unpulled,
            funded,
            forecast: self.forecast(entry, unfunded)?,
        })
    }
}

/// Projects queue rights without ticking or writing any event.
///
/// `as_of` is a trusted application clock seam for forecast context, not money authority.
/// The caller must supply the actual owner clock; this pure API cannot attest that fact.
/// Pending hour/epoch catch-up suppresses forecasts. All estimates concern amount AHEAD,
/// not payment of the entry itself. Income-only estimates require continued play.
/// # Errors
/// Poisoned owners, unknown accounts, a clock before known state, or arithmetic overflow.
pub fn project_at(
    owner: &Economy,
    account: AccountId,
    as_of: UnixTime,
) -> Result<QueueProjection, EconomyError> {
    let history = owner.history()?;
    if !owner.state().accounts.contains_key(&account) {
        return Err(EconomyError::UnknownAccount(account));
    }
    let needs_catch_up = clock_context(owner, as_of)?;
    let queue = owner.state().queue_view(account, as_of)?;
    let room = room(owner)?;
    let context = ForecastContext {
        as_of,
        origin: owner.timeline().origin(),
        room: room.total,
        inflow: queue.inflow_24h,
        stale: needs_catch_up,
    };
    let entries = queue
        .entries
        .into_iter()
        .map(|entry| context.entry(entry))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(QueueProjection {
        account,
        seq: history.last().map(|envelope| envelope.seq),
        as_of,
        needs_catch_up,
        room,
        debt: queue.debt,
        inflow_24h: queue.inflow_24h,
        head: queue.head,
        entries,
    })
}
