//! The run record (`run-record.json` in the run directory): which worker package a run was
//! started from, so that every later command of the same run (`status`, `stop`, `resume`)
//! goes to that package whatever the profile selects now, and from whichever controller
//! process. It is re-read for every command and never cached.
//!
//! A record is `active` from the moment a `start` or `resume` is about to launch until a
//! worker of that very launch reports `stopped` (its own exit document, or a `stop` routed to
//! it); only then may a `start` bind the run directory to another layout. A run directory with
//! no record but with a `last-start.json` or `worker.log` was used by a controller from before
//! records existed, which only knew the legacy layout.
//!
//! Ownership across controller processes:
//!
//! - Every read-decide-write of a record happens under exclusive `flock`s, taken in a fixed
//!   order: the run directory's `run-record.lock`, then the config's anchor lock. A launch
//!   holds them from routing until its worker is spawned, so no other controller can route
//!   between this one's decision and its record. A lock not obtained within [`LOCK_WAIT`] is
//!   the stable refusal `run_busy`, and nothing is written. The kernel drops the locks of a
//!   controller that dies.
//! - Each launch has a unique id, kept in the record, and its own stdout document
//!   (`launch-<id>.json`). A completion (the launch's exit, or a `stop`) changes the record
//!   only while it is still byte for byte the record that completion was routed from, so the
//!   late exit of an older worker never settles a newer run.
//! - A record is replaced by writing a unique temporary file (`O_EXCL`), syncing it,
//!   renaming it over the record and syncing the directory. Temporaries left by a controller
//!   that died mid-write are removed under the lock; a reader sees the old or the new record.
//! - Only a launch whose worker could not be spawned at all puts the earlier record back.
//!   Anything the worker itself prints, `refused` included, may follow a durable effect on its
//!   state root, so the launch's binding stays active until a `stop` routed to it settles it.
//! - The config's anchor (`<config>.mine-anchor`, beside the worker config) names the run
//!   directory of the config's last launch. A profile whose run directory has since changed
//!   is refused every command (`run_moved`) while the anchored run is active, rather than
//!   routed to a package that run does not use.
//!
//! A controller that dies after binding but before spawning leaves an `active` record with no
//! worker; a `stop` routed to it finds nothing running and settles it.
use super::{worker, MineProfile, MineSourceLayout};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(super) const RECORD: &str = "run-record.json";
const RECORD_LOCK: &str = "run-record.lock";
const ANCHOR_SUFFIX: &str = ".mine-anchor";
const MAX_RECORD_BYTES: u64 = 64 * 1024;
const O_NOFOLLOW: i32 = 0o400_000;

/// How long a controller waits for another to finish with a run before refusing `run_busy`.
pub(super) const LOCK_WAIT: Duration = Duration::from_secs(5);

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
    /// A worker of this run may be running, or may have left effects not yet settled.
    Active,
    /// A worker of this launch reported itself stopped; nothing of this run runs.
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
    /// The launch that wrote the record; absent in records of earlier controllers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    launch: Option<String>,
}

/// The config's anchor: the run directory its last launch was recorded in.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AnchorFile {
    version: u32,
    config: PathBuf,
    run_directory: PathBuf,
    launch: String,
}

/// A record as read: what it says and its exact bytes, which a completion compares against.
#[derive(Clone, Debug)]
pub(super) struct Found {
    pub record: Record,
    pub bytes: Vec<u8>,
}

/// The run directory's record: `Ok(None)` when there is none, `Err` with a stable reason when
/// one exists but cannot be trusted to name the run's package.
pub(super) fn read(run_directory: &Path, pin: &worker::Pin) -> Result<Option<Found>, &'static str> {
    match bytes(&run_directory.join(RECORD)) {
        Ok(None) => Ok(None),
        Ok(Some(bytes)) => parse(&bytes, pin)
            .map(|record| Some(Found { record, bytes }))
            .ok_or("run_record_invalid"),
        Err(_) => Err("run_record_invalid"),
    }
}

fn parse(bytes: &[u8], pin: &worker::Pin) -> Option<Record> {
    let file: RecordFile = serde_json::from_slice(bytes).ok()?;
    if file.version != 1 || file.launch.as_deref().is_some_and(|id| !valid_id(id)) {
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

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A small regular file's bytes, if it exists; a symlink, directory or oversized file is an
/// error.
fn bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let metadata = match fs::symlink_metadata(path) {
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
        .custom_flags(O_NOFOLLOW)
        .open(path)?
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(bytes))
}

fn encode(record: &Record, launch: Option<&str>, pin: &worker::Pin) -> Vec<u8> {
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
        launch: launch.map(str::to_owned),
    };
    let mut bytes = serde_json::to_vec_pretty(&file).expect("a run record serializes");
    bytes.push(b'\n');
    bytes
}

/// A fresh launch id: unique across controllers, hexadecimal.
fn launch_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    format!(
        "{:08x}{:024x}{:016x}",
        std::process::id(),
        nanos,
        rand::random::<u64>()
    )
}

/// The anchor file and its lock beside `config`.
fn anchor_paths(config: &Path) -> Option<(PathBuf, PathBuf)> {
    let name = config.file_name()?.to_str()?;
    let directory = config.parent()?;
    Some((
        directory.join(format!("{name}{ANCHOR_SUFFIX}")),
        directory.join(format!("{name}{ANCHOR_SUFFIX}.lock")),
    ))
}

/// Replaces `path` whole: a unique private temporary file beside it, synced, renamed over it,
/// and the directory synced.
fn put(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let temporary = directory.join(format!(".{name}.{}.tmp", launch_id()));
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(O_NOFOLLOW)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written?;
    File::open(directory)?.sync_all()
}

/// Removes temporaries of `name` that a controller left when it died mid-write. Only called
/// under the lock that every writer of `name` holds.
fn sweep(directory: &Path, name: &str) {
    let prefix = format!(".{name}.");
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(file) = file.to_str() else { continue };
        if file.starts_with(&prefix)
            && file.ends_with(".tmp")
            && entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Whether a controller from before run records used this run directory.
pub(super) fn unrecorded_evidence(run_directory: &Path) -> bool {
    ["last-start.json", "worker.log"]
        .iter()
        .any(|name| fs::symlink_metadata(run_directory.join(name)).is_ok())
}

/// What a guard must hold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mode {
    /// Routing `status` or `stop`: each lock is taken where its directory exists.
    Read,
    /// Changing a record: the run directory must exist and be locked.
    Write,
    /// Binding a launch: creates the run directory and requires both locks.
    Launch,
}

/// Exclusive hold on a run directory's record and its config's anchor, for one decision.
pub(super) struct Guard {
    run_directory: PathBuf,
    config: PathBuf,
    anchored: bool,
    _locks: Vec<File>,
}

fn lock_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(O_NOFOLLOW)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

fn acquire(file: &File, deadline: Instant) -> Result<(), &'static str> {
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => return Err("run_busy"),
            Err(TryLockError::Error(_)) => return Err("run_lock_unavailable"),
        }
    }
}

/// Takes the run directory's lock, then the config's anchor lock, waiting at most
/// [`LOCK_WAIT`] for another controller.
pub(super) fn lock(run_directory: &Path, config: &Path, mode: Mode) -> Result<Guard, &'static str> {
    let deadline = Instant::now() + LOCK_WAIT;
    let mut locks = Vec::new();
    if mode == Mode::Launch {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(run_directory)
            .map_err(|_| "run_lock_unavailable")?;
    }
    match (
        run_directory
            .is_dir()
            .then(|| lock_file(&run_directory.join(RECORD_LOCK))),
        mode,
    ) {
        (Some(Ok(file)), _) => {
            acquire(&file, deadline)?;
            locks.push(file);
        }
        // A read routes by a record replaced only whole, so it can do without the lock of a
        // run directory it cannot write (where no launch could have written either).
        (_, Mode::Read) => {}
        _ => return Err("run_lock_unavailable"),
    }
    let mut anchored = false;
    if let Some((_, path)) = anchor_paths(config) {
        let exists = path.parent().is_some_and(Path::is_dir);
        match (exists.then(|| lock_file(&path)), mode) {
            (Some(Ok(file)), _) => {
                acquire(&file, deadline)?;
                locks.push(file);
                anchored = true;
            }
            (_, Mode::Launch) => return Err("run_anchor_unwritable"),
            // Reading, or settling a record: an unwritable config directory has no anchor
            // a launch could have written, so there is nothing to serialize with.
            _ => {}
        }
    } else if mode == Mode::Launch {
        return Err("run_anchor_unwritable");
    }
    Ok(Guard {
        run_directory: run_directory.to_path_buf(),
        config: config.to_path_buf(),
        anchored,
        _locks: locks,
    })
}

/// Where the config's last launch was recorded, when that is not this guard's run directory
/// and the run there is still active for this config: `Err` with a stable reason and the
/// other directory. An unreadable anchor, or an unreadable record where it points, cannot
/// rule an active run out.
pub(super) fn moved(guard: &Guard, pin: &worker::Pin) -> Result<(), (&'static str, PathBuf)> {
    let Some((path, _)) = anchor_paths(&guard.config) else {
        return Ok(());
    };
    let anchor = match bytes(&path) {
        Ok(None) => return Ok(()),
        Ok(Some(bytes)) => serde_json::from_slice::<AnchorFile>(&bytes)
            .ok()
            .filter(|anchor| {
                anchor.version == 1 && anchor.config == guard.config && valid_id(&anchor.launch)
            }),
        Err(_) => None,
    };
    let Some(anchor) = anchor else {
        return Err(("run_anchor_invalid", path));
    };
    if same_directory(&anchor.run_directory, &guard.run_directory) {
        return Ok(());
    }
    match read(&anchor.run_directory, pin) {
        // Every launch leaves a record where it anchors; one gone was removed by hand, and
        // what ran there cannot be told.
        Ok(None) => Err(("run_owner_ambiguous", anchor.run_directory)),
        Ok(Some(found))
            if found.record.state == RunState::Stopped
                || found.record.binding.config != guard.config =>
        {
            Ok(())
        }
        Ok(Some(_)) => Err(("run_moved", anchor.run_directory)),
        Err(_) => Err(("run_owner_ambiguous", anchor.run_directory)),
    }
}

fn same_directory(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (fs::canonicalize(a), fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// What a launch replaced, so a launch whose worker was never spawned can put it back.
pub(super) struct Launch {
    pub id: String,
    previous: Option<Vec<u8>>,
    /// The run directory held an unrecorded earlier run when the launch began.
    unrecorded: bool,
    /// The record this launch wrote; its completion applies only while it is still there.
    pub written: Vec<u8>,
    binding: Binding,
}

/// Binds the run directory to `binding` as an active run of a new launch, and anchors the
/// config to the run directory, before the worker is spawned: a controller that dies after
/// the spawn still leaves the record naming the right package.
pub(super) fn begin(guard: &Guard, binding: &Binding, pin: &worker::Pin) -> io::Result<Launch> {
    let run_directory = &guard.run_directory;
    if !guard.anchored {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    sweep(run_directory, RECORD);
    let previous = bytes(&run_directory.join(RECORD))?;
    let unrecorded = previous.is_none() && unrecorded_evidence(run_directory);
    let id = launch_id();
    let written = encode(
        &Record {
            binding: binding.clone(),
            state: RunState::Active,
        },
        Some(&id),
        pin,
    );
    put(&run_directory.join(RECORD), &written)?;
    let (anchor, _) = anchor_paths(&guard.config).ok_or(io::ErrorKind::InvalidInput)?;
    if let Some(name) = anchor.file_name().and_then(|name| name.to_str()) {
        if let Some(directory) = anchor.parent() {
            sweep(directory, name);
        }
    }
    let mut anchored = serde_json::to_vec_pretty(&AnchorFile {
        version: 1,
        config: guard.config.clone(),
        run_directory: run_directory.clone(),
        launch: id.clone(),
    })
    .expect("an anchor serializes");
    anchored.push(b'\n');
    if let Err(error) = put(&anchor, &anchored) {
        // Without the anchor the run would be lost to a changed run directory: refuse it.
        let _ = put(
            &run_directory.join(RECORD),
            &previous.clone().unwrap_or_else(|| {
                encode(
                    &Record {
                        binding: binding.clone(),
                        state: if unrecorded {
                            RunState::Active
                        } else {
                            RunState::Stopped
                        },
                    },
                    None,
                    pin,
                )
            }),
        );
        return Err(error);
    }
    Ok(Launch {
        id,
        previous,
        unrecorded,
        written,
        binding: binding.clone(),
    })
}

/// The launch's worker could not be spawned, so it had no effect: the record goes back to
/// what it was. With no earlier record it names this launch's package, `active` if an
/// unrecorded earlier run may still hold the state root, else `stopped`. Called under the
/// same guard as [`begin`].
pub(super) fn abandon(guard: &Guard, launch: &Launch, pin: &worker::Pin) {
    let path = guard.run_directory.join(RECORD);
    if bytes(&path).ok().flatten().as_deref() != Some(launch.written.as_slice()) {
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
            None,
            pin,
        )
    });
    let _ = put(&path, &restored);
}

/// A worker of the run bound to `binding` reported itself stopped, in answer to a command
/// routed when the record was `routed` (`None`: there was none). The record becomes
/// `stopped` only if it is still exactly `routed`; with no record, one is written only over an
/// unrecorded earlier run, which this stop has just adopted into the legacy layout it ran
/// under. Anything else (another launch, another package, a record that cannot be read or a
/// lock that cannot be had) is left alone: the run stays active until a later stop.
pub(super) fn stopped(
    run_directory: &Path,
    config: &Path,
    binding: &Binding,
    routed: Option<&[u8]>,
    pin: &worker::Pin,
) {
    let Ok(_guard) = lock(run_directory, config, Mode::Write) else {
        return;
    };
    let path = run_directory.join(RECORD);
    let (applies, launch) = match (bytes(&path), routed) {
        (Ok(Some(current)), Some(routed)) if current == routed => {
            let launch = serde_json::from_slice::<RecordFile>(&current)
                .ok()
                .and_then(|file| file.launch);
            (
                parse(&current, pin).is_some_and(|record| record.binding == *binding),
                launch,
            )
        }
        (Ok(None), None) => (
            binding.layout == MineSourceLayout::LegacyCheckout
                && unrecorded_evidence(run_directory),
            None,
        ),
        _ => (false, None),
    };
    if applies {
        let _ = put(
            &path,
            &encode(
                &Record {
                    binding: binding.clone(),
                    state: RunState::Stopped,
                },
                launch.as_deref(),
                pin,
            ),
        );
    }
}
