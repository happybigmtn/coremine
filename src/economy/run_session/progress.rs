//! Account-bound progress over the actual applied book prefix.
use super::{ActiveRun, RunMaxProfit, RunProgress, RunStopReason};
use crate::economy::{
    journal::{
        events::RunRef,
        ledger::{BookRecord, BookStatus, DomainError, LedgerState},
    },
    quote::types::Quote,
    units::{BookId, Cents},
};
use std::collections::BTreeSet;

#[derive(Default)]
struct Prefix {
    net: i128,
    finalized: usize,
    pending: Option<(BookId, Cents)>,
    voided: bool,
}

fn invalid() -> DomainError {
    DomainError::Admission("Run session does not match its account-bound book prefix")
}

fn cents(value: i128) -> Result<Cents, DomainError> {
    i64::try_from(value)
        .map(Cents)
        .map_err(|_| DomainError::Overflow)
}

fn debit(quote: &Quote) -> Result<i128, DomainError> {
    let amount = i128::from(quote.terms.stake.0)
        .checked_add(i128::from(quote.terms.fees.0))
        .ok_or(DomainError::Overflow)?;
    if amount <= 0 {
        return Err(invalid());
    }
    Ok(amount)
}

impl Prefix {
    fn observe(&mut self, id: BookId, book: &BookRecord) -> Result<(), DomainError> {
        if self.pending.is_some() || self.voided {
            return Err(invalid());
        }
        match book.status {
            BookStatus::Finalized { gross, .. } => {
                let net = i128::from(gross.0)
                    .checked_sub(i128::from(book.locked()?.0))
                    .ok_or(DomainError::Overflow)?;
                self.net = self.net.checked_add(net).ok_or(DomainError::Overflow)?;
                self.finalized = self.finalized.checked_add(1).ok_or(DomainError::Overflow)?;
            }
            BookStatus::Accepted | BookStatus::Settled { .. } => {
                self.pending = Some((id, book.locked()?));
            }
            BookStatus::Voided { .. } => self.voided = true,
        }
        Ok(())
    }
}

fn validate_book(run: &ActiveRun, index: usize, book: &BookRecord) -> Result<(), DomainError> {
    let number = index.checked_add(1).ok_or(DomainError::Overflow)?;
    let reference = RunRef {
        run: run.id,
        index: u32::try_from(number).map_err(|_| DomainError::Overflow)?,
    };
    let quote = run.quote.rounds.get(index).ok_or_else(invalid)?;
    let same = [
        book.account == run.account,
        book.run == Some(reference),
        book.quote_id == quote.id,
    ];
    if !same.into_iter().all(std::convert::identity) {
        return Err(invalid());
    }
    Ok(())
}

fn prefix(run: &ActiveRun, state: &LedgerState) -> Result<Prefix, DomainError> {
    let mut prefix = Prefix::default();
    let mut seen = BTreeSet::new();
    for (index, id) in run.books.iter().enumerate() {
        if !seen.insert(*id) {
            return Err(invalid());
        }
        let book = state.books.get(id).ok_or(DomainError::UnknownBook(*id))?;
        validate_book(run, index, book)?;
        prefix.observe(*id, book)?;
    }
    Ok(prefix)
}

fn reason(run: &ActiveRun, prefix: &Prefix) -> Option<RunStopReason> {
    if prefix.voided {
        return Some(RunStopReason::Voided);
    }
    if prefix.pending.is_some() {
        return None;
    }
    if prefix.finalized == run.quote.rounds.len() {
        return Some(RunStopReason::Completed);
    }
    let policy = &run.quote.policy;
    if policy
        .stop_loss()
        .is_some_and(|sl| prefix.net <= -i128::from(sl.0))
    {
        return Some(RunStopReason::StopLoss);
    }
    if policy
        .take_profit()
        .is_some_and(|tp| prefix.net >= i128::from(tp.0))
    {
        return Some(RunStopReason::TakeProfit);
    }
    None
}

fn future_profit(run: &ActiveRun) -> Result<RunMaxProfit, DomainError> {
    run.quote.rounds[run.books.len()..]
        .iter()
        .try_fold(0_i128, |total, quote| {
            if quote.terms.max_profit.0 < 0 {
                return Err(invalid());
            }
            total
                .checked_add(i128::from(quote.terms.max_profit.0))
                .ok_or(DomainError::Overflow)
        })
        .map(RunMaxProfit)
}

fn required(run: &ActiveRun, prefix: &Prefix) -> Result<Cents, DomainError> {
    let mut sum = 0_i128;
    let mut largest = 0_i128;
    for quote in &run.quote.rounds[prefix.finalized..] {
        let amount = debit(quote)?;
        sum = sum.checked_add(amount).ok_or(DomainError::Overflow)?;
        largest = largest.max(amount);
    }
    let bound = if let Some(sl) = run.quote.policy.stop_loss() {
        i128::from(sl.0)
            .checked_add(prefix.net)
            .and_then(|value| value.checked_add(largest))
            .ok_or(DomainError::Overflow)?
    } else {
        sum
    };
    let funded = prefix.pending.map_or(0, |(_, amount)| i128::from(amount.0));
    let future = sum
        .min(bound)
        .checked_sub(funded)
        .ok_or(DomainError::Overflow)?;
    cents(future.max(0))
}

fn validate_shape(run: &ActiveRun) -> Result<(), DomainError> {
    let length = run.quote.rounds.len();
    let longest = usize::try_from(run.quote.policy.max_length()).map_err(|_| invalid())?;
    let valid = [
        length > 0,
        length <= longest,
        length == run.quote.policy.multiples().len(),
        length == run.draws.len(),
        run.books.len() <= length,
    ];
    if !valid.into_iter().all(std::convert::identity) {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn read(run: &ActiveRun, state: &LedgerState) -> Result<RunProgress, DomainError> {
    validate_shape(run)?;
    let prefix = prefix(run, state)?;
    let reason = reason(run, &prefix);
    let available = state
        .accounts
        .get(&run.account)
        .ok_or_else(invalid)?
        .available;
    if available.0 < 0 {
        return Err(invalid());
    }
    let (required, profit) = if reason.is_some() {
        (Cents::ZERO, RunMaxProfit(0))
    } else {
        (required(run, &prefix)?, future_profit(run)?)
    };
    let next = run
        .books
        .len()
        .checked_add(1)
        .ok_or(DomainError::Overflow)?;
    Ok(RunProgress {
        net: cents(prefix.net)?,
        reserved: required.min(available),
        required,
        pending: prefix.pending.map(|(id, _)| id),
        reason,
        next_index: u32::try_from(next).map_err(|_| DomainError::Overflow)?,
        future_profit: profit,
    })
}
