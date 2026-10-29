//! Independent integer identities over public journal projections.
use super::AgentError;
use crate::economy::{
    journal::{
        events::{CapitalKind, EconomicEvent},
        ledger::{BookStatus, LedgerState},
    },
    ratio::Ratio,
    units::{SignedSubAtomic, SUB_ATOMIC_PER_ATOMIC},
};

pub(super) fn distributions(
    before: &LedgerState,
    after: &LedgerState,
    e: &EconomicEvent,
) -> Result<bool, AgentError> {
    let pool = after.holder_pool()?;
    let accounted = u128::try_from(pool.claimable.0)
        .ok()
        .and_then(|v| v.checked_mul(SUB_ATOMIC_PER_ATOMIC))
        .and_then(|v| v.checked_add(pool.carry.0))
        .and_then(|v| v.checked_add(pool.dust.0));
    let declared = u128::try_from(after.custody.distribution_credits.0)
        .ok()
        .and_then(|v| v.checked_mul(SUB_ATOMIC_PER_ATOMIC));
    if accounted != declared || after.custody.retained < before.custody.retained {
        return Ok(false);
    }
    if !preserves_holder_claims(before, after, e)? {
        return Ok(false);
    }
    let EconomicEvent::EpochClosed(c) = e else {
        return Ok(true);
    };
    let inputs = before.close_inputs()?;
    let supply = i128::from(inputs.supply.0);
    let half = i128::from(c.distributable.0) / 2;
    let holder = if supply == 0 {
        0
    } else if c.epoch.0 >= 1825 {
        half
    } else {
        half * supply / (supply + i128::from(before.genesis_stake()?.0))
    };
    let pay = u128::try_from(holder)
        .ok()
        .and_then(|v| v.checked_mul(SUB_ATOMIC_PER_ATOMIC))
        .and_then(|v| v.checked_add(inputs.carry.0));
    let committed = c
        .index
        .checked_sub(inputs.index)
        .and_then(|step| {
            u128::try_from(supply)
                .ok()
                .and_then(|s| step.checked_mul(s))
        })
        .and_then(|v| v.checked_add(c.carry.0));
    Ok(
        c.treasury_part.0 == c.distributable.0 - c.distributable.0 / 2
            && i128::from(c.holder_part.0) == holder
            && i128::from(c.retained.0) == half - holder
            && pay == committed,
    )
}

// A close changes the index; other events must preserve prior holder entitlements.
fn preserves_holder_claims(
    before: &LedgerState,
    after: &LedgerState,
    event: &EconomicEvent,
) -> Result<bool, AgentError> {
    if matches!(event, EconomicEvent::EpochClosed(_)) {
        return Ok(true);
    }
    if before.supply.closes != after.supply.closes {
        return Ok(false);
    }
    for &id in before.accounts.keys() {
        if before.edge_view(id, None)?.claimable > after.edge_view(id, None)?.claimable
            && !matches!(event, EconomicEvent::Claimed(c) if c.account == id)
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn credits(s: &LedgerState) -> Result<bool, AgentError> {
    for (&id, a) in &s.accounts {
        let mut base = 0_u128;
        let mut raw = 0_i128;
        for b in s.books.values().filter(|b| b.account == id) {
            let (rounded, dust) = crate::economy::units::SubAtomic::floor_of(b.credit)
                .map_err(crate::economy::journal::ledger::DomainError::from)?;
            if rounded != b.credit_floor || dust != b.credit_dust {
                return Ok(false);
            }
            if matches!(b.status, BookStatus::Finalized { .. }) {
                base = base
                    .checked_add(b.credit_floor.0)
                    .ok_or_else(|| AgentError::Config("credit sum overflow".into()))?;
                if let Some(c) = b.raw_cost {
                    raw = raw
                        .checked_add(
                            SignedSubAtomic::floor_of(c)
                                .map_err(crate::economy::journal::ledger::DomainError::from)?
                                .0,
                        )
                        .ok_or_else(|| AgentError::Config("raw C overflow".into()))?;
                }
            }
        }
        let credit = base
            .checked_add(a.boost.0)
            .and_then(|v| v.checked_add(a.coupons.0));
        if credit != Some(a.accumulator.0) || raw != a.raw_cost.0 {
            return Ok(false);
        }
    }
    let issued = s.accounts.values().map(|a| a.accumulator.0).sum::<u128>();
    let global = s.supply.issuing.values().map(|x| x.0).sum::<u128>() + s.supply.activated.0;
    // Lazy boost may be globally allocated before its account is touched.
    Ok(issued <= global)
}

pub(super) fn half_rule(
    s: &LedgerState,
    after: &LedgerState,
    e: &EconomicEvent,
) -> Result<bool, AgentError> {
    if after.model.achieved < after.model.donated_floor {
        return Ok(false);
    }
    if let EconomicEvent::EpochClosed(c) = e {
        let i = s.close_inputs()?;
        let owed = i
            .owed
            .notes
            .iter()
            .map(|(_, x)| i128::from(x.0))
            .sum::<i128>();
        let a = i.owed.advances;
        let owed = owed
            + [a.fund, a.treasury, a.standby, a.operator_queue]
                .iter()
                .map(|x| i128::from(x.0))
                .sum::<i128>();
        let spare = i128::from(i.house_cash.0)
            - i128::from(i.queue.0)
            - i128::from(i.payables.0)
            - i128::from(i.achieved.0)
            - i128::from(i.retained.0)
            - owed;
        let rise = i128::from(c.buffer_achieved.0) - i128::from(i.achieved.0);
        return Ok((i.queue.0 == 0 || rise == 0)
            && rise <= spare.max(0) / 2
            && c.floor.0 >= after.model.donated_floor.0 + s.custody.retained.0
            && i128::from(c.distributable.0)
                <= (i128::from(i.house_cash.0)
                    - i128::from(c.floor.0)
                    - i128::from(i.payables.0)
                    - owed)
                    .max(0));
    }
    Ok(after.model.achieved == s.model.achieved
        || matches!(e, EconomicEvent::CapitalEvent(c)
            if matches!(c.kind, CapitalKind::GenesisFloor | CapitalKind::Donation)))
}

pub(super) fn boost(
    before: &LedgerState,
    after: &LedgerState,
    event: &EconomicEvent,
) -> Result<bool, AgentError> {
    for note in after.recap.notes.values() {
        let cap = Ratio::new(i128::from(note.original.0), 10)
            .map_err(crate::economy::journal::ledger::DomainError::from)?;
        if note.coupon > cap {
            return Ok(false);
        }
    }
    let EconomicEvent::EpochClosed(close) = event else {
        return Ok(true);
    };
    if close.next_multiplier.0 > 100 {
        let Some(value) = close.unit_value else {
            return Ok(false);
        };
        let multiplier = Ratio::new(i128::from(close.next_multiplier.0), 100)
            .map_err(crate::economy::journal::ledger::DomainError::from)?;
        let cap = Ratio::new(9, 10).map_err(crate::economy::journal::ledger::DomainError::from)?;
        if value
            .checked_mul(multiplier)
            .map_err(crate::economy::journal::ledger::DomainError::from)?
            > cap
        {
            return Ok(false);
        }
    }
    let fraction = close.pro_rata;
    if fraction < Ratio::ZERO || fraction > Ratio::ONE {
        return Ok(false);
    }
    let requested = Ratio::new(
        i128::try_from(before.boost.requested.0)
            .map_err(|_| AgentError::Config("boost overflow".into()))?,
        1_000_000_000_000_000_000,
    )
    .map_err(crate::economy::journal::ledger::DomainError::from)?;
    let allocated = fraction
        .checked_mul(requested)
        .map_err(crate::economy::journal::ledger::DomainError::from)?;
    let rolling = after.boost.allocated.values().map(|x| x.0).sum::<u128>();
    let supply = after.supply_at_close()?.activated.0;
    Ok(allocated <= close.budget_room && rolling <= supply / 20)
}
