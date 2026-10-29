//! The run record (`run-record.json` in the run directory): which worker package a run was
//! started from, so that every later command of the same run (`status`, `stop`, `resume`)
//! goes to that package whatever the profile selects now, and from whichever controller
//! process. It is re-read for every command and never cached.
//!
//! A record is `active` from the moment a `start` or `resume` is about to launch until the
//! worker itself reports `stopped` (its own exit document, or a `stop`); only then may a
//! `start` bind the run directory to another layout. A run directory with no record but with
//! a `last-start.json` or `worker.log` was used by a controller from before records existed,
//! which only knew the legacy layout.
use super::{worker, MineProfile, MineSourceLayout};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Mutex,
};

pub(super) const RECORD: &str = "run-record.json";
const RECORD_TEMPORARY: &str = "run-record.json.new";
const MAX_RECORD_BYTES: u64 = 64 * 1024;

/// Serializes this process's read-modify-write of records. Another controller process can
/// still race; the worker's own state-root lock is the backstop for that.
static WRITING: Mutex<()> = Mutex::new(());

/// Where a run's commands go: the worker package and the exact command inputs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Binding {
    pub layout: MineSourceLayout,
    pub checkout: PathBuf,
    pub node: Option<PathBuf>,
    pub config: PathBuf,
}

impl Binding {
    pub(super) fn of(profile: &MineProfile) -> Self {
        Self {
            layout: profile.layout,
            checkout: profile.checkout.clone(),
            node: profile.node.clone(),
            config: profile.config.clone(),
        }
    }

    pub(super) fn directory(&self, pin: &worker::Pin) -> PathBuf {
        worker::worker_directory(
            pin,
            &self.checkout,
            self.layout == MineSourceLayout::EdgeMonorepo,
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RunState {
    /// A worker of this run may be running.
    Active,
    /// The worker reported itself stopped; nothing of this run runs.
    Stopped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Record {
    pub binding: Binding,
    pub state: RunState,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RecordFile {
    version: u32,
    layout: String,
    checkout: PathBuf,
    worker_directory: PathBuf,
    node: Option<PathBuf>,
    config: PathBuf,
    state: String,
}

/// The run directory's record: `Ok(None)` when there is none, `Err` with a stable reason when
/// one exists but cannot be trusted to name the run's package.
pub(super) fn read(
    run_directory: &Path,
    pin: &worker::Pin,
) -> Result<Option<Record>, &'static str> {
    match bytes(run_directory) {
        Ok(None) => Ok(None),
        Ok(Some(bytes)) => parse(&bytes, pin).map(Some).ok_or("run_record_invalid"),
        Err(_) => Err("run_record_invalid"),
    }
}

fn parse(bytes: &[u8], pin: &worker::Pin) -> Option<Record> {
    let file: RecordFile = serde_json::from_slice(bytes).ok()?;
    if file.version != 1 {
        return None;
    }
    let layout = MineSourceLayout::from_word(&file.layout)?;
    let state = match file.state.as_str() {
        "active" => RunState::Active,
        "stopped" => RunState::Stopped,
        _ => return None,
    };
    let binding = Binding {
        layout,
        checkout: file.checkout,
        node: file.node,
        config: file.config,
    };
    // The package directory is stored for a reader's sake; it must be the one derived.
    (binding.directory(pin) == file.worker_directory).then_some(Record { binding, state })
}

/// The record's bytes, if there is a record. Anything but a small regular file is an error.
pub(super) fn bytes(run_directory: &Path) -> io::Result<Option<Vec<u8>>> {
    let path = run_directory.join(RECORD);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() || metadata.len() > MAX_RECORD_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    OpenOptions::new()
        .read(true)
        .custom_flags(0o400_000) // O_NOFOLLOW
        .open(&path)?
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

fn encode(record: &Record, pin: &worker::Pin) -> Vec<u8> {
    let file = RecordFile {
        version: 1,
        layout: record.binding.layout.word().to_owned(),
        checkout: record.binding.checkout.clone(),
        worker_directory: record.binding.directory(pin),
        node: record.binding.node.clone(),
        config: record.binding.config.clone(),
        state: match record.state {
            RunState::Active => "active",
            RunState::Stopped => "stopped",
        }
        .to_owned(),
    };
    let mut bytes = serde_json::to_vec_pretty(&file).expect("a run record serializes");
    bytes.push(b'\n');
    bytes
}

/// Replaces the record whole (a private temporary file, then a rename).
fn put(run_directory: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(run_directory)?;
    let temporary = run_directory.join(RECORD_TEMPORARY);
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(temporary, run_directory.join(RECORD))
}

/// Whether a controller from before run records used this run directory.
pub(super) fn unrecorded_evidence(run_directory: &Path) -> bool {
    ["last-start.json", "worker.log"]
        .iter()
        .any(|name| fs::symlink_metadata(run_directory.join(name)).is_ok())
}

/// What a launch replaced, so a launch that never took the run can put it back.
pub(super) struct Launch {
    previous: Option<Vec<u8>>,
    /// The run directory held an unrecorded earlier run when the launch began.
    unrecorded: bool,
    written: Vec<u8>,
    binding: Binding,
}

/// Binds the run directory to `binding` as an active run, before the worker is spawned: a
/// controller that dies after the spawn still leaves the record naming the right package.
pub(super) fn begin(
    run_directory: &Path,
    binding: &Binding,
    pin: &worker::Pin,
) -> io::Result<Launch> {
    let _guard = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous = bytes(run_directory)?;
    let unrecorded = previous.is_none() && unrecorded_evidence(run_directory);
    let written = encode(
        &Record {
            binding: binding.clone(),
            state: RunState::Active,
        },
        pin,
    );
    put(run_directory, &written)?;
    Ok(Launch {
        previous,
        unrecorded,
        written,
        binding: binding.clone(),
    })
}

/// The launch never took the run (it could not be spawned, or the worker refused before
/// starting): the record goes back to what it was. With no earlier record it names this
/// launch's package, `active` if an unrecorded earlier run may still hold the state root,
/// else `stopped`. Nothing changes if another launch has rewritten the record since.
pub(super) fn abandon(run_directory: &Path, launch: &Launch, pin: &worker::Pin) {
    let _guard = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if bytes(run_directory).ok().flatten().as_deref() != Some(launch.written.as_slice()) {
        return;
    }
    let restored = launch.previous.clone().unwrap_or_else(|| {
        encode(
            &Record {
                binding: launch.binding.clone(),
                state: if launch.unrecorded {
                    RunState::Active
                } else {
                    RunState::Stopped
                },
            },
            pin,
        )
    });
    let _ = put(run_directory, &restored);
}

/// The worker of the run bound to `binding` reported itself stopped. A record for another
/// package is left alone; with no record, one is written only over an unrecorded earlier
/// run, which this stop has just adopted into the legacy layout it ran under.
pub(super) fn stopped(run_directory: &Path, binding: &Binding, pin: &worker::Pin) {
    let _guard = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let applies = match bytes(run_directory) {
        Ok(Some(bytes)) => parse(&bytes, pin).is_some_and(|record| record.binding == *binding),
        Ok(None) => {
            binding.layout == MineSourceLayout::LegacyCheckout && unrecorded_evidence(run_directory)
        }
        Err(_) => false,
    };
    if applies {
        let _ = put(
            run_directory,
            &encode(
                &Record {
                    binding: binding.clone(),
                    state: RunState::Stopped,
                },
                pin,
            ),
        );
    }
}
