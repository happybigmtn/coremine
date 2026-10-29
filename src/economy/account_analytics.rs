//! Read-only account totals at one complete applied journal head.
use crate::economy::{
    journal::ledger::{BookRecord, BookStatus, DomainError},
    owner::{Economy, EconomyError},
    ratio::Ratio,
    units::{AccountId, Cents, Seq, SubCents},
};

/// Exact account totals; no forecast or ownership attribution is implied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Analytics {
    pub account: AccountId,
    pub seq: Option<Seq>,
    /// Exact cumulative C in cents for settled/finalized books; None if any is unpriced.
    pub settled_cost: Option<Ratio>,
    /// Expected net of accepted, unresolved books, in exact cents.
    pub open_expected: Option<Ratio>,
    /// Gross minus principal and fees, including earned but unpaid queued profit.
    pub actual_net: Cents,
    /// Winning profit actually credited to cash; excludes principal and unpulled rights.
    pub credited_game_profit: Cents,
    pub queue_unfunded: Cents,
    pub queue_funded_unpulled: Cents,
    /// Cumulative index entitlement in 10^-18 cents; claims are already included.
    pub lifetime_distributions: SubCents,
    pub claimed_distributions: Cents,
    pub claimable_distributions: Cents,
    /// Settled money outcomes whose credit finalization has not yet completed.
    pub pending_finalizations: usize,
}

#[derive(Default)]
struct Outcomes {
    cost: Option<Ratio>,
    open_cost: Option<Ratio>,
    net: Cents,
    profit: Cents,
    pending: usize,
}

fn add(left: Cents, right: Cents) -> Result<Cents, DomainError> {
    left.checked_add(right).ok_or(DomainError::Overflow)
}

fn subtract(left: Cents, right: Cents) -> Result<Cents, DomainError> {
    left.checked_sub(right).ok_or(DomainError::Overflow)
}

fn sum_cost(left: Option<Ratio>, right: Option<Ratio>) -> Result<Option<Ratio>, DomainError> {
    match (left, right) {
        (Some(left), Some(right)) => Ok(Some(left.checked_add(right)?)),
        (None, _) | (_, None) => Ok(None),
    }
}

impl Outcomes {
    fn record(&mut self, book: &BookRecord) -> Result<(), DomainError> {
        match book.status {
            BookStatus::Accepted => self.open_cost = sum_cost(self.open_cost, book.raw_cost)?,
            BookStatus::Settled { gross, .. } => {
                self.pending += 1;
                self.settled(book, gross)?;
            }
            BookStatus::Finalized { gross, .. } => self.settled(book, gross)?,
            BookStatus::Voided { .. } => {}
        }
        Ok(())
    }

    fn settled(&mut self, book: &BookRecord, gross: Cents) -> Result<(), DomainError> {
        self.cost = sum_cost(self.cost, book.raw_cost)?;
        self.net = add(self.net, subtract(gross, book.locked()?)?)?;
        let profit = subtract(gross, book.principal()?)?.max(Cents::ZERO);
        self.profit = add(self.profit, profit)?;
        Ok(())
    }
}

/// Projects one account without advancing time or writing an event.
///
/// Settled includes a durable money outcome awaiting credit finalization. Open expected
/// net is kept apart; voided books contribute neither cost nor net. An unpriced book
/// makes its corresponding cost total unavailable, including when its EDGE credit is zero.
/// Lifetime distributions are canonical cumulative accrual, already including claims.
/// # Errors
/// Refuses poisoned owners, unknown accounts and checked arithmetic overflow.
pub fn project(owner: &Economy, account: AccountId) -> Result<Analytics, EconomyError> {
    let history = owner.history()?;
    let holding = owner.settled_holding(account)?;
    let edge = owner.edge(account)?;
    let mut outcomes = Outcomes {
        cost: Some(Ratio::ZERO),
        open_cost: Some(Ratio::ZERO),
        ..Outcomes::default()
    };
    for book in owner
        .state()
        .books
        .values()
        .filter(|book| book.account == account)
    {
        outcomes.record(book)?;
    }
    let queue = owner.queue_view(account)?;
    let mut unfunded = Cents::ZERO;
    let mut funded = Cents::ZERO;
    let mut unpulled = Cents::ZERO;
    for entry in queue.entries {
        unfunded = add(unfunded, subtract(entry.owed, entry.due)?)?;
        funded = add(funded, subtract(entry.due, entry.claimed)?)?;
        unpulled = add(unpulled, subtract(entry.owed, entry.claimed)?)?;
    }
    let open_expected = outcomes
        .open_cost
        .map(Ratio::checked_neg)
        .transpose()
        .map_err(DomainError::from)?;
    Ok(Analytics {
        account,
        seq: history.last().map(|envelope| envelope.seq),
        settled_cost: outcomes.cost,
        open_expected,
        actual_net: outcomes.net,
        credited_game_profit: subtract(outcomes.profit, unpulled)?,
        queue_unfunded: unfunded,
        queue_funded_unpulled: funded,
        lifetime_distributions: holding.accrued,
        claimed_distributions: holding.claimed,
        claimable_distributions: edge.claimable,
        pending_finalizations: outcomes.pending,
    })
}
