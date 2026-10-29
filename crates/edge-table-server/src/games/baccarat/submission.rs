//! The submission at DEAL (ADR BA-0003; Baccarat grill Q30, Q70-Q73): the crate's own pass
//! re-checks the previewed book, removing and refunding stakes below their minimum and
//! trimming side bets over a reduced allowance; a book left empty is refused with the
//! preview kept. Its changes are published, target by target, before the first card (Q71).
use super::{refusals, roster};
use crate::protocol::Refusal;
use craps_terminal::baccarat::rules::{Bet, Money, Table};
use serde_json::{json, Value};

/// One target the submission changed: its previewed and submitted stakes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub bet: Bet,
    pub previewed: Money,
    pub submitted: Money,
}

/// Submits `table`'s book in place (the crate's `submit`), returning what it changed in
/// the crate's order.
///
/// # Errors
/// `empty_book` on an empty book; the crate's refusal (`no_valid_wager`) with the table and
/// its preview untouched.
pub fn submit(table: &mut Table) -> Result<Vec<Change>, Refusal> {
    if table.stakes.is_empty() {
        return Err(Refusal::new("empty_book", "Place a chip first", None));
    }
    let submission = table
        .submit()
        .map_err(|message| refusals::refusal(&message, None))?;
    Ok(submission
        .changes
        .into_iter()
        .map(|(bet, previewed, submitted)| Change {
            bet,
            previewed,
            submitted,
        })
        .collect())
}

/// The submission as `game_state` publishes it: `[{target, previewed, submitted}]`.
#[must_use]
pub fn public(changes: &[Change]) -> Value {
    changes
        .iter()
        .map(|change| {
            json!({
                "target": roster::target_id(change.bet),
                "previewed": change.previewed,
                "submitted": change.submitted,
            })
        })
        .collect()
}
