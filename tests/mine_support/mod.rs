//! Shared set-up for the Mine view journeys (CM-09): a player's files beside a stub worker
//! and a stub JSON-RPC endpoint, and helpers that drive the view through the host.
#![allow(dead_code)]

use craps_terminal::{casino::CasinoApp, mine::Mine, shell::TerminalGame};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

pub const WALLET: &str = "ESzvmoSsjbzA3n3XxonHDknHkUg3LgmHYeQtPcs8asJL";
pub const CURRENCY: &str = "35FWHUgMmyKzPnRmhmBc9ncSuW9o5BeyJnYDtLWoVENh";
pub const MINT: &str = "94DSkvv3CraLxqTDhvJRjTBDfaQzEKL3egysPX7duj8A";

/// A JSON-RPC endpoint answering `getTokenAccountsByOwner` with one token account holding
/// `amount` atomic units; it records every request body.
pub struct StubRpc {
    pub url: String,
    pub amount: Arc<AtomicU64>,
    pub requests: Arc<Mutex<Vec<Value>>>,
}

impl StubRpc {
    pub fn start(amount: u64) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let amount = Arc::new(AtomicU64::new(amount));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (served, log) = (amount.clone(), requests.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse().unwrap_or(0);
                        }
                    }
                }
                let mut body = vec![0; length];
                if reader.read_exact(&mut body).is_err() {
                    continue;
                }
                let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                log.lock().unwrap().push(request.clone());
                let amount = served.load(Ordering::SeqCst).to_string();
                let answer = json!({ "jsonrpc": "2.0", "id": request["id"], "result": {
                    "context": { "slot": 9 },
                    "value": [{ "pubkey": "Ata1111111111111111111111111111111111111111", "account": {
                        "data": { "program": "spl-token", "parsed": { "info": {
                            "mint": MINT, "owner": request["params"][0],
                            "tokenAmount": { "amount": amount, "decimals": 6 } } } } } }] } })
                .to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
        });
        Self {
            url,
            amount,
            requests,
        }
    }
}

/// A fresh directory for one journey under Cargo's per-target scratch directory.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("mine")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn stub_node() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mine/stub-node")
}

/// The player's files for the stub worker: a worker config whose recipient is `recipient`,
/// its manifest and a private keypair file, and a mine profile naming the wallet.
pub struct Player {
    pub dir: PathBuf,
    pub profile: PathBuf,
    pub worker: PathBuf,
}

pub fn stub_player(name: &str, rpc: &StubRpc, recipient: &str) -> Player {
    let dir = scratch(name);
    let worker = dir.join("worker");
    fs::create_dir_all(&worker).unwrap();
    fs::create_dir_all(dir.join("checkout/solana")).unwrap();
    fs::create_dir_all(dir.join("checkout/components/coremine/solana-r2")).unwrap();
    fs::write(
        worker.join("worker.json"),
        json!({ "version": 1, "rpcUrls": [rpc.url, rpc.url.replace("127.0.0.1", "localhost")],
            "keypairPath": "id.json", "currency": CURRENCY, "recipient": recipient,
            "deploymentManifest": "deployment.json",
            "budget": { "maximumFeeLamports": "100000", "maximumRentLamports": "100000000",
                "reserveLamports": "1000000", "maximumPriorityMicroLamports": "0" },
            "minerExecutable": "perp-miner", "stateRoot": "state" })
        .to_string(),
    )
    .unwrap();
    fs::write(
        worker.join("deployment.json"),
        json!({ "version": 1, "genesis": "G", "currency": CURRENCY, "mint": MINT,
            "tokenProgram": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "decimals": 6 })
        .to_string(),
    )
    .unwrap();
    let keypair = worker.join("id.json");
    fs::write(&keypair, "[1,2,3]").unwrap();
    fs::set_permissions(&keypair, fs::Permissions::from_mode(0o600)).unwrap();
    let profile = dir.join("mine.json");
    fs::write(
        &profile,
        json!({ "version": 1, "checkout": "checkout", "node": stub_node(),
            "config": "worker/worker.json", "wallet": WALLET, "symbol": "CMLOC" })
        .to_string(),
    )
    .unwrap();
    Player {
        dir,
        profile,
        worker,
    }
}

/// Rewrites `key` of the player's profile (`None` removes it), as a player switching
/// profiles would.
pub fn set_profile(player: &Player, key: &str, value: Option<Value>) {
    let mut profile: Value =
        serde_json::from_str(&fs::read_to_string(&player.profile).unwrap()).unwrap();
    match value {
        Some(value) => profile[key] = value,
        None => {
            profile.as_object_mut().unwrap().remove(key);
        }
    }
    fs::write(&player.profile, profile.to_string()).unwrap();
}

/// Every call the stub worker saw, oldest first: `{"argv": [...], "cwd": "..."}`.
pub fn stub_calls(player: &Player) -> Vec<Value> {
    fs::read_to_string(player.worker.join("stub-calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// Polls the Mine until `done` holds, or panics after `timeout`.
pub fn settle(mine: &mut Mine, timeout: Duration, mut done: impl FnMut(&mut Mine) -> bool) {
    let deadline = Instant::now() + timeout;
    loop {
        mine.poll();
        if done(mine) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the Mine did not settle in {timeout:?}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// The rendered text of one frame of `draw`.
pub fn frame_text(width: u16, height: u16, draw: impl FnOnce(&mut ratatui::Frame)) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(draw).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect())
        .collect()
}

/// Whether a stub worker still runs for this state root.
pub fn stub_running(worker: &Path) -> bool {
    let Ok(pid) = fs::read_to_string(worker.join("state/stub-running.pid")) else {
        return false;
    };
    Path::new(&format!("/proc/{}", pid.trim())).exists()
}

pub fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

pub fn screen(app: &mut CasinoApp, width: u16, height: u16) -> String {
    frame_text(width, height, |f| app.render(f, Duration::ZERO)).join("\n")
}

/// Ticks the host until its screen shows `text`, or panics after `timeout`.
pub fn until(app: &mut CasinoApp, timeout: Duration, text: &str) -> String {
    let deadline = Instant::now() + timeout;
    loop {
        app.tick(Duration::from_millis(50));
        let copy = screen(app, 132, 40);
        if copy.contains(text) {
            return copy;
        }
        assert!(Instant::now() < deadline, "never showed {text:?}:\n{copy}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// A menu command: its mnemonic, then Enter.
pub fn command(app: &mut CasinoApp, mnemonic: char) {
    app.key(key(KeyCode::Char(mnemonic)));
    app.key(key(KeyCode::Enter));
}

/// With `CM09_CAPTURE_DIR` set, writes the frame at both sizes for review.
pub fn capture(app: &mut CasinoApp, name: &str) {
    let Some(dir) = std::env::var_os("CM09_CAPTURE_DIR") else {
        return;
    };
    fs::create_dir_all(&dir).unwrap();
    for (width, height) in [(64, 22), (132, 40)] {
        let path = Path::new(&dir).join(format!("{name}-{width}x{height}.txt"));
        fs::write(path, screen(app, width, height)).unwrap();
    }
}

/// Replaces the keypair file with a named pipe and returns a flag that turns true when
/// anything opens it to read: code that read a key from it would get one (and the flag),
/// while the worker's preflight judges the file by `lstat` and refuses it unopened.
pub fn keypair_becomes_a_pipe(keypair: &Path) -> Arc<std::sync::atomic::AtomicBool> {
    fs::remove_file(keypair).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg("-m")
        .arg("0600")
        .arg(keypair)
        .status()
        .unwrap();
    assert!(made.success());
    let opened = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (flag, path) = (opened.clone(), keypair.to_path_buf());
    thread::spawn(move || {
        // Blocks until a reader opens the pipe; with none, it waits out the test.
        if let Ok(mut pipe) = fs::OpenOptions::new().write(true).open(&path) {
            flag.store(true, Ordering::SeqCst);
            let _ = pipe.write_all(&[b'['; 1]);
        }
    });
    opened
}
