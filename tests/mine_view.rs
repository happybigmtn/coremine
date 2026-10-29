//! CM-09: the terminal's Mine view over Coremine's worker command interface, driven
//! against a stub worker that speaks the pinned JSON interface (spec "Testing decisions":
//! start, status and stop; stop refuses nothing and leaves no worker running). The same
//! journey against the pinned worker on a local validator is `mine_view_local_validator.rs`.
mod mine_support;

use craps_terminal::mine::{Mine, MineCommand, MineProfile, WorkerState};
use craps_terminal::shell::TerminalGame;
use mine_support::*;
use serde_json::Value;
use std::{fs, time::Duration};

const SETTLE: Duration = Duration::from_secs(20);

fn calls(player: &Player) -> Vec<Value> {
    fs::read_to_string(player.worker.join("stub-calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn start_status_and_stop_drive_the_worker_through_its_command_interface() {
    let rpc = StubRpc::start(1_234_500_000);
    let player = stub_player("journey", &rpc, WALLET);
    let mut mine = Mine::open(MineProfile::load(&player.profile).unwrap());

    mine.request(MineCommand::Status).unwrap();
    settle(&mut mine, SETTLE, |mine| mine.status().is_some());
    let status = mine.status().unwrap();
    assert_eq!(status.state, WorkerState::Refused);
    assert_eq!(status.reason.as_deref(), Some("no_worker_state"));

    mine.request(MineCommand::Start).unwrap();
    settle(&mut mine, SETTLE, |mine| {
        if mine.pending().is_none() {
            mine.request(MineCommand::Status).unwrap();
        }
        mine.status()
            .is_some_and(|s| s.state == WorkerState::Running)
    });
    let status = mine.status().unwrap();
    assert_eq!(status.recipient.as_deref(), Some(WALLET));
    assert_eq!(status.current_epoch.as_deref(), Some("7"));
    assert!(stub_running(&player.worker));
    settle(&mut mine, SETTLE, |mine| mine.balance().is_some());
    assert_eq!(
        mine.balance().unwrap().as_ref().unwrap().atomic,
        1_234_500_000
    );

    mine.request(MineCommand::Stop).unwrap();
    settle(&mut mine, SETTLE, |mine| {
        mine.pending().is_none() && mine.result(MineCommand::Stop).is_some()
    });
    let stopped = mine.result(MineCommand::Stop).unwrap();
    assert_eq!(stopped.state, WorkerState::Stopped);
    assert_eq!(stopped.reason.as_deref(), Some("stop_requested"));
    assert!(
        !stub_running(&player.worker),
        "stop leaves no worker running"
    );
    mine.request(MineCommand::Status).unwrap();
    settle(&mut mine, SETTLE, |mine| {
        mine.pending().is_none()
            && mine
                .status()
                .is_some_and(|s| s.state == WorkerState::Stopped)
    });

    // Every call is the pinned command, run in the pinned worker directory.
    let config = player.worker.join("worker.json");
    let checkout = player.dir.join("checkout/solana");
    let actions: Vec<String> = calls(&player)
        .iter()
        .map(|call| {
            let argv: Vec<&str> = call["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            assert_eq!(&argv[..3], ["--import", "tsx", "client/worker.ts"]);
            assert_eq!(&argv[4..], ["--config", config.to_str().unwrap()]);
            assert_eq!(
                fs::canonicalize(call["cwd"].as_str().unwrap()).unwrap(),
                fs::canonicalize(&checkout).unwrap()
            );
            argv[3].to_owned()
        })
        .collect();
    assert_eq!(actions.first().map(String::as_str), Some("status"));
    assert!(actions.contains(&"start".to_owned()));
    assert!(actions.contains(&"stop".to_owned()));
}

mod host {
    use super::*;
    use craps_terminal::{casino::CasinoApp, mine::MineView};
    use crossterm::event::KeyCode;
    use std::{thread, time::Duration};

    #[test]
    fn f7_opens_the_mine_view_which_starts_shows_and_stops_the_worker() {
        let rpc = StubRpc::start(1_234_500_000);
        let player = stub_player("host-journey", &rpc, WALLET);
        let mine = Mine::open(MineProfile::load(&player.profile).unwrap());
        let mut app = CasinoApp::new(42, true)
            .unwrap()
            .with_mine(MineView::new(mine));
        app.select_game("american-roulette").unwrap();
        assert!(!screen(&mut app, 132, 40).contains("MINE"));

        app.key(key(KeyCode::F(7)));
        assert!(app.presentation_paused(), "the Mine view pauses the table");
        let copy = until(&mut app, SETTLE, "not started");
        assert!(copy.contains(WALLET), "{copy}");
        assert!(copy.contains("1234.50 CMLOC"), "{copy}");
        assert!(copy.contains("solana-devnet-r2"), "{copy}");
        capture(&mut app, "stub-1-not-started");

        command(&mut app, 's');
        let copy = until(&mut app, SETTLE, "running · epoch 7");
        assert!(stub_running(&player.worker));
        for (width, height) in [(64, 22), (132, 40)] {
            let copy = screen(&mut app, width, height);
            assert!(
                copy.contains("running · epoch 7"),
                "{width}x{height}\n{copy}"
            );
            assert!(copy.contains("1234.50 CMLOC"), "{width}x{height}\n{copy}");
        }
        assert!(copy.contains("[unavailable] Start"), "{copy}");
        capture(&mut app, "stub-2-running");

        command(&mut app, 'x');
        until(&mut app, SETTLE, ": stopped · stop_requested");
        until(&mut app, SETTLE, "Worker    stopped");
        assert!(
            !stub_running(&player.worker),
            "stop leaves no worker running"
        );
        capture(&mut app, "stub-3-stopped");

        command(&mut app, 'r');
        until(&mut app, SETTLE, "running · epoch 7");
        command(&mut app, 'x');
        until(&mut app, SETTLE, "Worker    stopped");
        assert!(!stub_running(&player.worker));

        app.key(key(KeyCode::Esc));
        assert!(!app.presentation_paused());
        assert!(!screen(&mut app, 132, 40).contains("COREMINE · MINE"));
    }

    /// Main's ticket-26 Run interface keeps F6 (CLIENT §5.9); the Mine view moved to F7 when
    /// CM-80 merged main into the feature, and never opens from F6, whatever is on screen.
    #[test]
    fn f6_stays_the_run_composer_and_f7_opens_the_mine_view() {
        let mut app = CasinoApp::new(42, true).unwrap();
        app.key(key(KeyCode::F(6)));
        assert!(
            !screen(&mut app, 132, 40).contains("COREMINE · MINE"),
            "F6 on the selector never opens the Mine view"
        );

        app.select_game("american-roulette").unwrap();
        app.key(key(KeyCode::F(6)));
        let copy = screen(&mut app, 132, 40);
        assert!(copy.contains("RUN COMPOSER"), "{copy}");
        assert!(!copy.contains("COREMINE · MINE"), "{copy}");
        app.key(key(KeyCode::Esc));
        assert!(!screen(&mut app, 132, 40).contains("RUN COMPOSER"));

        app.key(key(KeyCode::F(7)));
        let copy = screen(&mut app, 132, 40);
        assert!(
            copy.contains("COREMINE · MINE · F7 or Esc closes"),
            "{copy}"
        );
        app.key(key(KeyCode::F(6)));
        let copy = screen(&mut app, 132, 40);
        assert!(
            copy.contains("COREMINE · MINE"),
            "F6 inside the Mine view does not reach the composer\n{copy}"
        );
        assert!(!copy.contains("RUN COMPOSER"), "{copy}");
        app.key(key(KeyCode::F(7)));
        assert!(!screen(&mut app, 132, 40).contains("COREMINE · MINE"));
        assert!(!app.presentation_paused());
    }

    #[test]
    fn without_a_profile_the_mine_view_says_how_to_give_one() {
        let mut app = CasinoApp::new(42, true).unwrap();
        app.key(key(KeyCode::F(7)));
        let copy = screen(&mut app, 64, 22);
        assert!(copy.contains("COREMINE · MINE"), "{copy}");
        assert!(copy.contains("--mine FILE"), "{copy}");
        app.key(key(KeyCode::F(7)));
        assert!(!screen(&mut app, 64, 22).contains("COREMINE · MINE"));
    }

    #[test]
    fn a_worker_that_would_pay_another_address_is_never_started() {
        let rpc = StubRpc::start(0);
        let player = stub_player("other-recipient", &rpc, CURRENCY);
        let mut app = CasinoApp::new(42, true)
            .unwrap()
            .with_mine(MineView::new(Mine::open(
                MineProfile::load(&player.profile).unwrap(),
            )));
        app.key(key(KeyCode::F(7)));
        until(&mut app, SETTLE, "not started");
        command(&mut app, 's');
        until(&mut app, SETTLE, "recipient_not_wallet");
        thread::sleep(Duration::from_millis(300));
        assert!(!stub_running(&player.worker));
        assert!(!calls(&player).iter().any(|c| c["argv"][3] == "start"));
    }
}

#[test]
fn the_view_leaves_the_keypair_to_the_workers_preflight() {
    let rpc = StubRpc::start(0);
    let player = stub_player("keypair-pipe", &rpc, WALLET);
    let opened = keypair_becomes_a_pipe(&player.worker.join("id.json"));
    let mut app = craps_terminal::casino::CasinoApp::new(42, true)
        .unwrap()
        .with_mine(craps_terminal::mine::MineView::new(Mine::open(
            MineProfile::load(&player.profile).unwrap(),
        )));
    app.key(key(crossterm::event::KeyCode::F(7)));
    until(&mut app, SETTLE, "not started");
    command(&mut app, 's');
    let copy = until(&mut app, SETTLE, "start: refused · keypair_permissions");
    assert!(copy.contains("Worker    not started"), "{copy}");
    assert!(!stub_running(&player.worker));
    assert!(
        !opened.load(std::sync::atomic::Ordering::SeqCst),
        "nothing but the worker's preflight may look at the keypair, and it never opens a pipe"
    );
}

#[test]
fn a_provider_key_in_an_rpc_url_never_reaches_the_screen() {
    let rpc = StubRpc::start(5_000_000);
    let player = stub_player("redaction", &rpc, WALLET);
    let path = player.worker.join("worker.json");
    let mut config: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    config["rpcUrls"][0] = format!("{}/?api-key=SECRETKEY", rpc.url).into();
    config["stubFailDetail"] =
        "fetch failed: {rpc} (api-key=SECRETKEY) at /?api-key=SECRETKEY".into();
    fs::write(&path, config.to_string()).unwrap();
    let mut app = craps_terminal::casino::CasinoApp::new(42, true)
        .unwrap()
        .with_mine(craps_terminal::mine::MineView::new(Mine::open(
            MineProfile::load(&player.profile).unwrap(),
        )));
    app.key(key(crossterm::event::KeyCode::F(7)));
    until(&mut app, SETTLE, "5.00 CMLOC");
    command(&mut app, 's');
    let copy = until(&mut app, SETTLE, "start: failed · mining_failed");
    for copy in [copy, screen(&mut app, 64, 22)] {
        assert!(!copy.contains("SECRETKEY"), "{copy}");
    }
    assert!(screen(&mut app, 132, 40).contains("fetch failed: <rpc>"));
}

#[test]
fn stop_during_the_workers_preflight_ends_the_worker_this_view_started() {
    let rpc = StubRpc::start(0);
    let player = stub_player("stop-in-preflight", &rpc, WALLET);
    let path = player.worker.join("worker.json");
    let mut config: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    config["stubPreflightSeconds"] = 30.into();
    fs::write(&path, config.to_string()).unwrap();
    let mut mine = Mine::open(MineProfile::load(&player.profile).unwrap());
    mine.request(MineCommand::Start).unwrap();
    assert!(mine.started_alive());
    std::thread::sleep(Duration::from_millis(300));
    // No state root exists yet, so the worker's own `stop` finds nothing to stop.
    mine.request(MineCommand::Stop).unwrap();
    settle(&mut mine, Duration::from_secs(10), |mine| {
        !mine.started_alive() && mine.pending().is_none()
    });
    let started = mine.result(MineCommand::Start).unwrap();
    assert_eq!(started.state, WorkerState::Stopped);
    assert_eq!(started.reason.as_deref(), Some("stop_requested"));
}

#[test]
fn a_profile_must_name_a_solana_wallet_and_a_symbol() {
    let rpc = StubRpc::start(0);
    let player = stub_player("bad-profile", &rpc, WALLET);
    let text = fs::read_to_string(&player.profile).unwrap();
    for (from, to) in [
        (WALLET, "not-an-address"),
        // 32 base58 characters, but the number 58^31 decodes to 23 bytes, not 32.
        (WALLET, "21111111111111111111111111111111"),
        ("\"CMLOC\"", "\"$\""),
    ] {
        fs::write(&player.profile, text.replace(from, to)).unwrap();
        let refusal = MineProfile::load(&player.profile).unwrap_err();
        assert_eq!(refusal.reason, "profile_invalid", "{to}");
    }
    fs::write(&player.profile, &text).unwrap();
    assert_eq!(MineProfile::load(&player.profile).unwrap().wallet, WALLET);
}
