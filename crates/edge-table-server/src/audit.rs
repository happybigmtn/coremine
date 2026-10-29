//! What a journey checks a run's exported files against: the economy's own projection of
//! the exported journal (the player's available balance, claimable distributions and EDGE,
//! the typed accounting events, each settlement, and custody with its conservation check),
//! the wallet's exported movements reconciled with the journal's external transfers, and the
//! canonical journal of the exported transcript. `edge-table-server
//! audit --state-dir DIR` prints it as JSON, so the browser journeys assert on the same
//! typed accounting events and the same canonical journal as the Rust tests, computed by
//! the same code.
use crate::{
    backend::local::{WalletEntry, WalletMove},
    transcript::{self, canonical_journal},
};
use craps_terminal::economy::{
    journal::{
        events::{EconomicEvent, Envelope, TransferSource},
        ledger::Genesis,
        ledger::LedgerState,
        store::read_log,
        Journal,
    },
    quote::policy::Profile,
    units::AtomicPerChip,
};
use serde_json::{json, Value};
use std::{fmt, path::Path};

/// Why a state directory could not be audited.
#[derive(Debug)]
pub struct AuditError(String);

impl fmt::Display for AuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AuditError {}

/// The audit of the run whose files are in `dir`: `{available, claimable, edge, custody,
/// wallet, journal, settlements, canonical_journal}`. `available`, `claimable` and `edge` are
/// the development player's in the journal's own projection; `custody` is custody's buckets
/// with `conserved`, ECONOMY invariant 1 (external in − out = the buckets); `wallet` is the
/// exported wallet's balance with `reconciled` (its deposits and withdrawals are the journal's
/// external transfers one for one, and its balance is mined − deposited + withdrawn);
/// `journal` lists each envelope's sequence and typed kind; `settlements` each settled
/// book's gross, paid and queued amounts.
///
/// # Errors
/// A missing or malformed transcript or journal, or a journal with no player account.
pub fn audit(dir: &Path) -> Result<Value, AuditError> {
    let envelopes = read_log(&dir.join("journal.jsonl"))
        .map_err(|error| AuditError(format!("journal.jsonl: {error}")))?;
    let text = std::fs::read_to_string(dir.join("transcript.jsonl"))
        .map_err(|error| AuditError(format!("transcript.jsonl: {error}")))?;
    let (_, records) = transcript::parse(&text).map_err(|error| AuditError(error.to_string()))?;
    let genesis = Genesis::recorded(&envelopes, Profile::Testnet, AtomicPerChip::CENTS)
        .ok_or_else(|| AuditError("the journal's genesis policy is no known version".into()))?;
    let journal = Journal::replay(genesis, &envelopes);
    let player = envelopes
        .iter()
        .find_map(|envelope| match &envelope.event {
            EconomicEvent::Deposited(transfer) => Some(transfer.account),
            _ => None,
        })
        .ok_or_else(|| AuditError("the journal opened no player account".into()))?;
    let available = journal
        .state()
        .accounts
        .get(&player)
        .map(|account| account.available.0)
        .ok_or_else(|| AuditError("the player account is not in the projection".into()))?;
    let edge = journal
        .edge(player)
        .map_err(|error| AuditError(format!("edge: {error}")))?;
    let wallet = wallet(dir, &envelopes, player)?;
    Ok(json!({
        "available": available,
        "claimable": edge.claimable.0,
        "edge": {"earned": edge.earned.0, "eligible": edge.eligible.0},
        "custody": custody(journal.state()),
        "wallet": wallet,
        "journal": envelopes.iter().map(entry).collect::<Vec<_>>(),
        "settlements": envelopes
            .iter()
            .filter_map(|envelope| match &envelope.event {
                EconomicEvent::Settled(settled) => Some(json!({
                    "gross": settled.gross.0,
                    "paid_now": settled.paid_now.0,
                    "queued": settled.queued.0,
                })),
                _ => None,
            })
            .collect::<Vec<_>>(),
        "canonical_journal": canonical_journal(&records),
    }))
}

/// Custody's buckets and invariant 1.
fn custody(state: &LedgerState) -> Value {
    let c = state.custody;
    let available: i64 = state.accounts.values().map(|a| a.available.0).sum();
    let locked: i64 = state.accounts.values().map(|a| a.locked.0).sum();
    let buckets = available
        + locked
        + c.house_cash.0
        + c.queue_fund.0
        + c.treasury.0
        + c.distribution_credits.0;
    json!({
        "external_in": c.external_in.0,
        "external_out": c.external_out.0,
        "available": available,
        "locked": locked,
        "house_cash": c.house_cash.0,
        "queue_fund": c.queue_fund.0,
        "treasury": c.treasury.0,
        "distribution_credits": c.distribution_credits.0,
        "conserved": c.external_in.0 - c.external_out.0 == buckets,
    })
}

/// The exported wallet reconciled with the journal's external transfers of `player`.
fn wallet(
    dir: &Path,
    envelopes: &[Envelope],
    player: craps_terminal::economy::units::AccountId,
) -> Result<Value, AuditError> {
    let text = std::fs::read_to_string(dir.join("wallet.jsonl"))
        .map_err(|error| AuditError(format!("wallet.jsonl: {error}")))?;
    let movements: Vec<WalletEntry> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()
        .map_err(|error| AuditError(format!("wallet.jsonl: {error}")))?;
    let of = |kind: WalletMove| -> Vec<i64> {
        movements
            .iter()
            .filter(|movement| movement.kind == kind)
            .map(|movement| movement.amount)
            .collect()
    };
    let external = |deposits: bool| -> Vec<i64> {
        envelopes
            .iter()
            .filter_map(|envelope| match &envelope.event {
                EconomicEvent::Deposited(t)
                    if deposits && t.account == player && t.source == TransferSource::External =>
                {
                    Some(t.amount.0)
                }
                EconomicEvent::Withdrawn(t)
                    if !deposits && t.account == player && t.source == TransferSource::External =>
                {
                    Some(t.amount.0)
                }
                _ => None,
            })
            .collect()
    };
    let (mined, deposited, withdrawn) = (
        of(WalletMove::Mined).iter().sum::<i64>(),
        of(WalletMove::Deposit),
        of(WalletMove::Withdrawal),
    );
    let balance = movements.last().map_or(0, |movement| movement.balance);
    let arithmetic =
        balance == mined - deposited.iter().sum::<i64>() + withdrawn.iter().sum::<i64>();
    Ok(json!({
        "balance": balance,
        "mined": mined,
        "deposited": deposited.iter().sum::<i64>(),
        "withdrawn": withdrawn.iter().sum::<i64>(),
        "reconciled": arithmetic && deposited == external(true) && withdrawn == external(false),
    }))
}

fn entry(envelope: &Envelope) -> Value {
    json!({"seq": envelope.seq.0, "kind": envelope.event.kind()})
}
