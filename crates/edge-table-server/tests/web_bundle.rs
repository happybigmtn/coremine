//! The table's web bundle on the Table Server's own origin: the page and its hashed assets
//! under a strict Content-Security-Policy, nothing outside the bundle reachable, and the
//! same Host and Origin allowlist as MCP and the socket.
mod support;

use edge_table_server::http;
use std::{io::BufReader, net::TcpStream, path::Path};
use support::{serve_with, socket::authority, state_dir};

fn get(authority: &str, path: &str, host: &str) -> http::Message {
    let stream = TcpStream::connect(authority).unwrap_or_else(|e| unreachable!("connect: {e}"));
    let mut writer = stream
        .try_clone()
        .unwrap_or_else(|e| unreachable!("clone: {e}"));
    http::request(
        &mut writer,
        "GET",
        path,
        &[("Host", host), ("Connection", "close")],
        b"",
    )
    .unwrap_or_else(|e| unreachable!("write: {e}"));
    http::read(&mut BufReader::new(stream))
        .unwrap_or_else(|e| unreachable!("read: {e}"))
        .unwrap_or_else(|| unreachable!("no response"))
}

fn bundle(dir: &Path) -> String {
    let web = dir.with_extension("web");
    std::fs::create_dir_all(web.join("assets")).unwrap_or_else(|e| unreachable!("mkdir: {e}"));
    std::fs::write(web.join("index.html"), "<!doctype html><title>t</title>")
        .unwrap_or_else(|e| unreachable!("write: {e}"));
    std::fs::write(web.join("assets/table-0a1b2c3d.js"), "export {};")
        .unwrap_or_else(|e| unreachable!("write: {e}"));
    web.to_string_lossy().into_owned()
}

#[test]
fn the_page_and_its_hashed_assets_are_served_under_a_strict_policy() {
    let dir = state_dir("web");
    let server = serve_with(&dir, &["--web-dir", &bundle(&dir)]);
    let authority = authority(&server.url);

    let page = get(&authority, "/", &authority);
    assert_eq!(page.first, "200");
    assert_eq!(
        page.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(page.header("cache-control"), Some("no-cache"));
    let policy = page.header("content-security-policy").unwrap_or_default();
    for directive in [
        "default-src 'none'",
        "script-src 'self'",
        "frame-ancestors 'none'",
    ] {
        assert!(
            policy.contains(directive),
            "{directive} missing from {policy}"
        );
    }
    assert!(!policy.contains("unsafe-inline"), "{policy}");
    assert!(
        policy.contains(&format!("connect-src 'self' ws://{authority}")),
        "{policy}"
    );
    assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(
        String::from_utf8_lossy(&page.body),
        "<!doctype html><title>t</title>"
    );

    let script = get(&authority, "/assets/table-0a1b2c3d.js?v=1", &authority);
    assert_eq!(script.first, "200");
    assert_eq!(
        script.header("content-type"),
        Some("text/javascript; charset=utf-8")
    );
    assert!(script
        .header("cache-control")
        .is_some_and(|cache| cache.contains("immutable")));
}

#[test]
fn nothing_outside_the_bundle_is_reachable() {
    let dir = state_dir("web-escape");
    let server = serve_with(&dir, &["--web-dir", &bundle(&dir)]);
    let authority = authority(&server.url);
    for path in [
        "/../token",
        "/assets/../../token",
        "/%2e%2e/token",
        "/token",
        "/seed",
        "/transcript.jsonl",
        "/assets/",
    ] {
        assert_eq!(get(&authority, path, &authority).first, "404", "{path}");
    }
    assert_eq!(
        get(&authority, "/", "attacker.example:8740").first,
        "403",
        "a rebinding page cannot read the bundle either"
    );
}

#[test]
fn without_a_bundle_there_is_no_page() {
    let dir = state_dir("web-none");
    let missing = dir.with_extension("absent");
    let refused = std::process::Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .args(["serve", "--port", "0", "--state-dir"])
        .arg(&dir)
        .arg("--web-dir")
        .arg(&missing)
        .output()
        .unwrap_or_else(|e| unreachable!("spawn: {e}"));
    assert!(
        !refused.status.success(),
        "a named bundle that is missing stops the server"
    );
}

#[test]
fn the_tailnet_origin_gets_a_policy_whose_socket_is_wss() {
    let dir = state_dir("web-tailnet");
    let tailnet = "miner-05.example-tailnet.ts.net:8743";
    let server = serve_with(
        &dir,
        &["--web-dir", &bundle(&dir), "--public-host", tailnet],
    );
    let authority = authority(&server.url);
    let page = get(&authority, "/", tailnet);
    assert_eq!(page.first, "200");
    let policy = page.header("content-security-policy").unwrap_or_default();
    assert!(
        policy.contains(&format!("connect-src 'self' wss://{tailnet};")),
        "{policy}"
    );
    assert!(!policy.contains("ws://"), "{policy}");
    assert!(policy.contains("object-src 'none'"), "{policy}");
    let local = get(&authority, "/", &authority);
    let policy = local.header("content-security-policy").unwrap_or_default();
    assert!(
        policy.contains(&format!("connect-src 'self' ws://{authority};")),
        "{policy}"
    );
}
