//! Coremine's worker as EDGE pins it (`onchain/coremine/pin.json`): its command, run in the
//! pinned checkout, and the one JSON status document (`NativeWorkerStatusV1`) it prints.
use serde::Deserialize;
use serde_json::Value;
use std::{path::Path, process::Command, process::Stdio};

/// The pin record's worker entry, embedded at build time so the view runs the pinned command.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pin {
    pub tag: String,
    pub commit: String,
    pub worker: PinnedWorker,
    pub idls: PinnedIdls,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct PinnedIdls {
    mining: PinnedIdl,
    gate: PinnedIdl,
}

#[derive(Clone, Debug, Deserialize)]
struct PinnedIdl {
    sha256: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PinnedWorker {
    pub directory: String,
    pub command: Vec<String>,
    pub actions: Vec<String>,
    pub config_flag: String,
}

pub(super) fn pin() -> Pin {
    // The record is checked in and checked by `onchain/scripts/check-coremine-pin`.
    serde_json::from_str(include_str!("../../onchain/coremine/pin.json"))
        .expect("onchain/coremine/pin.json is a valid pin record")
}

// Linux O_PATH permits inspecting an object without opening a FIFO or device driver.
// /proc/self/fd anchors each lookup to its already-open parent, not a mutable pathname.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn bounded_source_bytes(path: &Path) -> Result<Vec<u8>, &'static str> {
    use std::{fs::OpenOptions, io::Read, os::fd::AsRawFd, os::unix::fs::OpenOptionsExt};
    const O_PATH: i32 = 0o10000000;
    const O_NOFOLLOW: i32 = 0o400000;
    const O_DIRECTORY: i32 = 0o200000;
    const O_NONBLOCK: i32 = 0o4000;
    const MAX_SOURCE_BYTES: u64 = 1024 * 1024;
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|_| "source_unverified")?
            .join(path)
    };
    let components: Vec<_> = absolute.components().collect();
    if !matches!(components.first(), Some(std::path::Component::RootDir)) || components.len() < 2 {
        return Err("source_unverified");
    }
    let mut current = OpenOptions::new()
        .read(true)
        .custom_flags(O_PATH | O_DIRECTORY | O_NOFOLLOW)
        .open("/")
        .map_err(|_| "source_unverified")?;
    for (i, component) in components[1..].iter().enumerate() {
        let std::path::Component::Normal(name) = component else {
            return Err("source_unverified");
        };
        let final_component = i + 1 == components.len() - 1;
        let base = format!("/proc/self/fd/{}", current.as_raw_fd());
        let flags = O_PATH | O_NOFOLLOW | if final_component { 0 } else { O_DIRECTORY };
        current = OpenOptions::new()
            .read(true)
            .custom_flags(flags)
            .open(Path::new(&base).join(name))
            .map_err(|_| "source_unverified")?;
    }
    let metadata = current.metadata().map_err(|_| "source_unverified")?;
    if !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES {
        return Err("source_unverified");
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK)
        .open(format!("/proc/self/fd/{}", current.as_raw_fd()))
        .map_err(|_| "source_unverified")?;
    let opened = file.metadata().map_err(|_| "source_unverified")?;
    if !opened.is_file() || opened.len() > MAX_SOURCE_BYTES {
        return Err("source_unverified");
    }
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "source_unverified")?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err("source_unverified");
    }
    Ok(bytes)
}

// Fail closed elsewhere: these numeric flags are Linux x86-64 ABI values.
#[cfg(any(test, not(all(target_os = "linux", target_arch = "x86_64"))))]
fn unsupported_source_bytes(_path: &Path) -> Result<Vec<u8>, &'static str> {
    Err("source_unverified")
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn bounded_source_bytes(path: &Path) -> Result<Vec<u8>, &'static str> {
    unsupported_source_bytes(path)
}

// This diagnostic only compares selected source bytes. It cannot establish executable trust.
pub(super) fn locate_source(
    pin: &Pin,
    checkout: &Path,
    monorepo: bool,
) -> Result<std::path::PathBuf, &'static str> {
    locate_source_with_reader(pin, checkout, monorepo, bounded_source_bytes)
}

fn locate_source_with_reader(
    pin: &Pin,
    checkout: &Path,
    monorepo: bool,
    read_source: fn(&Path) -> Result<Vec<u8>, &'static str>,
) -> Result<std::path::PathBuf, &'static str> {
    use sha2::{Digest, Sha256};
    #[derive(Deserialize)]
    struct Manifest {
        commit: String,
        imported_unchanged: Vec<Record>,
    }
    #[derive(Deserialize)]
    struct Record {
        path: String,
        sha256: String,
    }
    let manifest: Manifest = serde_json::from_str(include_str!(
        "../../components/coremine/solana-r2/UPSTREAM-MANIFEST.json"
    ))
    .map_err(|_| "source_manifest_invalid")?;
    if pin.tag != "solana-devnet-r2"
        || pin.commit != manifest.commit
        || pin.worker.directory != "solana"
        || pin.worker.config_flag != "--config"
        || pin.worker.command != ["node", "--import", "tsx", "client/worker.ts"]
        || pin.worker.actions != ["start", "resume", "status", "stop"]
    {
        return Err("source_pin_mismatch");
    }
    let mut paths = std::collections::HashSet::new();
    if manifest.imported_unchanged.len() != 22
        || manifest.imported_unchanged.iter().any(|record| {
            let Some(relative) = record.path.strip_prefix("solana/") else {
                return true;
            };
            relative
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
                || !paths.insert(record.path.as_str())
        })
        || [
            "solana/client/worker.ts",
            "solana/idl/coremine.json",
            "solana/idl/token-gate.json",
        ]
        .iter()
        .any(|required| !paths.contains(required))
    {
        return Err("source_manifest_invalid");
    }
    let directory = worker_directory(pin, checkout, monorepo);
    for record in &manifest.imported_unchanged {
        let relative = record
            .path
            .strip_prefix("solana/")
            .ok_or("source_manifest_invalid")?;
        let path = Path::new(relative);
        if !path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err("source_manifest_invalid");
        }
        let bytes = read_source(&directory.join(path))?;
        let digest = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        if digest != record.sha256 {
            return Err("source_unverified");
        }
        if relative == "idl/coremine.json" && record.sha256 != pin.idls.mining.sha256
            || relative == "idl/token-gate.json" && record.sha256 != pin.idls.gate.sha256
        {
            return Err("source_pin_mismatch");
        }
    }
    Ok(directory)
}

#[cfg(test)]
mod source_tests {
    use super::*;

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn injected_unsupported_reader_refuses_both_layouts() {
        let fixture = super::super::locator_tests::Fixture::new();
        fixture.legacy();
        for monorepo in [false, true] {
            let root = if monorepo {
                Path::new(env!("CARGO_MANIFEST_DIR"))
            } else {
                fixture.0.as_path()
            };
            let expected = if monorepo {
                root.join("components/coremine/solana-r2")
            } else {
                root.join("solana")
            };
            assert_eq!(
                locate_source_with_reader(&pin(), root, monorepo, bounded_source_bytes),
                Ok(expected),
                "supported reader must accept layout monorepo={monorepo}"
            );
            assert_eq!(
                locate_source_with_reader(&pin(), root, monorepo, unsupported_source_bytes),
                Err("source_unverified"),
                "layout monorepo={monorepo}"
            );
        }
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn pinned_idl_digests_are_required() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut changed = pin();
        changed.idls.mining.sha256 = "wrong".into();
        assert_eq!(
            locate_source(&changed, root, true).unwrap_err(),
            "source_pin_mismatch"
        );
        let mut changed = pin();
        changed.idls.gate.sha256 = "wrong".into();
        assert_eq!(
            locate_source(&changed, root, true).unwrap_err(),
            "source_pin_mismatch"
        );
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn monorepo_r2_source_is_located() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            locate_source(&pin(), root, true).unwrap(),
            root.join("components/coremine/solana-r2")
        );
    }
}

/// The worker's own state words (`NativeWorkerStatusV1.status`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerState {
    Refused,
    Failed,
    Stopped,
    Paused,
    Running,
}

impl WorkerState {
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Paused => "paused",
            Self::Running => "running",
        }
    }
}

/// What one worker command reported, read from its JSON document. Amounts stay in the
/// units the worker writes them in: reward tokens in the mint's atomic units, SOL in lamports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerReport {
    pub state: WorkerState,
    pub reason: Option<String>,
    pub detail: Option<String>,
    pub exit_code: Option<i32>,
    pub recipient: Option<String>,
    pub payer: Option<String>,
    /// The newest open journey's epoch number.
    pub current_epoch: Option<String>,
    pub epochs_collected: Option<u64>,
    pub epochs_expired: Option<u64>,
    pub reward_tokens: Option<u128>,
    pub budget_left_lamports: Option<u128>,
    pub new_epoch_funded: Option<bool>,
}

impl WorkerReport {
    /// A failure the view observed itself, in the worker's own shape.
    pub(super) fn local(reason: &str, detail: impl Into<String>) -> Self {
        Self {
            state: WorkerState::Failed,
            reason: Some(reason.to_owned()),
            detail: Some(detail.into()),
            exit_code: None,
            recipient: None,
            payer: None,
            current_epoch: None,
            epochs_collected: None,
            epochs_expired: None,
            reward_tokens: None,
            budget_left_lamports: None,
            new_epoch_funded: None,
        }
    }

    /// Reads a command's stdout: exactly one JSON status document of version 1.
    pub(super) fn parse(stdout: &str, exit_code: Option<i32>) -> Self {
        let invalid = || {
            Self::local(
                "worker_output_invalid",
                "the worker did not print one JSON status document",
            )
        };
        let text = stdout.trim();
        if text.is_empty() || text.contains('\n') {
            return invalid();
        }
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return invalid();
        };
        if value["version"].as_u64() != Some(1) {
            return invalid();
        }
        let state = match value["status"].as_str() {
            Some("refused") => WorkerState::Refused,
            Some("failed") => WorkerState::Failed,
            Some("stopped") => WorkerState::Stopped,
            Some("paused") => WorkerState::Paused,
            Some("running") => WorkerState::Running,
            _ => return invalid(),
        };
        let string = |value: &Value| value.as_str().map(str::to_owned);
        let decimal = |value: &Value| value.as_str().and_then(|text| text.parse::<u128>().ok());
        let totals = &value["totals"];
        Self {
            state,
            reason: string(&value["reason"]),
            detail: string(&value["detail"]),
            exit_code,
            recipient: string(&value["recipient"]),
            payer: string(&value["payer"]),
            current_epoch: string(&value["currentEpoch"]["epochNumber"])
                .or_else(|| string(&value["epochNumber"])),
            epochs_collected: totals["epochsCollected"].as_u64(),
            epochs_expired: totals["epochsExpired"].as_u64(),
            reward_tokens: decimal(&totals["rewardTokens"]),
            budget_left_lamports: decimal(&value["budget"]["budgetLeftLamports"]),
            new_epoch_funded: value["budget"]["newEpochFunded"].as_bool(),
        }
    }

    /// Replaces every RPC URL in `urls`, and each URL's path, query and query values on their
    /// own, in the worker's words: a URL can carry a provider key, and a worker detail can
    /// quote one.
    pub(super) fn redact(mut self, urls: &[String]) -> Self {
        let mut secrets: Vec<&str> = Vec::new();
        for url in urls {
            secrets.push(url);
            let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
            if let Some(at) = rest.find(['/', '?']) {
                secrets.push(&rest[at..]);
            }
            if let Some((_, query)) = rest.split_once('?') {
                secrets.push(query);
                secrets.extend(
                    query
                        .split('&')
                        .filter_map(|pair| pair.split_once('=').map(|(_, value)| value)),
                );
            }
        }
        secrets.retain(|secret| secret.len() > 3);
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        for text in [&mut self.reason, &mut self.detail].into_iter().flatten() {
            for secret in &secrets {
                *text = text.replace(secret, "<rpc>");
            }
        }
        self
    }
}

/// The worker package inside `checkout`: the pinned `solana` directory of an upstream
/// checkout, or the r2 package of an EDGE monorepo checkout.
pub(super) fn worker_directory(pin: &Pin, checkout: &Path, monorepo: bool) -> std::path::PathBuf {
    if monorepo {
        checkout.join("components/coremine/solana-r2")
    } else {
        checkout.join(&pin.worker.directory)
    }
}

/// The pinned worker command for `action`, as `pin.json` records it, run in `directory` (the
/// run's worker package) with no input. `node` replaces the command's first word when given.
pub(super) fn command(
    pin: &Pin,
    node: Option<&Path>,
    directory: &Path,
    config: &Path,
    action: &str,
) -> Command {
    let program = node.map_or_else(
        || pin.worker.command[0].clone().into(),
        std::path::Path::to_path_buf,
    );
    let mut command = Command::new(program);
    command
        .args(&pin.worker.command[1..])
        .arg(action)
        .arg(&pin.worker.config_flag)
        .arg(config)
        .current_dir(directory)
        .stdin(Stdio::null());
    command
}
