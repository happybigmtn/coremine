//! The book over one rule-crate table (Baccarat grill Q32-Q35, Q67-Q69, Q77): each shared
//! command is the crate's own method on a copy of the table; refusals are `refusals`'.
use super::{
    refusals::{code, refusal, warning},
    roster,
};
use crate::protocol::{PublicBook, Refusal};
use craps_terminal::baccarat::rules::{Bet, Money, Table};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The stakes of a crate table as a protocol book.
#[must_use]
pub fn public_book(stakes: &BTreeMap<Bet, Money>) -> PublicBook {
    stakes
        .iter()
        .map(|(bet, stake)| (roster::target_id(*bet).to_owned(), *stake))
        .collect()
}

/// Up to `chips` placements of `chip` on `bet`, on a copy of `table`, in order, stopping at
/// the first refusal and keeping the successful prefix (Q68, amended 2026-10-22), so a batch
/// always leaves the book that many Enter presses leave. The reply's detail (Q77):
/// `{target, chip, requested, placed, effective, warnings, stopped?}`: `requested` and
/// `placed` count chips, `effective` is what the target gained, `warnings` are the last
/// accepted placement's clip codes and `stopped` the refusal that ended the batch early.
///
/// # Errors
/// The crate's refusal of the first placement; nothing changes.
pub fn place(table: &Table, bet: Bet, chip: Money, chips: u32) -> Result<(Table, Value), Refusal> {
    let mut candidate = table.clone();
    let before = candidate.stakes.get(&bet).copied().unwrap_or(0);
    let mut warnings = Vec::new();
    let mut placed = 0_u32;
    let mut stopped = None;
    while placed < chips {
        let attempt = candidate.quote(bet, chip).and_then(|quote| {
            candidate.place(bet, chip)?;
            Ok(quote)
        });
        match attempt {
            Ok(quote) => {
                warnings = quote.warnings.iter().map(|w| warning(w)).collect();
                placed += 1;
            }
            Err(message) if placed == 0 => return Err(refusal(&message, Some(bet))),
            Err(message) => {
                stopped = Some(code(&message));
                break;
            }
        }
    }
    let after = candidate.stakes.get(&bet).copied().unwrap_or(0);
    let mut detail = json!({
        "target": roster::target_id(bet),
        "chip": chip,
        "requested": chips,
        "placed": placed,
        "effective": after - before,
        "warnings": warnings,
    });
    if let (Some(code), Some(fields)) = (stopped, detail.as_object_mut()) {
        fields.insert("stopped".into(), Value::String(code.into()));
    }
    Ok((candidate, detail))
}

/// The crate's double on a copy of `table` (Q32): every target grown as far as its maximum
/// and allowance allow, mains first, one edit. The detail names the targets it held, each
/// with the crate's refusal code of growing it now (`held: [{target, rule}]`), and those
/// held at their maximum as the shell's `capped: [{target, live_limit}]`.
///
/// # Errors
/// The crate's refusal (nothing can grow, or the balance cannot cover it).
pub fn double(table: &Table) -> Result<(Table, Value), Refusal> {
    let mut next = table.clone();
    next.double().map_err(|message| refusal(&message, None))?;
    let held: Vec<(Bet, &'static str)> = table
        .stakes
        .iter()
        .filter(|(bet, stake)| next.stakes.get(bet) == Some(stake))
        .map(|(bet, stake)| {
            let rule = next
                .quote(*bet, *stake)
                .err()
                .map_or("table_rule", |message| code(&message));
            (*bet, rule)
        })
        .collect();
    let detail = json!({
        "held": held
            .iter()
            .map(|(bet, rule)| json!({"target": roster::target_id(*bet), "rule": rule}))
            .collect::<Vec<_>>(),
        "capped": held
            .iter()
            .filter(|(_, rule)| *rule == "target_limit")
            .map(|(bet, _)| json!({"target": roster::target_id(*bet), "live_limit": bet.limits().1}))
            .collect::<Vec<_>>(),
    });
    Ok((next, detail))
}

/// A favourite's book placed on a copy of `table`, targets in roster order (mains first, so
/// side wagers see their allowance), each at its whole stake; all or nothing.
///
/// # Errors
/// An unknown target or the crate's refusal of any placement.
pub fn place_book(table: &Table, book: &PublicBook) -> Result<Table, Refusal> {
    if let Some(id) = book.keys().find(|id| roster::bet(id).is_none()) {
        return Err(unknown_target(id));
    }
    let mut candidate = table.clone();
    for bet in Bet::ALL {
        if let Some(stake) = book.get(roster::target_id(bet)) {
            candidate
                .place(bet, *stake)
                .map_err(|message| refusal(&message, Some(bet)))?;
        }
    }
    Ok(candidate)
}

/// The refusal of a target that is not on the roster.
#[must_use]
pub fn unknown_target(id: &str) -> Refusal {
    Refusal::new("unknown_target", format!("{id} is not on this table"), None)
}
