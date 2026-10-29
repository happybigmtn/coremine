//! The node's miner as `miner_status` shows it: a read-only view of the Coremine worker's
//! status file (spec "Worker status without keys": a timer as the worker's user writes the
//! worker's `status` JSON, version 1, which the Table Server may read and nothing more; on the
//! local ledger it is a stub file in the same format). The Table Server never starts, stops
//! or resumes the worker, so the view carries no control.
use crate::protocol::Refusal;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::Path, time::UNIX_EPOCH};

/// The worker status format this view reads.
pub const STATUS_VERSION: u32 = 1;

/// Coremine's atomic units per COREMINE (the mint's 6 decimals).
pub const COREMINE_ATOMIC: u64 = 1_000_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkerStatus {
    version: u32,
    family: String,
    #[serde(rename = "status")]
    state: String,
    recipient: String,
    current_epoch: Option<Epoch>,
    totals: Totals,
    budget: Budget,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Epoch {
    epoch_number: String,
    pending: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Totals {
    epochs_collected: u64,
    epochs_expired: u64,
    reward_tokens: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Budget {
    budget_left_lamports: String,
    new_epoch_funded: bool,
}

fn unreadable(reason: impl std::fmt::Display) -> Refusal {
    Refusal::new(
        "miner_status_unreadable",
        format!("The miner's status file cannot be read: {reason}"),
        None,
    )
}

/// The node has no status file to read.
#[must_use]
pub fn unavailable() -> Refusal {
    Refusal::new(
        "miner_unavailable",
        "This node publishes no miner status",
        None,
    )
}

/// The view of the status file at `path`: the worker's state, its current mining epoch,
/// the epochs it collected and let expire, what it mined (in Coremine's 10⁻⁶ units), its SOL
/// budget left and when the file was written.
///
/// # Errors
/// The file is missing, unreadable, not version 1 or not in the worker's format.
pub fn read(path: &Path) -> Result<Value, Refusal> {
    let text = std::fs::read_to_string(path).map_err(unreadable)?;
    let updated_at = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|age| age.as_secs());
    let status: WorkerStatus = serde_json::from_str(&text).map_err(unreadable)?;
    if status.version != STATUS_VERSION {
        return Err(unreadable(format!(
            "version {} is not {STATUS_VERSION}",
            status.version
        )));
    }
    let current_epoch = status
        .current_epoch
        .as_ref()
        .map(|epoch| epoch.epoch_number.parse::<u64>().map_err(unreadable))
        .transpose()?;
    if status.totals.reward_tokens.parse::<u128>().is_err() {
        return Err(unreadable("rewardTokens is not an integer"));
    }
    Ok(json!({
        "family": status.family,
        "status": status.state,
        "recipient": status.recipient,
        "current_epoch": current_epoch,
        "epoch_pending": status.current_epoch.as_ref().map(|epoch| epoch.pending),
        "epochs_collected": status.totals.epochs_collected,
        "epochs_expired": status.totals.epochs_expired,
        "mined": {"atomic": status.totals.reward_tokens, "atomic_per_unit": COREMINE_ATOMIC},
        "budget_left_lamports": status.budget.budget_left_lamports,
        "new_epoch_funded": status.budget.new_epoch_funded,
        "updated_at": updated_at,
    }))
}
