//! The explicitly selected worker layout (legacy checkout or r2 monorepo) and the run record
//! that keeps every command of one run on the layout it started with, across controller
//! restarts and profile switches. Driven against the stub worker only: no node, no miner,
//! no chain.
mod mine_support;

use craps_terminal::mine::{Mine, MineCommand, MineProfile, MineSourceLayout, WorkerState};
use mine_support::*;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const SETTLE: Duration = Duration::from_secs(20);
const R2: &str = "components/coremine/solana-r2";

fn legacy_dir(player: &Player) -> PathBuf {
    player.dir.join("checkout/solana")
}

fn r2_dir(player: &Player) -> PathBuf {
    player.dir.join("checkout").join(R2)
}

fn open(player: &Player) -> Mine {
    Mine::open(MineProfile::load(&player.profile).unwrap())
}

/// Every stub call as (action, cwd), checking each argv is exactly the pinned command.
fn actions(player: &Player) -> Vec<(String, PathBuf)> {
    let config = player.worker.join("worker.json");
    stub_calls(player)
        .iter()
        .map(|call| {
            let argv: Vec<&str> = call["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            assert_eq!(argv.len(), 6, "{call}");
            assert_eq!(&argv[..3], ["--import", "tsx", "client/worker.ts"]);
            assert_eq!(&argv[4..], ["--config", config.to_str().unwrap()]);
            (
                argv[3].to_owned(),
                fs::canonicalize(call["cwd"].as_str().unwrap()).unwrap(),
            )
        })
        .collect()
}

/// The calls other than `status`, which the Mine also makes on its own after each finished
/// command; their cwd is checked separately.
fn commands(seen: &[(String, PathBuf)]) -> Vec<&str> {
    seen.iter()
        .map(|(a, _)| a.as_str())
        .filter(|a| *a != "status")
        .collect()
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap()
}

#[test]
fn a_profile_selects_its_layout_explicitly_and_defaults_to_legacy() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-profile", &rpc, WALLET);
    assert_eq!(
        MineProfile::load(&player.profile).unwrap().layout,
        MineSourceLayout::LegacyCheckout
    );
    set_profile(&player, "layout", Some(json!("legacy")));
    assert_eq!(
        MineProfile::load(&player.profile).unwrap().layout,
        MineSourceLayout::LegacyCheckout
    );
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    assert_eq!(
        MineProfile::load(&player.profile).unwrap().layout,
        MineSourceLayout::EdgeMonorepo
    );
    for word in [
        json!("monorepo"),
        json!("R2-MONOREPO"),
        json!(""),
        json!(2),
        Value::Null,
    ] {
        set_profile(&player, "layout", Some(word.clone()));
        assert_eq!(
            MineProfile::load(&player.profile).unwrap_err().reason,
            "profile_invalid",
            "{word}"
        );
    }
}

/// Stops any stub worker still holding `worker`'s state root when a test ends, pass or fail,
/// through the stub's own stop request file (no Mine involved).
struct Reap(PathBuf);
impl Drop for Reap {
    fn drop(&mut self) {
        if stub_running(&self.0) {
            let _ = fs::write(self.0.join("state/stop-request-v1.json"), "{}");
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while stub_running(&self.0) && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

fn stub_pid(player: &Player) -> String {
    fs::read_to_string(player.worker.join("state/stub-running.pid")).unwrap()
}

fn record_path(player: &Player) -> PathBuf {
    player.dir.join("mine-run/run-record.json")
}

fn record(player: &Player) -> Value {
    serde_json::from_str(&fs::read_to_string(record_path(player)).unwrap()).unwrap()
}

/// A record without its launch id, which every launch writes anew.
fn without_launch(mut record: Value) -> Value {
    record.as_object_mut().unwrap().remove("launch");
    record
}

/// A fresh `status` read; returns its report.
fn status(mine: &mut Mine) -> craps_terminal::mine::WorkerReport {
    settle(mine, SETTLE, |mine| mine.pending().is_none());
    mine.request(MineCommand::Status).unwrap();
    settle(mine, SETTLE, |mine| mine.pending().is_none());
    mine.status().unwrap().clone()
}

/// A `stop` run to completion; returns its report.
fn stop(mine: &mut Mine) -> craps_terminal::mine::WorkerReport {
    settle(mine, SETTLE, |mine| mine.pending().is_none());
    mine.request(MineCommand::Stop).unwrap();
    settle(mine, SETTLE, |mine| mine.pending().is_none());
    mine.result(MineCommand::Stop).unwrap().clone()
}

/// Starts (or resumes) and waits until the stub worker holds the state root.
fn launch(mine: &mut Mine, player: &Player, command: MineCommand) {
    mine.request(command).unwrap();
    settle(mine, SETTLE, |mine| {
        stub_running(&player.worker) || !mine.started_alive()
    });
    assert!(stub_running(&player.worker), "{:?}", mine.result(command));
}

/// Waits until a launch this Mine made has exited and been collected.
fn launch_exit(mine: &mut Mine, command: MineCommand) -> craps_terminal::mine::WorkerReport {
    settle(mine, SETTLE, |mine| {
        !mine.started_alive() && mine.pending().is_none()
    });
    mine.result(command).unwrap().clone()
}

#[test]
fn each_layout_runs_every_command_in_its_own_package_with_the_pinned_argv() {
    for (word, layout) in [
        ("legacy", MineSourceLayout::LegacyCheckout),
        ("r2-monorepo", MineSourceLayout::EdgeMonorepo),
    ] {
        let rpc = StubRpc::start(0);
        let player = stub_player(&format!("layout-each-{word}"), &rpc, WALLET);
        let _reap = Reap(player.worker.clone());
        set_profile(&player, "layout", Some(json!(word)));
        let expected = canonical(&match layout {
            MineSourceLayout::LegacyCheckout => legacy_dir(&player),
            MineSourceLayout::EdgeMonorepo => r2_dir(&player),
        });
        let mut mine = open(&player);
        assert_eq!(status(&mut mine).reason.as_deref(), Some("no_worker_state"));
        launch(&mut mine, &player, MineCommand::Start);
        assert_eq!(status(&mut mine).state, WorkerState::Running);
        assert_eq!(mine.run_layout(), Some(layout));
        let recorded = record(&player);
        assert_eq!(recorded["layout"], word);
        assert_eq!(recorded["state"], "active");
        assert_eq!(
            Path::new(recorded["workerDirectory"].as_str().unwrap()),
            match layout {
                MineSourceLayout::LegacyCheckout => legacy_dir(&player),
                MineSourceLayout::EdgeMonorepo => r2_dir(&player),
            }
        );
        assert_eq!(stop(&mut mine).reason.as_deref(), Some("stop_requested"));
        assert!(!stub_running(&player.worker));
        launch_exit(&mut mine, MineCommand::Start);
        launch(&mut mine, &player, MineCommand::Resume);
        assert_eq!(stop(&mut mine).state, WorkerState::Stopped);
        launch_exit(&mut mine, MineCommand::Resume);
        assert_eq!(record(&player)["state"], "stopped");

        let seen = actions(&player);
        for (action, cwd) in &seen {
            assert_eq!(cwd, &expected, "{word} {action}");
        }
        let names: Vec<&str> = seen.iter().map(|(a, _)| a.as_str()).collect();
        for action in ["start", "resume", "status", "stop"] {
            assert!(names.contains(&action), "{word}: {names:?}");
        }
        // The record is private to the player.
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(record_path(&player))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

#[test]
fn a_restarted_controller_on_a_switched_profile_keeps_the_running_legacy_run() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-switch", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    let legacy = canonical(&legacy_dir(&player));
    let r2 = canonical(&r2_dir(&player));

    // Controller A: the default (legacy) profile starts a run, then the process "exits".
    let mut first = open(&player);
    launch(&mut first, &player, MineCommand::Start);
    let pid = stub_pid(&player);
    drop(first);

    // The player switches the profile to the r2 monorepo; controller B starts fresh.
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    let before = stub_calls(&player).len();
    let mut second = open(&player);
    assert_eq!(second.profile().layout, MineSourceLayout::EdgeMonorepo);
    assert_eq!(status(&mut second).state, WorkerState::Running);
    assert_eq!(second.run_layout(), Some(MineSourceLayout::LegacyCheckout));
    assert_eq!(
        actions(&player)[before..],
        [("status".to_owned(), legacy.clone())]
    );

    // Start from the r2 package would take another package's run: refused, nothing runs.
    let refused = second.request(MineCommand::Start).unwrap_err();
    assert_eq!(refused.reason, "run_layout_conflict");
    assert!(refused.detail.contains("legacy"), "{}", refused.detail);
    assert_eq!(stub_calls(&player).len(), before + 1);
    assert!(!second.started_alive());

    // Resume belongs to the recorded run, so it goes to the legacy package, where the
    // worker's own lock refuses it. A refusal does not prove the worker did nothing, so the
    // run stays bound, active, to the same legacy package (under the resume's launch).
    let recorded = without_launch(record(&player));
    second.request(MineCommand::Resume).unwrap();
    let resumed = launch_exit(&mut second, MineCommand::Resume);
    assert_eq!(resumed.reason.as_deref(), Some("state_root_locked"));
    assert_eq!(without_launch(record(&player)), recorded);
    assert_eq!(record(&player)["state"], "active");
    assert_eq!(stub_pid(&player), pid, "the legacy worker was not touched");
    assert!(stub_running(&player.worker));

    // Stop reaches the legacy worker, which ends; the run is now recorded stopped.
    assert_eq!(stop(&mut second).reason.as_deref(), Some("stop_requested"));
    assert!(!stub_running(&player.worker));
    assert_eq!(record(&player)["state"], "stopped");
    assert_eq!(record(&player)["layout"], "legacy");
    assert!(actions(&player)[before..]
        .iter()
        .all(|(_, cwd)| cwd == &legacy));

    // Only now may the r2 profile start a new run, in the r2 package.
    let before = stub_calls(&player).len();
    launch(&mut second, &player, MineCommand::Start);
    assert_eq!(record(&player)["layout"], "r2-monorepo");
    assert_eq!(record(&player)["state"], "active");
    drop(second);

    // Back to legacy, another restart: the r2 run keeps its package for every command.
    set_profile(&player, "layout", None);
    let mut third = open(&player);
    assert_eq!(status(&mut third).state, WorkerState::Running);
    assert_eq!(
        third.request(MineCommand::Start).unwrap_err().reason,
        "run_layout_conflict"
    );
    assert_eq!(stop(&mut third).reason.as_deref(), Some("stop_requested"));
    let seen = actions(&player)[before..].to_vec();
    assert_eq!(commands(&seen), ["start", "stop"]);
    assert!(seen.iter().any(|(a, _)| a == "status"));
    assert!(seen.iter().all(|(_, cwd)| cwd == &r2), "{seen:?}");
}

#[test]
fn a_recorded_run_keeps_its_checkout_and_node_when_the_profile_names_others() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-checkout-switch", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    // A separate EDGE checkout for the r2 profile, and a node that does not exist.
    let edge = player.dir.join("edge");
    fs::create_dir_all(edge.join(R2)).unwrap();
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    set_profile(&player, "checkout", Some(json!("edge")));
    let mut mine = open(&player);
    launch(&mut mine, &player, MineCommand::Start);
    drop(mine);

    set_profile(&player, "layout", None);
    set_profile(&player, "checkout", Some(json!("checkout")));
    set_profile(&player, "node", Some(json!("no-such-node")));
    let before = stub_calls(&player).len();
    let mut mine = open(&player);
    assert_eq!(status(&mut mine).state, WorkerState::Running);
    assert_eq!(stop(&mut mine).state, WorkerState::Stopped);
    let seen = actions(&player)[before..].to_vec();
    assert_eq!(commands(&seen), ["stop"]);
    assert!(seen
        .iter()
        .all(|(_, cwd)| cwd == &canonical(&edge.join(R2))));
    // A new run is the profile's: its (missing) node fails to launch and is reported.
    mine.request(MineCommand::Start).unwrap();
    assert_eq!(
        mine.result(MineCommand::Start).unwrap().reason.as_deref(),
        Some("worker_unavailable")
    );
}

/// The files a controller from before run records leaves while its legacy worker runs:
/// `last-start.json` (stdout) and `worker.log`, and no record.
fn unrecorded_legacy_worker(player: &Player) -> std::process::Child {
    use std::os::unix::process::CommandExt;
    let run = player.dir.join("mine-run");
    fs::create_dir_all(&run).unwrap();
    let child = std::process::Command::new(stub_node())
        .args(["--import", "tsx", "client/worker.ts", "start", "--config"])
        .arg(player.worker.join("worker.json"))
        .current_dir(legacy_dir(player))
        .stdin(std::process::Stdio::null())
        .stdout(fs::File::create(run.join("last-start.json")).unwrap())
        .stderr(fs::File::create(run.join("worker.log")).unwrap())
        .process_group(0)
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + SETTLE;
    while !stub_running(&player.worker) {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    child
}

#[test]
fn an_unrecorded_legacy_worker_is_refused_to_r2_and_adopted_by_legacy() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-unrecorded", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    let mut old = unrecorded_legacy_worker(&player);
    let pid = stub_pid(&player);
    assert!(!record_path(&player).exists());

    // Under r2, who owns it cannot be told: every command is refused, nothing runs.
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    let before = stub_calls(&player).len();
    let mut mine = open(&player);
    for command in [
        MineCommand::Status,
        MineCommand::Stop,
        MineCommand::Start,
        MineCommand::Resume,
    ] {
        let refused = mine.request(command).unwrap_err();
        assert_eq!(refused.reason, "run_owner_ambiguous", "{command:?}");
        assert!(refused.detail.contains("legacy"), "{}", refused.detail);
    }
    assert_eq!(mine.pending(), None);
    assert!(!mine.started_alive());
    std::thread::sleep(Duration::from_millis(300));
    mine.poll();
    assert_eq!(stub_calls(&player).len(), before, "no command ran");
    assert!(!record_path(&player).exists(), "a refusal writes nothing");
    assert_eq!(stub_pid(&player), pid);
    assert!(stub_running(&player.worker));
    assert!(old.try_wait().unwrap().is_none());

    // A legacy profile drives it as before records existed; its stop adopts the run.
    set_profile(&player, "layout", Some(json!("legacy")));
    let mut mine = open(&player);
    assert_eq!(status(&mut mine).state, WorkerState::Running);
    assert!(!record_path(&player).exists(), "status writes nothing");
    assert_eq!(stop(&mut mine).reason.as_deref(), Some("stop_requested"));
    assert!(old.wait().unwrap().success());
    assert_eq!(record(&player)["layout"], "legacy");
    assert_eq!(record(&player)["state"], "stopped");
    let legacy = canonical(&legacy_dir(&player));
    assert!(actions(&player)[before..]
        .iter()
        .all(|(_, cwd)| cwd == &legacy));

    // Adopted and stopped, the run directory may now start an r2 run.
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    let mut mine = open(&player);
    launch(&mut mine, &player, MineCommand::Start);
    assert_eq!(
        actions(&player).last().unwrap(),
        &("start".to_owned(), canonical(&r2_dir(&player)))
    );
    assert_eq!(stop(&mut mine).state, WorkerState::Stopped);
}

#[test]
fn an_unrecorded_legacy_worker_started_again_by_legacy_stays_owned_by_legacy() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-unrecorded-start", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    let mut old = unrecorded_legacy_worker(&player);
    let pid = stub_pid(&player);
    // A legacy start over a running unrecorded worker: the worker refuses (its lock), and
    // the run stays active under legacy, so r2 still cannot take it.
    let mut mine = open(&player);
    mine.request(MineCommand::Start).unwrap();
    let started = launch_exit(&mut mine, MineCommand::Start);
    assert_eq!(started.reason.as_deref(), Some("state_root_locked"));
    assert_eq!(record(&player)["layout"], "legacy");
    assert_eq!(record(&player)["state"], "active");
    assert_eq!(stub_pid(&player), pid);
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    let mut r2 = open(&player);
    assert_eq!(
        r2.request(MineCommand::Start).unwrap_err().reason,
        "run_layout_conflict"
    );
    // r2's stop goes to the run's recorded legacy package and ends the original worker.
    assert_eq!(stop(&mut r2).reason.as_deref(), Some("stop_requested"));
    assert!(old.wait().unwrap().success());
    assert_eq!(record(&player)["state"], "stopped");
}

#[test]
fn an_unreadable_run_record_refuses_every_command_and_runs_nothing() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-invalid-record", &rpc, WALLET);
    let run = player.dir.join("mine-run");
    let good = |player: &Player| {
        json!({ "version": 1, "layout": "legacy",
            "checkout": player.dir.join("checkout"),
            "workerDirectory": legacy_dir(player),
            "node": stub_node(), "config": player.worker.join("worker.json"),
            "state": "stopped" })
    };
    type Make = Box<dyn Fn(&Path)>;
    let mut cases: Vec<(&str, Make)> = Vec::new();
    let with = |key: &'static str, value: Value| {
        let mut record = good(&player);
        record[key] = value;
        record.to_string()
    };
    for (name, text) in [
        ("not-json", "{".to_owned()),
        ("version-2", with("version", json!(2))),
        ("unknown-layout", with("layout", json!("r3"))),
        ("unknown-state", with("state", json!("paused"))),
        (
            "moved-package",
            with("workerDirectory", json!(r2_dir(&player))),
        ),
        ("unknown-field", with("pid", json!(1))),
        ("empty", String::new()),
    ] {
        cases.push((
            name,
            Box::new(move |path: &Path| fs::write(path, &text).unwrap()),
        ));
    }
    let target = player.dir.join("elsewhere.json");
    fs::write(&target, good(&player).to_string()).unwrap();
    cases.push((
        "symlink",
        Box::new(move |path: &Path| std::os::unix::fs::symlink(&target, path).unwrap()),
    ));
    cases.push((
        "directory",
        Box::new(|path: &Path| fs::create_dir(path).unwrap()),
    ));

    // The valid baseline is accepted, so each refusal is about its own change.
    fs::create_dir_all(&run).unwrap();
    fs::write(record_path(&player), good(&player).to_string()).unwrap();
    let mut mine = open(&player);
    assert_eq!(status(&mut mine).reason.as_deref(), Some("no_worker_state"));
    let before = stub_calls(&player).len();

    for (name, make) in cases {
        let path = record_path(&player);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&path);
        make(&path);
        let mut mine = open(&player);
        for command in [
            MineCommand::Status,
            MineCommand::Stop,
            MineCommand::Start,
            MineCommand::Resume,
        ] {
            assert_eq!(
                mine.request(command).unwrap_err().reason,
                "run_record_invalid",
                "{name} {command:?}"
            );
        }
        assert!(!mine.started_alive());
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(stub_calls(&player).len(), before);
}

#[test]
fn an_active_run_of_another_config_is_ambiguous_and_a_stopped_one_is_not() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-other-config", &rpc, WALLET);
    let run = player.dir.join("mine-run");
    fs::create_dir_all(&run).unwrap();
    let other = |state: &str| {
        json!({ "version": 1, "layout": "r2-monorepo",
            "checkout": player.dir.join("checkout"), "workerDirectory": r2_dir(&player),
            "node": stub_node(), "config": player.dir.join("other/worker.json"),
            "state": state })
        .to_string()
    };
    fs::write(record_path(&player), other("active")).unwrap();
    let mut mine = open(&player);
    for command in [
        MineCommand::Status,
        MineCommand::Stop,
        MineCommand::Start,
        MineCommand::Resume,
    ] {
        assert_eq!(
            mine.request(command).unwrap_err().reason,
            "run_owner_ambiguous",
            "{command:?}"
        );
    }
    assert!(stub_calls(&player).is_empty());

    fs::write(record_path(&player), other("stopped")).unwrap();
    let mut mine = open(&player);
    assert_eq!(status(&mut mine).reason.as_deref(), Some("no_worker_state"));
    assert_eq!(
        actions(&player),
        [("status".to_owned(), canonical(&legacy_dir(&player)))]
    );
}

#[test]
fn a_hand_written_version_1_record_routes_a_restarted_controller() {
    // The record format is the contract between controller processes.
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-written-record", &rpc, WALLET);
    fs::create_dir_all(player.dir.join("mine-run")).unwrap();
    fs::write(
        record_path(&player),
        json!({ "version": 1, "layout": "r2-monorepo",
            "checkout": player.dir.join("checkout"), "workerDirectory": r2_dir(&player),
            "node": stub_node(), "config": player.worker.join("worker.json"),
            "state": "active" })
        .to_string(),
    )
    .unwrap();
    let mut mine = open(&player);
    assert_eq!(mine.profile().layout, MineSourceLayout::LegacyCheckout);
    status(&mut mine);
    // Nothing runs, so the r2 package's stop says so, and the run is recorded stopped.
    assert_eq!(stop(&mut mine).state, WorkerState::Stopped);
    assert_eq!(record(&player)["state"], "stopped");
    assert_eq!(record(&player)["layout"], "r2-monorepo");
    let r2 = canonical(&r2_dir(&player));
    let seen = actions(&player);
    assert_eq!(seen[0].0, "status");
    assert_eq!(commands(&seen), ["stop"]);
    assert!(seen.iter().all(|(_, cwd)| cwd == &r2), "{seen:?}");
}

#[test]
fn a_start_that_cannot_launch_restores_the_record_and_commands_recover() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-failed-launch", &rpc, WALLET);
    let _reap = Reap(player.worker.clone());
    let legacy = canonical(&legacy_dir(&player));

    // A legacy run, stopped: the r2 profile may start, but its package is missing.
    let mut mine = open(&player);
    launch(&mut mine, &player, MineCommand::Start);
    stop(&mut mine);
    launch_exit(&mut mine, MineCommand::Start);
    let recorded = fs::read(record_path(&player)).unwrap();
    assert_eq!(record(&player)["state"], "stopped");
    fs::remove_dir(r2_dir(&player)).unwrap();
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    let before = stub_calls(&player).len();
    let mut r2 = open(&player);
    r2.request(MineCommand::Start).unwrap();
    assert!(!r2.started_alive());
    assert_eq!(
        r2.result(MineCommand::Start).unwrap().reason.as_deref(),
        Some("worker_unavailable")
    );
    assert_eq!(fs::read(record_path(&player)).unwrap(), recorded);
    assert_eq!(stub_calls(&player).len(), before);

    // Status and resume still recover the recorded legacy run, from a restarted controller.
    drop(r2);
    let mut r2 = open(&player);
    assert_eq!(status(&mut r2).state, WorkerState::Stopped);
    launch(&mut r2, &player, MineCommand::Resume);
    assert_eq!(stop(&mut r2).state, WorkerState::Stopped);
    launch_exit(&mut r2, MineCommand::Resume);
    let seen = actions(&player)[before..].to_vec();
    assert_eq!(commands(&seen), ["resume", "stop"]);
    assert!(seen.iter().all(|(_, cwd)| cwd == &legacy), "{seen:?}");

    // A worker that ran and then refused is different: whether it changed the state root
    // first cannot be told, so the r2 launch keeps the run, active, instead of handing it
    // back to the stopped legacy record.
    fs::create_dir_all(r2_dir(&player)).unwrap();
    let keypair = player.worker.join("id.json");
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&keypair, fs::Permissions::from_mode(0o644)).unwrap();
    r2.request(MineCommand::Start).unwrap();
    let refused = launch_exit(&mut r2, MineCommand::Start);
    assert_eq!(refused.reason.as_deref(), Some("keypair_permissions"));
    assert_eq!(record(&player)["layout"], "r2-monorepo");
    assert_eq!(record(&player)["state"], "active");
    fs::set_permissions(&keypair, fs::Permissions::from_mode(0o600)).unwrap();
    set_profile(&player, "layout", None);
    let mut legacy_profile = open(&player);
    assert_eq!(
        legacy_profile
            .request(MineCommand::Start)
            .unwrap_err()
            .reason,
        "run_layout_conflict"
    );
    // A stop routed to the r2 package settles it; only then may legacy start again.
    assert_eq!(stop(&mut legacy_profile).state, WorkerState::Stopped);
    assert_eq!(record(&player)["state"], "stopped");
    launch(&mut legacy_profile, &player, MineCommand::Start);
    assert_eq!(stop(&mut legacy_profile).state, WorkerState::Stopped);
    let seen = actions(&player)[before..].to_vec();
    assert_eq!(
        commands(&seen),
        ["resume", "stop", "start", "stop", "start", "stop"]
    );
    let r2 = canonical(&r2_dir(&player));
    let in_r2: Vec<&str> = seen
        .iter()
        .filter(|(action, cwd)| action != "status" && cwd == &r2)
        .map(|(action, _)| action.as_str())
        .collect();
    assert_eq!(in_r2, ["start", "stop"], "{seen:?}");
}

#[test]
fn a_first_start_that_cannot_launch_leaves_a_stopped_record_for_its_layout() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-failed-first", &rpc, WALLET);
    fs::remove_dir(r2_dir(&player)).unwrap();
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    let mut mine = open(&player);
    mine.request(MineCommand::Start).unwrap();
    assert_eq!(
        mine.result(MineCommand::Start).unwrap().reason.as_deref(),
        Some("worker_unavailable")
    );
    // The failed launch left worker.log behind; the record keeps that from reading as an
    // unrecorded legacy run, and says nothing runs.
    assert!(player.dir.join("mine-run/worker.log").exists());
    assert_eq!(record(&player)["layout"], "r2-monorepo");
    assert_eq!(record(&player)["state"], "stopped");
    // Its status is still the r2 package's to answer, even to a legacy profile: while the
    // package is missing that cannot run, and once it exists it does.
    set_profile(&player, "layout", None);
    let mut legacy = open(&player);
    assert_eq!(
        status(&mut legacy).reason.as_deref(),
        Some("worker_unavailable")
    );
    assert_eq!(legacy.run_layout(), Some(MineSourceLayout::EdgeMonorepo));
    fs::create_dir_all(r2_dir(&player)).unwrap();
    assert_eq!(
        status(&mut legacy).reason.as_deref(),
        Some("no_worker_state")
    );
    assert_eq!(
        actions(&player),
        [("status".to_owned(), canonical(&r2_dir(&player)))]
    );
}

#[test]
fn a_failed_run_stays_active_until_a_stop_settles_it() {
    let rpc = StubRpc::start(0);
    let player = stub_player("layout-failed-run", &rpc, WALLET);
    let path = player.worker.join("worker.json");
    let mut config: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    config["stubFailDetail"] = "mining failed".into();
    fs::write(&path, config.to_string()).unwrap();
    set_profile(&player, "layout", Some(json!("r2-monorepo")));
    let mut mine = open(&player);
    mine.request(MineCommand::Start).unwrap();
    assert_eq!(
        launch_exit(&mut mine, MineCommand::Start).state,
        WorkerState::Failed
    );
    assert_eq!(record(&player)["state"], "active");
    set_profile(&player, "layout", None);
    let mut legacy = open(&player);
    assert_eq!(
        legacy.request(MineCommand::Start).unwrap_err().reason,
        "run_layout_conflict"
    );
    // The recovery: stop, routed to the r2 package, finds nothing running.
    assert_eq!(stop(&mut legacy).reason.as_deref(), Some("not_running"));
    assert_eq!(record(&player)["state"], "stopped");
    let r2 = canonical(&r2_dir(&player));
    let seen = actions(&player);
    assert_eq!(commands(&seen), ["start", "stop"]);
    assert!(seen.iter().all(|(_, cwd)| cwd == &r2), "{seen:?}");
    legacy.request(MineCommand::Start).unwrap();
    launch_exit(&mut legacy, MineCommand::Start);
    assert_eq!(record(&player)["layout"], "legacy");
}

mod host {
    use super::*;
    use craps_terminal::{casino::CasinoApp, mine::MineView, shell::TerminalGame};
    use crossterm::event::KeyCode;

    fn app(player: &Player) -> CasinoApp {
        let mut app = CasinoApp::new(42, true)
            .unwrap()
            .with_mine(MineView::new(open(player)));
        app.key(key(KeyCode::F(7)));
        app
    }

    #[test]
    fn the_view_shows_the_runs_layout_and_an_ambiguous_runs_refusal() {
        let rpc = StubRpc::start(0);
        let player = stub_player("layout-host", &rpc, WALLET);
        let _reap = Reap(player.worker.clone());
        set_profile(&player, "layout", Some(json!("r2-monorepo")));
        let mut r2 = app(&player);
        let copy = until(&mut r2, SETTLE, "not started");
        assert!(copy.contains("Layout    r2-monorepo"), "{copy}");
        command(&mut r2, 's');
        until(&mut r2, SETTLE, "running · epoch 7");
        drop(r2);

        set_profile(&player, "layout", None);
        let mut legacy = app(&player);
        let copy = until(&mut legacy, SETTLE, "running · epoch 7");
        assert!(
            copy.contains("r2-monorepo (this run's) · profile selects legacy"),
            "{copy}"
        );
        command(&mut legacy, 'x');
        until(&mut legacy, SETTLE, "Worker    stopped");
        assert!(!stub_running(&player.worker));

        // An unrecorded legacy-era run under an r2 profile: the view says why nothing runs.
        let other = stub_player("layout-host-unrecorded", &rpc, WALLET);
        let _reap_other = Reap(other.worker.clone());
        let mut old = unrecorded_legacy_worker(&other);
        set_profile(&other, "layout", Some(json!("r2-monorepo")));
        let mut r2 = app(&other);
        let copy = until(&mut r2, SETTLE, "status: run_owner_ambiguous");
        assert!(copy.contains("Worker    reading…"), "{copy}");
        command(&mut r2, 'x');
        until(&mut r2, SETTLE, "stop: run_owner_ambiguous");
        assert!(stub_running(&other.worker));
        assert!(old.try_wait().unwrap().is_none());
    }
}
