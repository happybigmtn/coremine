//! The stdio proxy (`edge-table-server mcp-stdio`): a local agent host speaks MCP's stdio
//! framing (one JSON-RPC message per line) and the proxy forwards each message to the Table
//! Server's `/mcp` endpoint, carrying the bearer token, the session ID and the negotiated
//! protocol version in headers. It only talks plain HTTP to a loopback address, so the
//! token never crosses a network unencrypted.
use crate::http;
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Write},
    net::TcpStream,
};

/// A parsed `http://host:port/path` loopback URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// `host:port`, as sent in `Host`.
    pub authority: String,
    pub path: String,
}

impl Endpoint {
    /// Parses `url`, refusing anything but plain HTTP to a loopback host.
    ///
    /// # Errors
    /// The URL is not `http://127.0.0.1:<port>/…` or `http://localhost:<port>/…`.
    pub fn parse(url: &str) -> Result<Self, String> {
        let rest = url
            .strip_prefix("http://")
            .ok_or_else(|| format!("{url}: only http:// to a loopback address"))?;
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (host, port) = authority
            .rsplit_once(':')
            .ok_or_else(|| format!("{url}: the port is required"))?;
        if !matches!(host, "127.0.0.1" | "localhost") {
            return Err(format!("{url}: {host} is not a loopback host"));
        }
        port.parse::<u16>()
            .map_err(|_| format!("{url}: bad port {port}"))?;
        Ok(Self {
            authority: authority.to_owned(),
            path: format!("/{path}"),
        })
    }
}

/// Forwards every line of `input` and writes each response body to `output`, one line each,
/// until `input` ends.
///
/// # Errors
/// Reading `input` or writing `output` failed.
pub fn run(
    endpoint: &Endpoint,
    token: &str,
    input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    let mut session: Option<String> = None;
    let mut version: Option<String> = None;
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let id = serde_json::from_str::<Value>(&line)
            .ok()
            .and_then(|message| message.get("id").cloned());
        let reply = match post(
            endpoint,
            token,
            session.as_deref(),
            version.as_deref(),
            &line,
        ) {
            Ok(reply) => reply,
            Err(error) => {
                if let Some(id) = id {
                    let failed = json!({"jsonrpc": "2.0", "id": id, "error": {
                        "code": -32000, "message": format!("Table Server unreachable: {error}")
                    }});
                    writeln!(output, "{failed}")?;
                    output.flush()?;
                }
                continue;
            }
        };
        if let Some(new) = reply.header("mcp-session-id") {
            session = Some(new.to_owned());
        }
        let body: Option<Value> = serde_json::from_slice(&reply.body).ok();
        if let Some(negotiated) = body
            .as_ref()
            .and_then(|body| body["result"]["protocolVersion"].as_str())
        {
            version = Some(negotiated.to_owned());
        }
        match (body, id) {
            (Some(body), _) => writeln!(output, "{body}")?,
            (None, Some(id)) if reply.first != "202" => {
                let failed = json!({"jsonrpc": "2.0", "id": id, "error": {
                    "code": -32000, "message": format!("Table Server answered HTTP {}", reply.first)
                }});
                writeln!(output, "{failed}")?;
            }
            (None, _) => {}
        }
        output.flush()?;
    }
    Ok(())
}

fn post(
    endpoint: &Endpoint,
    token: &str,
    session: Option<&str>,
    version: Option<&str>,
    body: &str,
) -> io::Result<http::Message> {
    let stream = TcpStream::connect(&endpoint.authority)?;
    let mut writer = stream.try_clone()?;
    let authorization = format!("Bearer {token}");
    let mut headers = vec![
        ("Host", endpoint.authority.as_str()),
        ("Accept", "application/json, text/event-stream"),
        ("Authorization", authorization.as_str()),
        ("Connection", "close"),
    ];
    if let Some(session) = session {
        headers.push(("Mcp-Session-Id", session));
    }
    if let Some(version) = version {
        headers.push(("MCP-Protocol-Version", version));
    }
    http::request(
        &mut writer,
        "POST",
        &endpoint.path,
        &headers,
        body.as_bytes(),
    )?;
    http::read(&mut BufReader::new(stream))?
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "no response"))
}
