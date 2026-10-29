//! Process and recovery safety of the Mine controller's run ownership, driven through real,
//! separate controller processes (this test binary re-executed as `controller_process`) and
//! forced interleavings: an externally held run lock, a stopped (SIGSTOP) controller whose
//! worker exits late, a killed lock holder, a corrupt record under a live worker, a refusal
//! after a durable effect, and changed run directories and configs. Stub and synthetic
//! workers and a loopback RPC only: no node, no miner, no chain.
mod mine_support;

use craps_terminal::mine::{Mine, MineCommand, MineProfile, WorkerState};
use mine_support::*;
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const SETTLE: Duration = Duration::from_secs(20);
const R2: &str = "components/coremine/solana-r2";

// ---------------------------------------------------------------------------------------
// The controller process: one Mine driven by environment, reporting through a JSON-lines
// file. Commands after the first wait for a gate file (`<out>.go<n>`); the process keeps
// polling (so it reaps its worker) until `<out>.exit` exists.

fn command_named(word: &str) -> MineCommand {
    match word {
        "start" => MineCommand::Start,
        "resume" => MineCommand::Resume,
        "status" => MineCommand::Status,
        "stop" => MineCommand::Stop,
        other => panic!("unknown command {other}"),
    }
}

fn report_json(report: &craps_terminal::mine::WorkerReport) -> Value {
    json!({ "state": report.state.word(), "reason": report.reason, "detail": report.detail })
}

fn append(out: &Path, event: &Value) {
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)
        .unwrap();
    file.write_all(format!("{event}\n").as_bytes()).unwrap();
}

fn gate(path: &Path, mine: &mut Mine) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !path.exists() && Instant::now() < deadline {
        mine.poll();
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "entry point of a controller process spawned by the other tests"]
fn controller_process() {
    let Some(out) = std::env::var_os("MINE_CONTROLLER_OUT").map(PathBuf::from) else {
        return;
    };
    let profile = PathBuf::from(std::env::var_os("MINE_CONTROLLER_PROFILE").unwrap());
    let commands = std::env::var("MINE_CONTROLLER_COMMANDS").unwrap();
    let mut mine = Mine::open(MineProfile::load(&profile).unwrap());
    append(
        &out,
        &json!({ "event": "opened", "pid": std::process::id() }),
    );
    for (n, word) in commands.split(',').enumerate() {
        if n > 0 {
            gate(
                &PathBuf::from(format!("{}.go{n}", out.display())),
                &mut mine,
            );
        }
        let command = command_named(word);
        match mine.request(command) {
            Err(refusal) => append(
                &out,
                &json!({ "event": "refused", "command": word, "reason": refusal.reason,
                         "detail": refusal.detail }),
            ),
            Ok(()) => {
                append(
                    &out,
                    &json!({ "event": "requested", "command": word,
                             "alive": mine.started_alive() }),
                );
                if matches!(command, MineCommand::Status | MineCommand::Stop) {
                    settle(&mut mine, SETTLE, |mine| mine.pending() != Some(command));
                    let report = if command == MineCommand::Stop {
                        mine.result(command).cloned()
                    } else {
                        mine.status().cloned()
                    };
                    append(
                        &out,
                        &json!({ "event": "result", "command": word,
                                 "report": report.as_ref().map(report_json) }),
                    );
                }
            }
        }
    }
    gate(&PathBuf::from(format!("{}.exit", out.display())), &mut mine);
    // Collect whatever has finished by now, then report the launches' exit documents.
    let deadline = Instant::now() + Duration::from_secs(5);
    while mine.started_alive() && Instant::now() < deadline {
        mine.poll();
        thread::sleep(Duration::from_millis(20));
    }
    // A finished command triggers a `status` read: let it end before this process does, so
    // no worker command outlives the controller that ran it.
    settle(&mut mine, SETTLE, |mine| mine.pending().is_none());
    let launches: Value = [MineCommand::Start, MineCommand::Resume]
        .into_iter()
        .filter_map(|c| {
            mine.result(c)
                .map(|r| (c.action().to_owned(), report_json(r)))
        })
        .collect::<serde_json::Map<_, _>>()
        .into();
    append(
        &out,
        &json!({ "event": "exit", "alive": mine.started_alive(), "launches": launches }),
    );
}

/// A controller process running `commands` (comma-separated) against `profile`.
struct Controller {
    child: Child,
    out: PathBuf,
}

impl Controller {
    fn spawn(profile: &Path, commands: &str, out: PathBuf) -> Self {
        for suffix in ["", ".exit", ".go1", ".go2", ".go3"] {
            let _ = fs::remove_file(format!("{}{suffix}", out.display()));
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "controller_process",
                "--exact",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("MINE_CONTROLLER_OUT", &out)
            .env("MINE_CONTROLLER_PROFILE", profile)
            .env("MINE_CONTROLLER_COMMANDS", commands)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(fs::File::create(out.with_extension("stderr")).unwrap())
            .spawn()
            .unwrap();
        Self { child, out }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn events(&self) -> Vec<Value> {
        let text = fs::read_to_string(&self.out).unwrap_or_default();
        text.split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn wait_for(&self, timeout: Duration, mut found: impl FnMut(&Value) -> bool) -> Value {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(event) = self.events().into_iter().find(|e| found(e)) {
                return event;
            }
            assert!(
                Instant::now() < deadline,
                "controller {} never reported the event; events {:?}; stderr {}",
                self.pid(),
                self.events(),
                fs::read_to_string(self.out.with_extension("stderr")).unwrap_or_default()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// The first outcome of `command`: `requested` or `refused`.
    fn outcome(&self, command: &str) -> Value {
        self.wait_for(SETTLE, |e| {
            e["command"] == command && (e["event"] == "requested" || e["event"] == "refused")
        })
    }

    fn result(&self, command: &str) -> Value {
        self.wait_for(SETTLE, |e| {
            e["command"] == command && e["event"] == "result"
        })
    }

    fn go(&self, n: usize) {
        fs::write(format!("{}.go{n}", self.out.display()), "").unwrap();
    }

    /// Lets the process finish; returns its `exit` event.
    fn finish(mut self) -> Value {
        fs::write(format!("{}.exit", self.out.display()), "").unwrap();
        let event = self.wait_for(SETTLE, |e| e["event"] == "exit");
        assert!(self.child.wait().unwrap().success());
        event
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = Command::new("kill")
                .arg("-CONT")
                .arg(self.child.id().to_string())
                .status();
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn signal(pid: u32, name: &str) {
    let sent = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(pid.to_string())
        .status()
        .unwrap();
    assert!(sent.success());
}

// ---------------------------------------------------------------------------------------
// Fixtures.

/// Stops any stub worker still holding `worker`'s state root when a test ends.
struct Reap(PathBuf);
impl Drop for Reap {
    fn drop(&mut self) {
        if stub_running(&self.0) {
            let _ = fs::write(self.0.join("state/stop-request-v1.json"), "{}");
            let deadline = Instant::now() + Duration::from_secs(5);
            while stub_running(&self.0) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

/// Holds an exclusive `flock` on `path` in another process until dropped (or killed).
struct LockHolder {
    child: Child,
    release: PathBuf,
}

impl LockHolder {
    fn hold(path: &Path) -> Self {
        let held = path.with_extension("held");
        let release = path.with_extension("release");
        let _ = fs::remove_file(&held);
        let _ = fs::remove_file(&release);
        let child = Command::new("python3")
            .args([
                "-I",
                "-c",
                "import fcntl, os, sys, time\n\
                 fd = os.open(sys.argv[1], os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)\n\
                 fcntl.flock(fd, fcntl.LOCK_EX)\n\
                 open(sys.argv[2], 'w').close()\n\
                 while not os.path.exists(sys.argv[3]):\n    time.sleep(0.02)\n",
            ])
            .arg(path)
            .arg(&held)
            .arg(&release)
            .stdin(Stdio::null())
            .spawn()
            .expect("python3 runs the lock holder");
        let deadline = Instant::now() + SETTLE;
        while !held.exists() {
            assert!(Instant::now() < deadline, "the lock holder never held");
            thread::sleep(Duration::from_millis(20));
        }
        Self { child, release }
    }

    fn release(mut self) {
        fs::write(&self.release, "").unwrap();
        assert!(self.child.wait().unwrap().success());
    }

    /// Dies holding the lock, as a crashed controller would.
    fn crash(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

impl Drop for LockHolder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn run_directory(player: &Player) -> PathBuf {
    player.dir.join("mine-run")
}

fn record_path(player: &Player) -> PathBuf {
    run_directory(player).join("run-record.json")
}

fn record(player: &Player) -> Value {
    serde_json::from_str(&fs::read_to_string(record_path(player)).unwrap()).unwrap()
}

fn open(profile: &Path) -> Mine {
    Mine::open(MineProfile::load(profile).unwrap())
}

/// A second profile file beside the player's, with `changes` applied.
fn profile_variant(player: &Player, name: &str, changes: &[(&str, Value)]) -> PathBuf {
    let mut profile: Value =
        serde_json::from_str(&fs::read_to_string(&player.profile).unwrap()).unwrap();
    for (key, value) in changes {
        profile[*key] = value.clone();
    }
    let path = player.dir.join(name);
    fs::write(&path, profile.to_string()).unwrap();
    path
}

/// Every stub call as (action, canonical cwd).
fn calls(player: &Player) -> Vec<(String, PathBuf)> {
    stub_calls(player)
        .iter()
        .map(|call| {
            (
                call["argv"][3].as_str().unwrap().to_owned(),
                fs::canonicalize(call["cwd"].as_str().unwrap()).unwrap(),
            )
        })
        .collect()
}

fn wait_until(timeout: Duration, what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn stop_in_process(profile: &Path) -> craps_terminal::mine::WorkerReport {
    let mut mine = open(profile);
    mine.request(MineCommand::Stop).unwrap();
    settle(&mut mine, SETTLE, |mine| mine.pending().is_none());
    mine.result(MineCommand::Stop).unwrap().clone()
}

// ---------------------------------------------------------------------------------------
// Finding 2: independently launched controllers.

#[test]
fn two_controller_processes_racing_to_start_bind_one_package_only() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-race", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    let r2_profile = profile_variant(&player, "mine-r2.json", &[("layout", json!("r2-monorepo"))]);
    fs::create_dir_all(run_directory(&player)).unwrap();

    // Both controllers reach the run while another holds it, then contend the moment it is
    // released: the interleaving the review forced with a barrier after routing.
    let holder = LockHolder::hold(&run_directory(&player).join("run-record.lock"));
    let legacy = Controller::spawn(&player.profile, "start", player.dir.join("legacy.jsonl"));
    let r2 = Controller::spawn(&r2_profile, "start", player.dir.join("r2.jsonl"));
    legacy.wait_for(SETTLE, |e| e["event"] == "opened");
    r2.wait_for(SETTLE, |e| e["event"] == "opened");
    thread::sleep(Duration::from_millis(500));
    assert!(
        !record_path(&player).exists(),
        "nobody routed while the run was held"
    );
    assert!(stub_calls(&player).is_empty());
    assert!(legacy.events().len() == 1 && r2.events().len() == 1);
    holder.release();

    let outcomes = [legacy.outcome("start"), r2.outcome("start")];
    let won: Vec<usize> = (0..2)
        .filter(|&i| outcomes[i]["event"] == "requested")
        .collect();
    assert_eq!(
        won.len(),
        1,
        "exactly one launch binds the run: {outcomes:?}"
    );
    let (winner, loser) = (won[0], 1 - won[0]);
    assert_eq!(
        outcomes[loser]["reason"], "run_layout_conflict",
        "{outcomes:?}"
    );
    let (word, package) = if winner == 0 {
        ("legacy", player.dir.join("checkout/solana"))
    } else {
        ("r2-monorepo", player.dir.join("checkout").join(R2))
    };
    wait_until(SETTLE, "the winner's worker", || {
        stub_running(&player.worker)
    });
    assert_eq!(record(&player)["layout"], word);
    assert_eq!(record(&player)["state"], "active");
    let package = fs::canonicalize(package).unwrap();
    let starts: Vec<_> = calls(&player)
        .into_iter()
        .filter(|(action, _)| action == "start")
        .collect();
    assert_eq!(starts, [("start".to_owned(), package.clone())]);

    // A third, independent controller on either profile is routed to the winner's package.
    for profile in [&player.profile, &r2_profile] {
        let third = Controller::spawn(profile, "status", player.dir.join("third.jsonl"));
        assert_eq!(third.result("status")["report"]["state"], "running");
        third.finish();
    }
    assert!(calls(&player).iter().all(|(_, cwd)| cwd == &package));

    assert_eq!(stop_in_process(&player.profile).state, WorkerState::Stopped);
    for controller in [legacy, r2] {
        controller.finish();
    }
    assert_eq!(record(&player)["state"], "stopped");
}

#[test]
fn a_controller_that_cannot_get_the_run_refuses_busy_and_writes_nothing() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-busy", &rpc, WALLET);
    fs::create_dir_all(run_directory(&player)).unwrap();
    let holder = LockHolder::hold(&run_directory(&player).join("run-record.lock"));
    let started = Instant::now();
    let blocked = Controller::spawn(&player.profile, "start", player.dir.join("busy.jsonl"));
    let outcome = blocked.outcome("start");
    assert_eq!(outcome["event"], "refused");
    assert_eq!(outcome["reason"], "run_busy");
    assert!(
        started.elapsed() >= Duration::from_secs(4),
        "it waited for the run first"
    );
    assert!(!record_path(&player).exists());
    assert!(stub_calls(&player).is_empty());
    blocked.finish();
    holder.release();
}

#[test]
fn a_controller_that_dies_holding_the_run_releases_it_and_its_temporaries_are_swept() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-crash", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    let run = run_directory(&player);
    fs::create_dir_all(&run).unwrap();
    // A writer that died mid-write left its unique temporary behind.
    let stale = run.join(".run-record.json.00000001deadbeef.tmp");
    fs::write(&stale, "{\"version\":").unwrap();
    let holder = LockHolder::hold(&run.join("run-record.lock"));
    let waiting = Controller::spawn(&player.profile, "start", player.dir.join("after.jsonl"));
    waiting.wait_for(SETTLE, |e| e["event"] == "opened");
    thread::sleep(Duration::from_millis(300));
    holder.crash();
    assert_eq!(waiting.outcome("start")["event"], "requested");
    wait_until(SETTLE, "the worker", || stub_running(&player.worker));
    assert_eq!(record(&player)["state"], "active");
    assert!(
        !stale.exists(),
        "the dead writer's temporary was swept under the lock"
    );
    let leftovers: Vec<_> = fs::read_dir(&run)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    let mode = fs::metadata(record_path(&player))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);

    // The controller itself is killed outright: its worker and record survive it, and any
    // other controller stops the run through the record.
    signal(waiting.pid(), "KILL");
    drop(waiting);
    assert!(stub_running(&player.worker));
    assert_eq!(
        stop_in_process(&player.profile).reason.as_deref(),
        Some("stop_requested")
    );
    assert_eq!(record(&player)["state"], "stopped");
}

#[test]
fn a_late_exit_of_an_older_launch_never_settles_a_newer_run() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-stale-exit", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());

    // Controller A launches worker W1, then is frozen before it can collect W1's exit.
    let first = Controller::spawn(&player.profile, "start", player.dir.join("first.jsonl"));
    assert_eq!(first.outcome("start")["event"], "requested");
    wait_until(SETTLE, "W1", || stub_running(&player.worker));
    let first_record = fs::read(record_path(&player)).unwrap();
    signal(first.pid(), "STOP");

    // W1 ends (its stop request, no controller involved); its exit waits on frozen A.
    fs::write(player.worker.join("state/stop-request-v1.json"), "{}").unwrap();
    wait_until(SETTLE, "W1 to end", || !stub_running(&player.worker));

    // Controller B starts the same package again: a new launch, worker W2.
    let second = Controller::spawn(&player.profile, "start", player.dir.join("second.jsonl"));
    assert_eq!(second.outcome("start")["event"], "requested");
    wait_until(SETTLE, "W2", || stub_running(&player.worker));
    let second_record = fs::read(record_path(&player)).unwrap();
    assert_ne!(second_record, first_record, "a new launch is a new record");

    // A thaws, collects W1's `stopped` exit (its own document, not W2's) and must leave
    // W2's run alone.
    signal(first.pid(), "CONT");
    let exit = first.finish();
    assert_eq!(exit["launches"]["start"]["state"], "stopped", "{exit}");
    assert_eq!(exit["launches"]["start"]["reason"], "stop_requested");
    assert_eq!(fs::read(record_path(&player)).unwrap(), second_record);
    assert_eq!(record(&player)["state"], "active");
    assert!(stub_running(&player.worker));
    let third = Controller::spawn(&player.profile, "status", player.dir.join("third.jsonl"));
    assert_eq!(third.result("status")["report"]["state"], "running");
    third.finish();

    // B's own stop, through B, settles its run.
    second.finish();
    assert_eq!(stop_in_process(&player.profile).state, WorkerState::Stopped);
    assert_eq!(record(&player)["state"], "stopped");
}

// ---------------------------------------------------------------------------------------
// Finding 1: stop under a corrupt record.

#[test]
fn stop_under_a_corrupt_record_ends_only_the_worker_this_controller_started() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-corrupt-stop", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    let owner = Controller::spawn(
        &player.profile,
        "start,stop",
        player.dir.join("owner.jsonl"),
    );
    assert_eq!(owner.outcome("start")["event"], "requested");
    wait_until(SETTLE, "the worker", || stub_running(&player.worker));
    let pid = fs::read_to_string(player.worker.join("state/stub-running.pid")).unwrap();

    // The record becomes unreadable while the worker runs.
    fs::write(record_path(&player), "{ corrupt").unwrap();
    let before = stub_calls(&player).len();

    // A controller that did not start the worker refuses, and runs nothing.
    let other = Controller::spawn(&player.profile, "stop", player.dir.join("other.jsonl"));
    let refused = other.outcome("stop");
    assert_eq!(refused["event"], "refused");
    assert_eq!(refused["reason"], "run_record_invalid");
    other.finish();
    assert!(stub_running(&player.worker));

    // The controller that started it signals that worker, and only it: no package runs.
    owner.go(1);
    assert_eq!(owner.outcome("stop")["event"], "requested");
    let stopped = owner.result("stop");
    assert_eq!(stopped["report"]["state"], "stopped", "{stopped}");
    assert_eq!(stopped["report"]["reason"], "started_worker_signalled");
    assert!(stopped["report"]["detail"]
        .as_str()
        .unwrap()
        .contains("run_record_invalid"));
    assert!(!stub_running(&player.worker));
    assert!(!Path::new(&format!("/proc/{}", pid.trim())).exists());
    let exit = owner.finish();
    assert_eq!(exit["launches"]["start"]["state"], "stopped", "{exit}");
    assert_eq!(exit["alive"], false);
    assert_eq!(stub_calls(&player).len(), before, "no worker command ran");
    assert_eq!(
        fs::read_to_string(record_path(&player)).unwrap(),
        "{ corrupt",
        "the untrusted record is left for the player"
    );
}

#[test]
fn stop_without_a_started_worker_still_refuses_a_corrupt_record() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-corrupt-idle", &rpc, WALLET);
    fs::create_dir_all(run_directory(&player)).unwrap();
    fs::write(record_path(&player), "[]").unwrap();
    let mut mine = open(&player.profile);
    assert_eq!(
        mine.request(MineCommand::Stop).unwrap_err().reason,
        "run_record_invalid"
    );
    assert_eq!(mine.pending(), None);
    assert!(stub_calls(&player).is_empty());
}

// ---------------------------------------------------------------------------------------
// Finding 3: a refusal may follow a durable effect.

/// A synthetic worker whose `start` writes into the state root and then prints `refused`;
/// every other command is the stub worker's.
fn effect_then_refuse(player: &Player) -> PathBuf {
    let node = player.dir.join("synthetic-worker");
    let state = player.worker.join("state");
    let script = format!(
        "#!/bin/sh\n\
         if [ \"$4\" = start ]; then\n\
           mkdir -p '{state}' && printf effect > '{state}/effect-marker'\n\
           printf '%s\\n' '{{\"version\":1,\"status\":\"refused\",\"reason\":\"synthetic_after_effect\"}}'\n\
           exit 2\n\
         fi\n\
         exec '{stub}' \"$@\"\n",
        state = state.display(),
        stub = stub_node().display(),
    );
    fs::write(&node, script).unwrap();
    fs::set_permissions(&node, fs::Permissions::from_mode(0o700)).unwrap();
    node
}

fn launch_exit(mine: &mut Mine, command: MineCommand) -> craps_terminal::mine::WorkerReport {
    settle(mine, SETTLE, |mine| {
        !mine.started_alive() && mine.pending().is_none()
    });
    mine.result(command).unwrap().clone()
}

#[test]
fn a_refusal_after_a_durable_effect_keeps_the_first_run_bound() {
    // Repaired from an interrupted worker's unrun draft: the same scenario, made runnable.
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-post-effect-first", &rpc, WALLET);
    let node = effect_then_refuse(&player);
    set_profile(&player, "node", Some(json!(node)));
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    let mut mine = open(&player.profile);
    mine.request(MineCommand::Start).unwrap();
    let refused = launch_exit(&mut mine, MineCommand::Start);
    assert_eq!(refused.state, WorkerState::Refused);
    assert_eq!(refused.reason.as_deref(), Some("synthetic_after_effect"));
    assert_eq!(
        fs::read(player.worker.join("state/effect-marker")).unwrap(),
        b"effect"
    );
    assert_eq!(record(&player)["layout"], "r2-monorepo");
    assert_eq!(
        record(&player)["state"],
        "active",
        "refused does not prove no effect"
    );
}

#[test]
fn a_refusal_after_a_durable_effect_never_hands_the_run_back_to_another_package() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-post-effect-rebind", &rpc, WALLET);
    // A finished legacy run: stopped, so an r2 start may take the run directory.
    let mut legacy = open(&player.profile);
    legacy.request(MineCommand::Start).unwrap();
    wait_until(SETTLE, "legacy worker", || stub_running(&player.worker));
    legacy.request(MineCommand::Stop).unwrap();
    launch_exit(&mut legacy, MineCommand::Start);
    assert_eq!(record(&player)["state"], "stopped");
    let stopped_legacy = fs::read(record_path(&player)).unwrap();

    let node = effect_then_refuse(&player);
    let r2_profile = profile_variant(
        &player,
        "mine-r2.json",
        &[("layout", json!("r2-monorepo")), ("node", json!(node))],
    );
    let r2 = Controller::spawn(&r2_profile, "start", player.dir.join("r2.jsonl"));
    assert_eq!(r2.outcome("start")["event"], "requested");
    let exit = r2.finish();
    assert_eq!(exit["launches"]["start"]["state"], "refused", "{exit}");
    assert!(player.worker.join("state/effect-marker").exists());
    assert_ne!(fs::read(record_path(&player)).unwrap(), stopped_legacy);
    assert_eq!(record(&player)["layout"], "r2-monorepo");
    assert_eq!(record(&player)["state"], "active");

    // The legacy profile may not start over it, and its status goes to the r2 package.
    let before = stub_calls(&player).len();
    let mut legacy = open(&player.profile);
    assert_eq!(
        legacy.request(MineCommand::Start).unwrap_err().reason,
        "run_layout_conflict"
    );
    assert_eq!(stub_calls(&player).len(), before);
    let r2_dir = fs::canonicalize(player.dir.join("checkout").join(R2)).unwrap();
    legacy.request(MineCommand::Status).unwrap();
    settle(&mut legacy, SETTLE, |mine| mine.pending().is_none());
    assert_eq!(
        calls(&player)[before..],
        [("status".to_owned(), r2_dir.clone())]
    );

    // The explicit recovery: a stop routed to the r2 package settles it.
    let stopped = stop_in_process(&player.profile);
    assert_eq!(stopped.state, WorkerState::Stopped);
    let after: Vec<_> = calls(&player)[before + 1..]
        .iter()
        .filter(|(action, _)| action != "status")
        .cloned()
        .collect();
    assert_eq!(after, [("stop".to_owned(), r2_dir)]);
    assert_eq!(record(&player)["state"], "stopped");
    assert_eq!(record(&player)["layout"], "r2-monorepo");
}

#[test]
fn only_a_launch_that_never_spawned_restores_the_earlier_record() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-spawn-failure", &rpc, WALLET);
    fs::create_dir_all(run_directory(&player)).unwrap();
    let earlier = json!({ "version": 1, "layout": "legacy",
        "checkout": player.dir.join("checkout"),
        "workerDirectory": player.dir.join("checkout/solana"),
        "node": stub_node(), "config": player.worker.join("worker.json"),
        "state": "stopped" })
    .to_string();
    fs::write(record_path(&player), &earlier).unwrap();
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    set_profile(
        &player,
        "node",
        Some(json!(player.dir.join("no-such-node"))),
    );
    let mut mine = open(&player.profile);
    mine.request(MineCommand::Start).unwrap();
    assert_eq!(
        mine.result(MineCommand::Start).unwrap().reason.as_deref(),
        Some("worker_unavailable")
    );
    assert_eq!(fs::read_to_string(record_path(&player)).unwrap(), earlier);
}

// ---------------------------------------------------------------------------------------
// Finding 4: run directory and config changes.

#[test]
fn a_changed_run_directory_refuses_while_the_anchored_run_is_active() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-moved", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    let owner = Controller::spawn(&player.profile, "start", player.dir.join("owner.jsonl"));
    assert_eq!(owner.outcome("start")["event"], "requested");
    wait_until(SETTLE, "the worker", || stub_running(&player.worker));
    owner.finish();

    // The player points the profile at another run directory (and the r2 layout).
    let moved = profile_variant(
        &player,
        "mine-moved.json",
        &[
            ("runDirectory", json!("elsewhere")),
            ("layout", json!("r2-monorepo")),
        ],
    );
    let before = stub_calls(&player).len();
    let recorded = fs::read(record_path(&player)).unwrap();
    for word in ["status", "stop", "start", "resume"] {
        let controller = Controller::spawn(&moved, word, player.dir.join("moved.jsonl"));
        let outcome = controller.outcome(word);
        assert_eq!(outcome["event"], "refused", "{word}: {outcome}");
        assert_eq!(outcome["reason"], "run_moved", "{word}");
        assert!(outcome["detail"]
            .as_str()
            .unwrap()
            .contains(run_directory(&player).to_str().unwrap()));
        controller.finish();
    }
    assert_eq!(stub_calls(&player).len(), before, "nothing ran");
    assert!(!player.dir.join("elsewhere/run-record.json").exists());
    assert_eq!(fs::read(record_path(&player)).unwrap(), recorded);
    assert!(stub_running(&player.worker));
    // What made the run discoverable: the config's anchor names its run directory.
    let anchor: Value = serde_json::from_str(
        &fs::read_to_string(player.worker.join("worker.json.mine-anchor")).unwrap(),
    )
    .unwrap();
    assert_eq!(anchor["runDirectory"], json!(run_directory(&player)));
    assert_eq!(anchor["launch"], record(&player)["launch"]);

    // Pointed back, the run is found and stopped in its own package; then the new run
    // directory may start, and the anchor follows it.
    assert_eq!(stop_in_process(&player.profile).state, WorkerState::Stopped);
    assert_eq!(record(&player)["state"], "stopped");
    let mut moved_mine = open(&moved);
    moved_mine.request(MineCommand::Start).unwrap();
    wait_until(SETTLE, "the moved run", || stub_running(&player.worker));
    let anchor: Value = serde_json::from_str(
        &fs::read_to_string(player.worker.join("worker.json.mine-anchor")).unwrap(),
    )
    .unwrap();
    assert_eq!(anchor["runDirectory"], json!(player.dir.join("elsewhere")));
    // And the original run directory is now the one refused.
    let mut back = open(&player.profile);
    assert_eq!(
        back.request(MineCommand::Status).unwrap_err().reason,
        "run_moved"
    );
    moved_mine.request(MineCommand::Stop).unwrap();
    launch_exit(&mut moved_mine, MineCommand::Start);
    let moved_record: Value = serde_json::from_str(
        &fs::read_to_string(player.dir.join("elsewhere/run-record.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(moved_record["state"], "stopped");
    back.request(MineCommand::Status).unwrap();
}

#[test]
fn an_unreadable_anchor_refuses_every_command_and_runs_nothing() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-anchor-invalid", &rpc, WALLET);
    let config = player.worker.join("worker.json");
    for (name, bytes, reason) in [
        ("garbage", "not json".to_owned(), "run_anchor_invalid"),
        (
            "other-config",
            json!({ "version": 1, "config": player.dir.join("other.json"),
                    "runDirectory": run_directory(&player), "launch": "ab" })
            .to_string(),
            "run_anchor_invalid",
        ),
        (
            // A well-formed anchor whose run directory's record was removed by hand.
            "record-removed",
            json!({ "version": 1, "config": config,
                    "runDirectory": player.dir.join("gone"), "launch": "ab" })
            .to_string(),
            "run_owner_ambiguous",
        ),
    ] {
        fs::write(player.worker.join("worker.json.mine-anchor"), bytes).unwrap();
        let mut mine = open(&player.profile);
        for command in [
            MineCommand::Status,
            MineCommand::Stop,
            MineCommand::Start,
            MineCommand::Resume,
        ] {
            assert_eq!(
                mine.request(command).unwrap_err().reason,
                reason,
                "{name} {command:?}"
            );
        }
    }
    assert!(stub_calls(&player).is_empty());
    assert!(!record_path(&player).exists());
}

#[test]
fn a_changed_config_neither_drives_nor_releases_the_active_run() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-config-change", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    let owner = Controller::spawn(&player.profile, "start", player.dir.join("owner.jsonl"));
    assert_eq!(owner.outcome("start")["event"], "requested");
    wait_until(SETTLE, "the worker", || stub_running(&player.worker));
    owner.finish();
    let recorded = fs::read(record_path(&player)).unwrap();

    // Another config with the same contents, in the same run directory.
    let other = player.dir.join("worker-copy");
    fs::create_dir_all(&other).unwrap();
    for name in ["worker.json", "deployment.json", "id.json"] {
        fs::copy(player.worker.join(name), other.join(name)).unwrap();
    }
    fs::set_permissions(other.join("id.json"), fs::Permissions::from_mode(0o600)).unwrap();
    let changed = profile_variant(
        &player,
        "mine-changed.json",
        &[("config", json!("worker-copy/worker.json"))],
    );
    for word in ["status", "stop", "start", "resume"] {
        let controller = Controller::spawn(&changed, word, player.dir.join("changed.jsonl"));
        let outcome = controller.outcome(word);
        assert_eq!(
            outcome["reason"], "run_owner_ambiguous",
            "{word}: {outcome}"
        );
        controller.finish();
    }
    assert!(
        !other.join("stub-calls.jsonl").exists(),
        "nothing ran under it"
    );
    assert_eq!(fs::read(record_path(&player)).unwrap(), recorded);
    assert!(stub_running(&player.worker));
    assert_eq!(stop_in_process(&player.profile).state, WorkerState::Stopped);
}

#[test]
fn a_config_directory_that_cannot_hold_the_anchor_refuses_a_launch() {
    let rpc = StubRpc::start(0);
    let player = stub_player("safety-anchor-unwritable", &rpc, WALLET);
    // The stub logs its calls beside the config; with that directory read-only the stub
    // could not run, which is fine: nothing may run.
    struct Writable(PathBuf);
    impl Drop for Writable {
        // Restored pass or fail, so the scratch directory can always be removed.
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
        }
    }
    let _restore = Writable(player.worker.clone());
    fs::set_permissions(&player.worker, fs::Permissions::from_mode(0o500)).unwrap();
    let mut mine = open(&player.profile);
    let refused = mine.request(MineCommand::Start);
    assert_eq!(refused.unwrap_err().reason, "run_anchor_unwritable");
    assert!(!mine.started_alive());
    assert!(!record_path(&player).exists());
    assert!(stub_calls(&player).is_empty());
}
