use super::{performance, shares, subcents};
use crate::economy::{
    account_queue::QueueProjection,
    account_ui::{AccountUiError, DistributionPoint, ObservedDetails, ObservedEpoch, ShareChange},
    journal::{edge::EdgeView, events::EconomicEvent, ledger::LedgerState, ApplyOutcome, Journal},
    owner::Economy,
    ratio::Ratio,
    units::{AccountId, Epoch},
};

#[derive(Default)]
pub(super) struct Series {
    pub fixed: Vec<DistributionPoint>,
    pub vintages: Vec<DistributionPoint>,
}

struct Replay {
    history: Vec<ObservedEpoch>,
    performance: performance::Performance,
    closes: Vec<(Epoch, EdgeView, u128)>,
    mixed: bool,
}

impl Replay {
    fn observe(
        &mut self,
        state: &LedgerState,
        account: AccountId,
        epoch: Epoch,
    ) -> Result<(), AccountUiError> {
        let Some(mut view) = state.accounts.get(&account).cloned() else {
            return Ok(());
        };
        state.settle_account(&mut view)?;
        self.history.push(ObservedEpoch {
            epoch,
            expected: self.performance.expected()?,
            actual: self.performance.actual,
            distributions: subcents(view.holding.accrued.0)?,
            open_expected: performance::open(state, account)?,
        });
        Ok(())
    }

    fn event(
        &mut self,
        state: &LedgerState,
        event: &EconomicEvent,
        account: AccountId,
    ) -> Result<(), AccountUiError> {
        if let EconomicEvent::Finalized(finalized) = event {
            let book = state
                .books
                .get(&finalized.book)
                .ok_or(AccountUiError::InvalidHistory)?;
            self.mixed |= book.multiplier.0 > 100;
            if book.account == account {
                self.performance.finalized(book)?;
            }
        }
        if let EconomicEvent::CouponIssued(_) = event {
            self.mixed = true;
        }
        if let EconomicEvent::EpochClosed(close) = event {
            self.observe(state, account, close.epoch)?;
            if state.accounts.contains_key(&account) {
                self.closes
                    .push((close.epoch, state.edge_view(account, None)?, close.index));
            }
        }
        Ok(())
    }

    fn change(&self) -> Result<(Option<Ratio>, Option<ShareChange>), AccountUiError> {
        let mut closes = self.closes.iter().rev();
        let (Some((_, current, _)), Some((_, previous, _))) = (closes.next(), closes.next()) else {
            return Ok((None, None));
        };
        Ok(shares::change(previous, current, self.mixed)?)
    }
}

pub(super) fn read(
    owner: &Economy,
    account: AccountId,
    queue: QueueProjection,
) -> Result<(ObservedDetails, Series, Option<ShareChange>), AccountUiError> {
    let mut journal = Journal::new(owner.state().genesis);
    let mut replay = Replay {
        history: Vec::new(),
        performance: performance::Performance::empty(),
        closes: Vec::new(),
        mixed: false,
    };
    for envelope in owner.history()? {
        match journal.apply(envelope.clone()) {
            ApplyOutcome::Applied { .. } => {}
            ApplyOutcome::Duplicate | ApplyOutcome::Buffered | ApplyOutcome::Quarantined(_) => {
                return Err(AccountUiError::InvalidHistory);
            }
        }
        replay.event(journal.state(), &envelope.event, account)?;
    }
    replay.observe(journal.state(), account, journal.state().clock.open_epoch)?;
    let series = series(&replay.closes)?;
    let (total, change) = replay.change()?;
    Ok((
        ObservedDetails {
            account,
            seq: queue.seq,
            history: replay.history,
            queue,
            share_change_total: total,
        },
        series,
        change,
    ))
}

fn series(closes: &[(Epoch, EdgeView, u128)]) -> Result<Series, AccountUiError> {
    let mut series = Series::default();
    let mut previous_index = 0;
    let mut previous_eligible = 0;
    let mut first_index = None;
    let latest = closes.last().map_or(0, |(_, _, index)| *index);
    for (epoch, edge, index) in closes {
        if edge.eligible.0 > previous_eligible {
            first_index.get_or_insert(previous_index);
            series.vintages.push(DistributionPoint {
                epoch: Epoch(
                    epoch
                        .0
                        .checked_sub(1)
                        .ok_or(AccountUiError::InvalidHistory)?,
                ),
                per_unit: Some(subcents(
                    latest
                        .checked_sub(previous_index)
                        .ok_or(AccountUiError::InvalidHistory)?,
                )?),
            });
        }
        if let Some(first) = first_index {
            series.fixed.push(DistributionPoint {
                epoch: *epoch,
                per_unit: Some(subcents(
                    index
                        .checked_sub(first)
                        .ok_or(AccountUiError::InvalidHistory)?,
                )?),
            });
        }
        previous_index = *index;
        previous_eligible = edge.eligible.0;
    }
    Ok(series)
}
