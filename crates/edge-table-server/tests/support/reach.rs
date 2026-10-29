//! Raw HTTP to a running server, for the reach and identity tests: one request with chosen
//! headers, answered by its status and body; and the `identity` command.
use edge_table_server::http;
use serde_json::{json, Value};
use std::{io::BufReader, net::TcpStream, path::Path, process::Command};

/// What a request got back.
pub struct Answer {
    pub status: String,
    pub headers: std::collections::BTreeMap<String, String>,
    pub body: String,
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

/// Sends one request to `authority` (`host:port`) and reads the answer.
pub fn send(
    authority: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answer {
    let stream = TcpStream::connect(authority).unwrap_or_else(|e| unreachable!("connect: {e}"));
    let mut writer = stream
        .try_clone()
        .unwrap_or_else(|e| unreachable!("clone: {e}"));
    http::request(&mut writer, method, path, headers, body.as_bytes())
        .unwrap_or_else(|e| unreachable!("write: {e}"));
    let message = http::read(&mut BufReader::new(stream))
        .unwrap_or_else(|e| unreachable!("read: {e}"))
        .unwrap_or_else(|| unreachable!("no response"));
    Answer {
        status: message.first,
        headers: message.headers,
        body: String::from_utf8_lossy(&message.body).into_owned(),
    }
}

pub const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#;

/// An MCP session over raw HTTP with one bearer token (no proxy), for tests that need to
/// see statuses and headers.
pub struct Mcp {
    pub authority: String,
    pub bearer: String,
    pub session: String,
    next: u64,
}

impl Mcp {
    /// Initializes a session, or returns the refusing status.
    pub fn open(authority: &str, token: &str) -> Result<Self, String> {
        let bearer = format!("Bearer {token}");
        let answer = send(
            authority,
            "POST",
            "/mcp",
            &[
                ("Host", authority),
                ("Authorization", &bearer),
                ("Connection", "close"),
            ],
            INIT,
        );
        if answer.status != "200" {
            return Err(answer.status);
        }
        let session = answer
            .headers
            .get("mcp-session-id")
            .cloned()
            .unwrap_or_else(|| unreachable!("no session id"));
        Ok(Self {
            authority: authority.to_owned(),
            bearer,
            session,
            next: 2,
        })
    }

    /// One `tools/call`: the HTTP status and, on 200, the tool's structured reply.
    pub fn call(&mut self, tool: &str, arguments: &Value) -> Value {
        let id = self.next;
        self.next += 1;
        let body = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}});
        let answer = send(
            &self.authority,
            "POST",
            "/mcp",
            &[
                ("Host", &self.authority),
                ("Authorization", &self.bearer),
                ("Mcp-Session-Id", &self.session),
                ("Connection", "close"),
            ],
            &body.to_string(),
        );
        assert_eq!(answer.status, "200", "{tool}: {}", answer.body);
        let reply = answer.json();
        assert_eq!(reply["result"]["isError"], false, "{tool}: {reply}");
        reply["result"]["structuredContent"].clone()
    }
}

/// Runs `edge-table-server identity …` against `dir` and returns its stdout.
pub fn identity(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .arg("identity")
        .args(args)
        .arg("--state-dir")
        .arg(dir)
        .output()
        .unwrap_or_else(|e| unreachable!("spawn identity: {e}"));
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

/// Issues an identity and returns its token, as `identity add` shows it once.
pub fn issue(dir: &Path, args: &[&str]) -> String {
    let mut all = vec!["add"];
    all.extend_from_slice(args);
    let out = identity(dir, &all).unwrap_or_else(|e| unreachable!("identity add: {e}"));
    out.lines()
        .find_map(|line| line.strip_prefix("token: "))
        .unwrap_or_else(|| unreachable!("no token in {out}"))
        .trim()
        .to_owned()
}
