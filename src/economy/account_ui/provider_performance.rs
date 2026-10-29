use crate::economy::{
    journal::ledger::{BookRecord, BookStatus, DomainError, LedgerState},
    ratio::Ratio,
    units::{AccountId, Cents},
};

#[derive(Default)]
pub(super) struct Performance {
    pub cost: Option<Ratio>,
    pub actual: Cents,
}

impl Performance {
    pub fn empty() -> Self {
        Self {
            cost: Some(Ratio::ZERO),
            actual: Cents::ZERO,
        }
    }

    pub fn finalized(&mut self, book: &BookRecord) -> Result<(), DomainError> {
        let BookStatus::Finalized { gross, .. } = book.status else {
            return Err(DomainError::Overflow);
        };
        self.cost = sum(self.cost, book.raw_cost)?;
        let net = gross
            .checked_sub(book.locked()?)
            .ok_or(DomainError::Overflow)?;
        self.actual = self.actual.checked_add(net).ok_or(DomainError::Overflow)?;
        Ok(())
    }

    pub fn expected(&self) -> Result<Option<Ratio>, DomainError> {
        negate(self.cost)
    }
}

fn sum(left: Option<Ratio>, right: Option<Ratio>) -> Result<Option<Ratio>, DomainError> {
    match (left, right) {
        (Some(left), Some(right)) => Ok(Some(left.checked_add(right)?)),
        (None, _) | (_, None) => Ok(None),
    }
}

fn negate(value: Option<Ratio>) -> Result<Option<Ratio>, DomainError> {
    value
        .map(Ratio::checked_neg)
        .transpose()
        .map_err(DomainError::from)
}

pub(super) fn open(state: &LedgerState, account: AccountId) -> Result<Option<Ratio>, DomainError> {
    let mut total = Some(Ratio::ZERO);
    for book in state.books.values().filter(|book| book.account == account) {
        match book.status {
            BookStatus::Accepted | BookStatus::Settled { .. } => total = sum(total, book.raw_cost)?,
            BookStatus::Finalized { .. } | BookStatus::Voided { .. } => {}
        }
    }
    negate(total)
}
