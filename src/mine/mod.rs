//! The Mine view's controller (CM-09): it starts, shows, stops and resumes Coremine's worker
//! for the player's wallet through the worker's JSON command interface, and reads the
//! wallet's COREMINE balance.
//!
//! It is a client of the pinned worker command (`onchain/coremine/pin.json`) and nothing
//! more. It never opens the keypair file the worker config names: the worker's own preflight
//! is the only code that reads or judges a key, and the view shows its verdict. The worker
//! config is read for its RPC endpoint, recipient and deployment manifest only, and a worker
//! is started only when its recipient is the profile's wallet. A started worker runs in its
//! own process group, its progress appended to the run directory's `worker.log`, so it keeps
//! mining after the terminal exits; `stop` ends it whoever started it.
//!
//! The profile selects the worker package's layout explicitly (legacy by default). A launch
//! records the layout in the run directory (`run-record.json`), and every later command of
//! that run goes to the recorded package, from any controller process and whatever layout
//! the profile selects by then; see [`Mine::request`].
mod balance;
mod run;
mod view;
mod worker;

#[cfg(test)]
mod locator_tests;

pub use balance::{amount, Balance};
pub use view::MineView;
pub use worker::{WorkerReport, WorkerState};

use serde::Deserialize;
use std::{
    fs::{self, OpenOptions},
    os::unix::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex, PoisonError,
    },
    thread,
    time::Duration,
};

/// How long a `stop` that could not be routed waits for the signalled worker it started.
const STOP_WAIT: Duration = Duration::from_secs(15);

/// Where the worker package sits in the profile's checkout. A profile selects it explicitly
/// (`"layout"`); without one it is the legacy checkout, as before the r2 monorepo existed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MineSourceLayout {
    /// An upstream checkout with the worker in `solana` (`"legacy"`).
    #[default]
    LegacyCheckout,
    /// An EDGE checkout containing `components/coremine/solana-r2` (`"r2-monorepo"`).
    EdgeMonorepo,
}

impl MineSourceLayout {
    /// The layout's word in a profile and a run record.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::LegacyCheckout => "legacy",
            Self::EdgeMonorepo => "r2-monorepo",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        [Self::LegacyCheckout, Self::EdgeMonorepo]
            .into_iter()
            .find(|layout| layout.word() == word)
    }

    fn monorepo(self) -> bool {
        self == Self::EdgeMonorepo
    }
}

/// One of the worker's four commands.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MineCommand {
    Start,
    Resume,
    Status,
    Stop,
}

impl MineCommand {
    #[must_use]
    pub fn action(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Resume => "resume",
            Self::Status => "status",
            Self::Stop => "stop",
        }
    }
}

/// A refusal by the view itself, before any worker command runs: `reason` is a stable code.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{reason}: {detail}")]
pub struct MineRefusal {
    pub reason: &'static str,
    pub detail: String,
}

fn refusal(reason: &'static str, detail: impl Into<String>) -> MineRefusal {
    MineRefusal {
        reason,
        detail: detail.into(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ProfileFile {
    version: u32,
    checkout: PathBuf,
    #[serde(default)]
    node: Option<PathBuf>,
    config: PathBuf,
    wallet: String,
    symbol: String,
    #[serde(default)]
    run_directory: Option<PathBuf>,
    /// Absent is `None`; a present `null` or non-string is `Some` and refused.
    #[serde(default, deserialize_with = "present")]
    layout: Option<serde_json::Value>,
}

fn present<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(deserializer).map(Some)
}

/// The player's mine profile (version 1, JSON): the pinned Coremine checkout, the worker
/// config, the player's wallet and the currency's symbol. Relative paths resolve against
/// the profile's directory.
///
/// ```json
/// { "version": 1, "checkout": "coremine", "config": "worker/worker.json",
///   "wallet": "<base58 address>", "symbol": "CMDEV" }
/// ```
///
/// `node` (default: the pinned command's `node`), `runDirectory` (default `mine-run`
/// beside the profile, for `worker.log`, the last start's status document and the run
/// record) and `layout` (`"legacy"`, the default, or `"r2-monorepo"`) are optional.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MineProfile {
    pub checkout: PathBuf,
    pub node: Option<PathBuf>,
    pub config: PathBuf,
    pub wallet: String,
    pub symbol: String,
    pub run_directory: PathBuf,
    /// The layout a new run starts with; a recorded run keeps its own (see [`Mine`]).
    pub layout: MineSourceLayout,
}

impl MineProfile {
    /// # Errors
    ///
    /// `profile_invalid` when the file is missing, is not a version 1 profile, or names a
    /// wallet that is not a Solana address or an unusable symbol.
    pub fn load(path: &Path) -> Result<Self, MineRefusal> {
        let invalid = |detail: &str| refusal("profile_invalid", detail);
        let path =
            std::path::absolute(path).map_err(|_| invalid("the profile path is unusable"))?;
        let text = fs::read_to_string(&path).map_err(|_| invalid("the mine profile is missing"))?;
        let file: ProfileFile = serde_json::from_str(&text)
            .map_err(|_| invalid("the mine profile is not a version 1 profile"))?;
        if file.version != 1 {
            return Err(invalid("the mine profile is not a version 1 profile"));
        }
        if !is_address(&file.wallet) {
            return Err(invalid("wallet must be a Solana address"));
        }
        if file.symbol.is_empty()
            || file.symbol.len() > 10
            || !file
                .symbol
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return Err(invalid(
                "symbol must be one to ten capital letters or digits",
            ));
        }
        let layout = match &file.layout {
            None => MineSourceLayout::default(),
            Some(word) => word
                .as_str()
                .and_then(MineSourceLayout::from_word)
                .ok_or_else(|| invalid("layout must be \"legacy\" or \"r2-monorepo\""))?,
        };
        let base = path.parent().unwrap_or(Path::new("/"));
        Ok(Self {
            checkout: base.join(file.checkout),
            node: file.node.map(|node| {
                if node.components().count() > 1 {
                    base.join(node)
                } else {
                    node
                }
            }),
            config: base.join(file.config),
            wallet: file.wallet,
            symbol: file.symbol,
            run_directory: base.join(file.run_directory.unwrap_or_else(|| "mine-run".into())),
            layout,
        })
    }
}

/// Whether `text` is a base58 public key of 32 bytes.
fn is_address(text: &str) -> bool {
    const ALPHABET: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    if !(32..=44).contains(&text.len()) {
        return false;
    }
    let mut bytes: Vec<u8> = Vec::new();
    for c in text.bytes() {
        let Some(mut carry) = ALPHABET.iter().position(|&a| a == c) else {
            return false;
        };
        for byte in &mut bytes {
            carry += usize::from(*byte) * 58;
            *byte = carry.to_le_bytes()[0];
            carry >>= 8;
        }
        while carry > 0 {
            bytes.push(carry.to_le_bytes()[0]);
            carry >>= 8;
        }
    }
    let zeros = text.bytes().take_while(|&c| c == b'1').count();
    bytes.len() + zeros == 32
}

/// The worker config fields the view reads. The keypair path and every other field stay
/// unread: they are the worker's to judge.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigView {
    rpc_urls: Vec<String>,
    recipient: String,
    deployment_manifest: String,
}

#[derive(Deserialize)]
struct ManifestView {
    mint: String,
    decimals: u8,
}

struct Chain {
    rpc_urls: Vec<String>,
    recipient: String,
    mint: String,
    decimals: u8,
}

fn read_config(config: &Path) -> Result<ConfigView, String> {
    let text = fs::read_to_string(config).map_err(|_| "the worker config is missing".to_owned())?;
    serde_json::from_str(&text)
        .map_err(|_| "the worker config has no rpcUrls, recipient or deploymentManifest".to_owned())
}

/// The RPC URLs to keep off the screen, read from the config alone.
fn rpc_urls(config: &Path) -> Vec<String> {
    read_config(config)
        .map(|view| view.rpc_urls)
        .unwrap_or_default()
}

fn read_chain(config: &Path) -> Result<Chain, String> {
    let view = read_config(config)?;
    let manifest = config
        .parent()
        .unwrap_or(Path::new("/"))
        .join(&view.deployment_manifest);
    let text = fs::read_to_string(manifest)
        .map_err(|_| "the deployment manifest is missing".to_owned())?;
    let manifest: ManifestView = serde_json::from_str(&text)
        .map_err(|_| "the deployment manifest has no mint or decimals".to_owned())?;
    if view.rpc_urls.is_empty() {
        return Err("the worker config names no RPC endpoint".to_owned());
    }
    Ok(Chain {
        rpc_urls: view.rpc_urls,
        recipient: view.recipient,
        mint: manifest.mint,
        decimals: manifest.decimals.min(18),
    })
}

enum Event {
    /// A `status` read and the balance read beside it.
    Read(WorkerReport, Option<Result<Balance, String>>),
    /// A finished `stop`, or the exit of a worker this view started.
    Finished(MineCommand, WorkerReport),
}

/// The Mine view's controller. Commands run off the caller's thread; [`Mine::poll`] collects
/// their results.
pub struct Mine {
    profile: MineProfile,
    pin: worker::Pin,
    sender: Sender<Event>,
    events: Receiver<Event>,
    reading: bool,
    stopping: bool,
    started_alive: bool,
    /// The worker this view started, until it is reaped.
    child: Option<Arc<Mutex<Child>>>,
    status: Option<WorkerReport>,
    balance: Option<Result<Balance, String>>,
    results: Vec<(MineCommand, WorkerReport)>,
    latest: Option<(MineCommand, WorkerReport)>,
    /// The layout the last routed command ran under.
    routed: Option<MineSourceLayout>,
}

impl Mine {
    #[must_use]
    pub fn open(profile: MineProfile) -> Self {
        let (sender, events) = channel();
        Self {
            profile,
            pin: worker::pin(),
            sender,
            events,
            reading: false,
            stopping: false,
            started_alive: false,
            child: None,
            status: None,
            balance: None,
            results: Vec::new(),
            latest: None,
            routed: None,
        }
    }

    #[must_use]
    pub fn profile(&self) -> &MineProfile {
        &self.profile
    }

    /// The pinned Coremine tag and commit the worker command comes from.
    #[must_use]
    pub fn pinned(&self) -> (&str, &str) {
        (&self.pin.tag, &self.pin.commit)
    }

    /// Checks 22 upstream source files against the embedded r2 manifest and pin, without executing.
    /// Derived IDL helpers and package files are not checked. This does not attest Node,
    /// dependencies, the native miner, process closure or chain, nor prevent later file changes.
    /// This diagnostic does not select the worker or alter Start, Resume, Status or Stop.
    ///
    /// # Errors
    /// Returns a source diagnostic refusal if the pin, source or IDL does not match.
    pub fn diagnose_source(&self, layout: MineSourceLayout) -> Result<PathBuf, MineRefusal> {
        worker::locate_source(&self.pin, &self.profile.checkout, layout.monorepo()).map_err(
            |reason| {
                refusal(
                    reason,
                    "selected Coremine r2 source does not match the embedded pin and manifest",
                )
            },
        )
    }

    /// Runs `command`. `status` and `stop` run in the background; `start` and `resume`
    /// launch the worker in its own process group and return once it is launched.
    ///
    /// Where it runs: with a run record for the profile's config, `status`, `stop` and
    /// `resume` go to the recorded package (checkout, layout and node), and `start` to the
    /// profile's. With no record, every command goes to the profile's package, unless the run
    /// directory shows an unrecorded earlier run, which only a legacy controller leaves: then
    /// only a legacy profile may drive it.
    ///
    /// # Errors
    ///
    /// `busy` while a `stop` runs or a worker this view started is still running;
    /// `recipient_not_wallet` when the worker config would pay another address;
    /// `config_unreadable` when the config or its manifest cannot be read;
    /// `run_record_invalid` when the run record cannot be read or names no package;
    /// `run_owner_ambiguous` when the run directory's run cannot be told to belong to this
    /// profile (an unrecorded earlier run under a non-legacy profile, or an active run of
    /// another config); `run_layout_conflict` for a `start` from another package while the
    /// recorded run is active; `run_moved` when the config's active run is recorded in
    /// another run directory, and `run_anchor_invalid` when where it is recorded cannot be
    /// read; `run_busy` when another controller holds the run past the lock wait, and
    /// `run_lock_unavailable` or `run_anchor_unwritable` when the run cannot be locked or
    /// anchored. Nothing runs and nothing is written on any refusal, with one exception: a
    /// `stop` that cannot be routed while a worker this view started still runs signals that
    /// worker, and only it (no package is run), and reports so as the stop's result.
    pub fn request(&mut self, command: MineCommand) -> Result<(), MineRefusal> {
        if !self
            .pin
            .worker
            .actions
            .iter()
            .any(|a| a == command.action())
        {
            return Err(refusal(
                "not_pinned",
                "the pinned worker has no such command",
            ));
        }
        match command {
            MineCommand::Status => {
                if !self.reading {
                    let (_, _, run) = self.run(MineCommand::Status)?;
                    self.reading = true;
                    self.read(run);
                }
                Ok(())
            }
            MineCommand::Stop => {
                if self.stopping {
                    return Err(refusal("busy", "a stop is already running"));
                }
                let (binding, routed, run) = match self.run(MineCommand::Stop) {
                    Ok(routed) => routed,
                    Err(refused) => return self.stop_started(refused),
                };
                self.stopping = true;
                let sender = self.sender.clone();
                let secrets = self.secrets();
                let started = self.child.clone();
                let (pin, run_directory) = (self.pin.clone(), self.profile.run_directory.clone());
                thread::spawn(move || {
                    let report = output(run).redact(&secrets);
                    if report.state == WorkerState::Stopped {
                        run::stopped(
                            &run_directory,
                            &binding.config,
                            &binding,
                            routed.as_deref(),
                            &pin,
                        );
                    }
                    // A worker still in its preflight has no state root for `stop` to find.
                    if report.reason.as_deref() == Some("not_running") {
                        if let Some(child) = started {
                            terminate(&child);
                        }
                    }
                    let _ = sender.send(Event::Finished(MineCommand::Stop, report));
                });
                Ok(())
            }
            MineCommand::Start | MineCommand::Resume => self.launch(command),
        }
    }

    fn secrets(&self) -> Vec<String> {
        rpc_urls(&self.profile.config)
    }

    /// A `stop` that cannot be routed: a worker this view started is still its own to end,
    /// whatever the record says, so it alone is sent the worker's stop signal. No package is
    /// run and no record is written; without such a worker the refusal stands.
    fn stop_started(&mut self, refused: MineRefusal) -> Result<(), MineRefusal> {
        let Some(child) = self.child.clone().filter(|_| self.started_alive) else {
            return Err(refused);
        };
        self.stopping = true;
        let sender = self.sender.clone();
        thread::spawn(move || {
            terminate(&child);
            let deadline = std::time::Instant::now() + STOP_WAIT;
            let exited = loop {
                let status = child
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .try_wait();
                match status {
                    Ok(Some(_)) => break true,
                    Ok(None) if std::time::Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(50));
                    }
                    _ => break false,
                }
            };
            let mut report = WorkerReport::local(
                if exited {
                    "started_worker_signalled"
                } else {
                    "stop_timeout"
                },
                format!(
                    "{}: the run cannot be routed, so no worker command ran; the worker this \
                     view started was sent its stop signal{} and the run record was left as \
                     it is",
                    refused.reason,
                    if exited {
                        " and exited"
                    } else {
                        " but still runs"
                    }
                ),
            );
            if exited {
                report.state = WorkerState::Stopped;
            }
            let _ = sender.send(Event::Finished(MineCommand::Stop, report));
        });
        Ok(())
    }

    /// Takes the run's locks; see [`run::lock`].
    fn lock(&self, mode: run::Mode) -> Result<run::Guard, MineRefusal> {
        run::lock(&self.profile.run_directory, &self.profile.config, mode).map_err(|reason| {
            refusal(
                reason,
                match reason {
                    "run_busy" => "another controller is changing this run; nothing was run",
                    "run_anchor_unwritable" => {
                        "the worker config's directory cannot hold the run's anchor, so a later \
                         controller could lose this run; nothing was run"
                    }
                    _ => "the run directory's lock cannot be taken; nothing was run",
                },
            )
        })
    }

    /// Which package `command` runs in, and the record it was routed by; see
    /// [`Mine::request`]. Called under `guard`.
    fn route(
        &self,
        guard: &run::Guard,
        command: MineCommand,
    ) -> Result<(run::Binding, Option<Vec<u8>>), MineRefusal> {
        let selected = run::Binding::of(&self.profile);
        let run_directory = &self.profile.run_directory;
        let found = run::read(run_directory, &self.pin).map_err(|reason| {
            refusal(
                reason,
                format!(
                    "{} in the run directory cannot be read as a run record; \
                     nothing was run",
                    run::RECORD
                ),
            )
        })?;
        run::moved(guard, &self.pin).map_err(|(reason, elsewhere)| {
            let elsewhere = elsewhere.display();
            refusal(
                reason,
                if reason == "run_anchor_invalid" {
                    format!(
                        "{elsewhere} cannot be read as this worker config's anchor, so where \
                         its last run is recorded cannot be told; nothing was run"
                    )
                } else {
                    format!(
                        "this worker config's last run is recorded in {elsewhere} and may \
                         still be active; select that run directory to drive or stop it; \
                         nothing was run"
                    )
                },
            )
        })?;
        let routed = found.as_ref().map(|found| found.bytes.clone());
        let Some(record) = found.map(|found| found.record) else {
            if selected.layout != MineSourceLayout::LegacyCheckout
                && run::unrecorded_evidence(run_directory)
            {
                return Err(refusal(
                    "run_owner_ambiguous",
                    "the run directory holds an earlier run with no run record, which only a \
                     legacy-layout controller leaves; select the legacy layout to drive or \
                     stop it",
                ));
            }
            return Ok((selected, None));
        };
        if record.binding.config != selected.config {
            if record.state == run::RunState::Active {
                return Err(refusal(
                    "run_owner_ambiguous",
                    "the run directory's active run uses another worker config",
                ));
            }
            return Ok((selected, routed));
        }
        match command {
            MineCommand::Status | MineCommand::Stop | MineCommand::Resume => {
                Ok((record.binding, routed))
            }
            MineCommand::Start => {
                if record.state == run::RunState::Active && record.binding != selected {
                    return Err(refusal(
                        "run_layout_conflict",
                        format!(
                            "the run directory's run is active under the {} layout in {}; \
                             stop it before starting from another package",
                            record.binding.layout.word(),
                            record.binding.checkout.display()
                        ),
                    ));
                }
                Ok((selected, routed))
            }
        }
    }

    /// The worker command for `command`, routed to its run's package under `guard`.
    fn command(
        &mut self,
        guard: &run::Guard,
        command: MineCommand,
    ) -> Result<(run::Binding, Option<Vec<u8>>, Command), MineRefusal> {
        let (binding, routed) = self.route(guard, command)?;
        self.routed = Some(binding.layout);
        let run = worker::command(
            &self.pin,
            binding.node.as_deref(),
            &binding.directory(&self.pin),
            &binding.config,
            command.action(),
        );
        Ok((binding, routed, run))
    }

    /// A `status` or `stop` command, routed under the run's locks, which it does not hold
    /// while it runs: its completion re-checks the record it was routed by.
    fn run(
        &mut self,
        command: MineCommand,
    ) -> Result<(run::Binding, Option<Vec<u8>>, Command), MineRefusal> {
        let guard = self.lock(run::Mode::Read)?;
        self.command(&guard, command)
    }

    fn read(&self, run: Command) {
        let sender = self.sender.clone();
        let config = self.profile.config.clone();
        let wallet = self.profile.wallet.clone();
        thread::spawn(move || {
            let chain = read_chain(&config);
            let secrets = rpc_urls(&config);
            let report = output(run).redact(&secrets);
            let balance = chain.map_or_else(
                |detail| Some(Err(detail)),
                |chain| {
                    Some(balance::read(
                        &chain.rpc_urls[0],
                        &wallet,
                        &chain.mint,
                        chain.decimals,
                    ))
                },
            );
            let _ = sender.send(Event::Read(report, balance));
        });
    }

    fn launch(&mut self, command: MineCommand) -> Result<(), MineRefusal> {
        if self.stopping {
            return Err(refusal("busy", "a stop is running"));
        }
        if self.started_alive {
            return Err(refusal(
                "busy",
                "the worker this view started is still running",
            ));
        }
        let chain =
            read_chain(&self.profile.config).map_err(|d| refusal("config_unreadable", d))?;
        if chain.recipient != self.profile.wallet {
            return Err(refusal(
                "recipient_not_wallet",
                format!(
                    "the worker config pays {}, not the wallet {}",
                    chain.recipient, self.profile.wallet
                ),
            ));
        }
        // Routing, binding the record and spawning form one decision: no other controller
        // may route between them.
        let guard = self.lock(run::Mode::Launch)?;
        let (binding, _, mut run) = self.command(&guard, command)?;
        let run_directory = self.profile.run_directory.clone();
        let pin = self.pin.clone();
        let launched = run::begin(&guard, &binding, &pin).and_then(|launch| {
            let spawned = (|| {
                // This launch's own exit document: another launch's never reads as its.
                let result = run_directory.join(format!("launch-{}.json", launch.id));
                let stdout = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&result)?;
                let stderr = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .mode(0o600)
                    .open(run_directory.join("worker.log"))?;
                let child = run
                    .stdout(Stdio::from(stdout))
                    .stderr(Stdio::from(stderr))
                    .process_group(0)
                    .spawn()?;
                Ok((child, result))
            })();
            match spawned {
                Ok((child, result)) => Ok((child, result, launch)),
                Err(error) => {
                    // Never spawned, so provably without effect: the record goes back.
                    run::abandon(&guard, &launch, &pin);
                    Err(error)
                }
            }
        });
        drop(guard);
        let (child, result, launch) = match launched {
            Ok(launched) => launched,
            Err(error) => {
                let report = WorkerReport::local(
                    "worker_unavailable",
                    format!("the worker command could not be run: {}", error.kind()),
                );
                self.record(command, report);
                return Ok(());
            }
        };
        self.started_alive = true;
        let child = Arc::new(Mutex::new(child));
        self.child = Some(child.clone());
        let sender = self.sender.clone();
        let secrets = chain.rpc_urls;
        thread::spawn(move || {
            let code = loop {
                let exited = child
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .try_wait();
                match exited {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) => thread::sleep(Duration::from_millis(100)),
                    Err(_) => break None,
                }
            };
            let stdout = fs::read_to_string(&result).unwrap_or_default();
            let _ = fs::remove_file(&result);
            let report = WorkerReport::parse(&stdout, code).redact(&secrets);
            // Only this launch's own `stopped` settles its run, and only while the record is
            // still the one it wrote. Refused, failed or no document: the worker ran and may
            // have changed its state root, so the run stays bound until a `stop` settles it.
            if report.state == WorkerState::Stopped {
                run::stopped(
                    &run_directory,
                    &binding.config,
                    &binding,
                    Some(&launch.written),
                    &pin,
                );
            }
            let _ = sender.send(Event::Finished(command, report));
        });
        Ok(())
    }

    fn record(&mut self, command: MineCommand, report: WorkerReport) {
        self.results.retain(|(c, _)| *c != command);
        self.results.push((command, report.clone()));
        self.latest = Some((command, report));
    }

    /// Collects finished commands; true when anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            changed = true;
            match event {
                Event::Read(report, balance) => {
                    self.reading = false;
                    self.status = Some(report);
                    if balance.is_some() {
                        self.balance = balance;
                    }
                }
                Event::Finished(command, report) => {
                    if command == MineCommand::Stop {
                        self.stopping = false;
                    } else {
                        self.started_alive = false;
                        self.child = None;
                    }
                    self.record(command, report);
                    // Whatever finished, the state root changed: read it again.
                    if !self.reading {
                        if let Ok((_, _, run)) = self.run(MineCommand::Status) {
                            self.reading = true;
                            self.read(run);
                        }
                    }
                }
            }
        }
        changed
    }

    /// A command still running: a `stop`, else a `status` read.
    #[must_use]
    pub fn pending(&self) -> Option<MineCommand> {
        if self.stopping {
            Some(MineCommand::Stop)
        } else if self.reading {
            Some(MineCommand::Status)
        } else {
            None
        }
    }

    /// The layout the last command was routed to: the run's recorded layout, or the
    /// profile's for a new run.
    #[must_use]
    pub fn run_layout(&self) -> Option<MineSourceLayout> {
        self.routed
    }

    /// Whether a worker this view started is still running.
    #[must_use]
    pub fn started_alive(&self) -> bool {
        self.started_alive
    }

    /// The last `status` document.
    #[must_use]
    pub fn status(&self) -> Option<&WorkerReport> {
        self.status.as_ref()
    }

    /// The last finished `command` of this view (a start's or resume's result is the
    /// worker's exit document).
    #[must_use]
    pub fn result(&self, command: MineCommand) -> Option<&WorkerReport> {
        self.results
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, report)| report)
    }

    /// The most recently finished command and its result.
    #[must_use]
    pub fn latest(&self) -> Option<&(MineCommand, WorkerReport)> {
        self.latest.as_ref()
    }

    /// The wallet's COREMINE balance from the last read, or why it could not be read.
    #[must_use]
    pub fn balance(&self) -> Option<&Result<Balance, String>> {
        self.balance.as_ref()
    }
}

/// Runs a short command (`status`, `stop`) to completion and reads its document.
fn output(mut command: Command) -> WorkerReport {
    match command.stderr(Stdio::null()).output() {
        Ok(output) => WorkerReport::parse(
            &String::from_utf8_lossy(&output.stdout),
            output.status.code(),
        ),
        Err(error) => WorkerReport::local(
            "worker_unavailable",
            format!("the worker command could not be run: {}", error.kind()),
        ),
    }
}

/// Sends SIGTERM, which the worker takes as a stop request, to a worker this view started.
/// Holding the lock keeps the reaper from collecting the child, so its pid cannot have been
/// reused by another process.
fn terminate(child: &Mutex<Child>) {
    let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(child.try_wait(), Ok(None)) {
        let _ = Command::new("kill")
            .arg("-TERM")
            .arg(child.id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
