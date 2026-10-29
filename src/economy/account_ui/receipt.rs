//! Exact finalized-book entitlement, separate from the wallet's accumulated issued units.
use crate::economy::{
    journal::events::EconomicEvent,
    owner::{Economy, EconomyError},
    units::{AccountId, BookId},
};

/// Reads the actual event rather than assigning accumulated rounding dust to a wager.
/// # Errors
/// Refuses incomplete/poisoned owner history and unknown or foreign-account books.
pub fn credit(owner: &Economy, account: AccountId, book: BookId) -> Result<String, EconomyError> {
    let history = owner.history()?;
    let record = owner
        .state()
        .books
        .get(&book)
        .ok_or(EconomyError::UnknownBook(book))?;
    if record.account != account {
        return Err(EconomyError::UnknownBook(book));
    }
    for row in history {
        if let EconomicEvent::Finalized(event) = row.event {
            if event.book == book {
                let units = event
                    .units
                    .checked_div(crate::economy::ratio::Ratio::integer(100))
                    .map_err(crate::economy::journal::ledger::DomainError::from)?;
                return Ok(format!(
                    "EDGE {} · Finalized epoch {} · book {}",
                    super::format::exact(units, 4),
                    event.epoch.0,
                    book.0
                ));
            }
        }
    }
    Ok("EDGE unavailable · book not finalized".into())
}
