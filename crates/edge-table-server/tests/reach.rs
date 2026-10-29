//! What the running server refuses before the core sees a request: a foreign `Host` or
//! `Origin` (DNS rebinding of the loopback server), a missing or wrong bearer token, and
//! requests outside the MCP session rules.
mod support;

use edge_table_server::http;
use std::{io::BufReader, net::TcpStream};
use support::{serve, state_dir};

fn token(dir: &std::path::Path) -> String {
    std::fs::read_to_string(dir.join("token"))
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// Sends one request and returns the status code.
fn status(url: &str, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> String {
    let authority = url
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or_default();
    let stream = TcpStream::connect(authority).unwrap_or_else(|e| unreachable!("connect: {e}"));
    let mut writer = stream
        .try_clone()
        .unwrap_or_else(|e| unreachable!("clone: {e}"));
    http::request(&mut writer, method, path, headers, body.as_bytes())
        .unwrap_or_else(|e| unreachable!("write: {e}"));
    http::read(&mut BufReader::new(stream))
        .unwrap_or_else(|e| unreachable!("read: {e}"))
        .unwrap_or_else(|| unreachable!("no response"))
        .first
}

const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#;

#[test]
fn foreign_hosts_and_origins_are_refused_before_authentication() {
    let dir = state_dir("reach-gate");
    let server = serve(&dir);
    let host = server.url["http://".len()..]
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    let bearer = format!("Bearer {}", token(&dir));
    let ok = [
        ("Host", host.as_str()),
        ("Authorization", bearer.as_str()),
        ("Connection", "close"),
    ];
    assert_eq!(status(&server.url, "POST", "/mcp", &ok, INIT), "200");

    let rebinding = [
        ("Host", "evil.example:8740"),
        ("Authorization", bearer.as_str()),
        ("Connection", "close"),
    ];
    assert_eq!(status(&server.url, "POST", "/mcp", &rebinding, INIT), "403");

    let origin = [
        ("Host", host.as_str()),
        ("Origin", "http://evil.example"),
        ("Authorization", bearer.as_str()),
        ("Connection", "close"),
    ];
    assert_eq!(status(&server.url, "POST", "/mcp", &origin, INIT), "403");

    let anonymous = [("Host", host.as_str()), ("Connection", "close")];
    assert_eq!(status(&server.url, "POST", "/mcp", &anonymous, INIT), "401");

    let wrong = [
        ("Host", host.as_str()),
        ("Authorization", "Bearer 00"),
        ("Connection", "close"),
    ];
    assert_eq!(status(&server.url, "POST", "/mcp", &wrong, INIT), "401");
}

#[test]
fn requests_outside_an_mcp_session_are_refused() {
    let dir = state_dir("reach-session");
    let server = serve(&dir);
    let host = server.url["http://".len()..]
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    let bearer = format!("Bearer {}", token(&dir));
    let headers = [
        ("Host", host.as_str()),
        ("Authorization", bearer.as_str()),
        ("Connection", "close"),
    ];
    assert_eq!(status(&server.url, "POST", "/mcp", &headers, PING), "400");
    let unknown = [
        ("Host", host.as_str()),
        ("Authorization", bearer.as_str()),
        ("Mcp-Session-Id", "not-a-session"),
        ("Connection", "close"),
    ];
    assert_eq!(status(&server.url, "POST", "/mcp", &unknown, PING), "404");
    assert_eq!(status(&server.url, "GET", "/mcp", &headers, ""), "405");
    assert_eq!(status(&server.url, "POST", "/other", &headers, PING), "404");
}

/// DNS rebinding: a page on `attacker.example` whose name resolves to 127.0.0.1 reaches the
/// listener with its own `Host` and `Origin`. Each is refused 403 before the token is looked
/// at, so a valid token, a wrong one and none get the same answer; the node's tailnet name
/// (`tailscale serve` on 8743) is allowed over HTTPS only.
#[test]
fn rebinding_is_refused_before_authentication_on_mcp_the_socket_and_status() {
    use support::{
        reach::{send, INIT},
        serve_with,
        socket::upgrade,
    };
    let dir = state_dir("reach-rebinding");
    let tailnet = "miner-05.example-tailnet.ts.net:8743";
    let server = serve_with(&dir, &["--public-host", tailnet]);
    let local = server.url["http://".len()..]
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    let valid = format!("Bearer {}", token(&dir));
    let wrong = format!("Bearer {}", "0".repeat(64));
    let tailnet_origin = format!("https://{tailnet}");
    let plain_tailnet_origin = format!("http://{tailnet}");
    for bearer in [Some(valid.as_str()), Some(wrong.as_str()), None] {
        for (host, origin) in [
            ("attacker.example:8740", None),
            ("attacker.example", None),
            ("127.0.0.1", None),
            (local.as_str(), Some("http://attacker.example:8740")),
            (local.as_str(), Some("null")),
            (tailnet, Some(plain_tailnet_origin.as_str())),
            (
                "miner-05.example-tailnet.ts.net",
                Some(tailnet_origin.as_str()),
            ),
        ] {
            let mut headers = vec![("Host", host), ("Connection", "close")];
            if let Some(origin) = origin {
                headers.push(("Origin", origin));
            }
            if let Some(bearer) = bearer {
                headers.push(("Authorization", bearer));
            }
            let what = format!("Host {host} Origin {origin:?} token {}", bearer.is_some());
            assert_eq!(
                send(&local, "POST", "/mcp", &headers, INIT).status,
                "403",
                "mcp {what}"
            );
            assert_eq!(
                send(&local, "GET", "/status", &headers, "").status,
                "403",
                "status {what}"
            );
            let (code, _) = upgrade(&local, &headers[..headers.len()]);
            assert_eq!(code, "403", "ws {what}");
        }
    }
    // The tailnet name, with its HTTPS origin, reaches the server like loopback does.
    let allowed = [
        ("Host", tailnet),
        ("Origin", tailnet_origin.as_str()),
        ("Authorization", valid.as_str()),
        ("Connection", "close"),
    ];
    assert_eq!(send(&local, "POST", "/mcp", &allowed, INIT).status, "200");
    let (code, _) = upgrade(&local, &[("Host", tailnet), ("Origin", &tailnet_origin)]);
    assert_eq!(code, "101");
    let page = send(
        &local,
        "GET",
        "/",
        &[("Host", tailnet), ("Connection", "close")],
        "",
    );
    assert_ne!(page.status, "403", "the gate lets the tailnet name through");
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    assert_eq!(
        transcript.lines().count(),
        1,
        "no refused request reached a session"
    );
}
