//! Drives the real `edge-table-server` binary: `serve` on a loopback port of its choosing and
//! `mcp-stdio` connected to it, speaking newline-delimited JSON-RPC on the proxy's stdio.
#![allow(dead_code)]
pub mod reach;
pub mod socket;

use craps_terminal::economy::{
    journal::{
        events::{EconomicEvent, Envelope},
        ledger::Genesis,
        store::read_log,
        Journal,
    },
    quote::policy::Profile,
    units::{AccountId, AtomicPerChip},
};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

/// A fresh state directory under Cargo's per-target scratch space (never `/tmp`).
pub fn state_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("edge-ts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| unreachable!("state dir: {e}"));
    dir
}

/// A child process killed when dropped.
pub struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A started `serve` and the MCP URL it reported.
pub struct Server {
    pub process: Running,
    pub url: String,
    pub dir: PathBuf,
    /// Everything the server wrote to stdout and stderr: its log.
    pub log: std::sync::Arc<std::sync::Mutex<String>>,
}

impl Server {
    /// The log so far.
    pub fn log(&self) -> String {
        self.log.lock().map(|log| log.clone()).unwrap_or_default()
    }
}

pub fn serve(dir: &Path) -> Server {
    serve_with(dir, &[])
}

/// `serve` with further options, such as `--seed-file` or `--web-dir`.
pub fn serve_with(dir: &Path, options: &[&str]) -> Server {
    let mut child = Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .args(["serve", "--port", "0", "--state-dir"])
        .arg(dir)
        .args(options)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| unreachable!("spawn serve: {e}"));
    let log = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let append = |log: &std::sync::Arc<std::sync::Mutex<String>>, line: &str| {
        if let Ok(mut log) = log.lock() {
            log.push_str(line);
            log.push('\n');
        }
    };
    let stdout = child
        .stdout
        .take()
        .unwrap_or_else(|| unreachable!("serve stdout"));
    let out_log = std::sync::Arc::clone(&log);
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            append(&out_log, &line);
        }
    });
    let stderr = child
        .stderr
        .take()
        .unwrap_or_else(|| unreachable!("serve stderr"));
    let mut lines = BufReader::new(stderr).lines();
    let url = loop {
        let line = lines
            .next()
            .unwrap_or_else(|| unreachable!("serve exited before listening"))
            .unwrap_or_else(|e| unreachable!("serve stderr: {e}"));
        append(&log, &line);
        if let Some(url) = line.strip_prefix("edge-table-server listening on ") {
            break url.trim().to_owned();
        }
    };
    // Keep draining stderr so the server never blocks on a full pipe.
    let err_log = std::sync::Arc::clone(&log);
    std::thread::spawn(move || {
        for line in lines.map_while(Result::ok) {
            append(&err_log, &line);
        }
    });
    Server {
        process: Running(child),
        url,
        dir: dir.to_owned(),
        log,
    }
}

/// An MCP client on the stdio proxy.
pub struct Client {
    _process: Running,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Client {
    pub fn connect(server: &Server) -> Self {
        Self::connect_with(server, &server.dir.join("token"))
    }

    /// A client whose proxy reads its bearer token from `token_file`.
    pub fn connect_with(server: &Server, token_file: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
            .args(["mcp-stdio", "--url", &server.url, "--token-file"])
            .arg(token_file)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap_or_else(|e| unreachable!("spawn mcp-stdio: {e}"));
        let stdin = child.stdin.take().unwrap_or_else(|| unreachable!("stdin"));
        let stdout = child
            .stdout
            .take()
            .unwrap_or_else(|| unreachable!("stdout"));
        let mut client = Self {
            _process: Running(child),
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
        };
        let init = client.request(
            "initialize",
            &json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "journey-test", "version": "0"}
            }),
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "edge-table-server");
        client.notify("notifications/initialized");
        client
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap_or_else(|e| unreachable!("write: {e}"));
        self.stdin
            .flush()
            .unwrap_or_else(|e| unreachable!("flush: {e}"));
    }

    pub fn notify(&mut self, method: &str) {
        self.send(&json!({"jsonrpc": "2.0", "method": method}));
    }

    pub fn request(&mut self, method: &str, params: &Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let mut line = String::new();
        self.stdout
            .read_line(&mut line)
            .unwrap_or_else(|e| unreachable!("read: {e}"));
        let reply: Value =
            serde_json::from_str(&line).unwrap_or_else(|e| unreachable!("reply {line:?}: {e}"));
        assert_eq!(reply["id"], id, "reply to another request: {reply}");
        reply
    }

    /// Calls a tool and returns its `{seq, ok | refused, state, events}` reply.
    pub fn call(&mut self, tool: &str, arguments: &Value) -> Value {
        let reply = self.request("tools/call", &json!({"name": tool, "arguments": arguments}));
        let result = &reply["result"];
        assert_eq!(result["isError"], false, "{tool} failed: {reply}");
        let structured = result["structuredContent"].clone();
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        let parsed: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        assert_eq!(
            parsed, structured,
            "text content mirrors structured content"
        );
        structured
    }
}

/// The journal the server exported, replayed by the economy's own projection.
pub fn journal(dir: &Path) -> (Vec<Envelope>, Journal) {
    let envelopes =
        read_log(&dir.join("journal.jsonl")).unwrap_or_else(|e| unreachable!("journal: {e}"));
    let genesis = Genesis::recorded(&envelopes, Profile::Testnet, AtomicPerChip::CENTS)
        .unwrap_or_else(|| unreachable!("the journal's genesis is no known version"));
    let journal = Journal::replay(genesis, &envelopes);
    (envelopes, journal)
}

/// The player account the development identity plays as: the first account opened.
pub fn player(envelopes: &[Envelope]) -> AccountId {
    envelopes
        .iter()
        .find_map(|envelope| match &envelope.event {
            EconomicEvent::Deposited(transfer) => Some(transfer.account),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("no account opened"))
}

/// The account's available balance in the journal's own projection.
pub fn journal_available(dir: &Path) -> i64 {
    let (envelopes, journal) = journal(dir);
    let account = player(&envelopes);
    journal.state().accounts[&account].available.0
}
