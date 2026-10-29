//! DT-02 / G4: the exact real binary keeps the continuing shoe private in its public
//! replies, persisted transcript, audit output and served files over 500 accepted hands.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path, time::Duration};
use support::{reach::send, serve_with, socket::authority, state_dir, Client};

const SECRET: &str = "5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e";

fn assert_private_fields_absent(value: &Value) {
    assert_private_fields_at(value, "$");
}

fn assert_private_fields_at(value: &Value, path: &str) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                assert!(
                    ![
                        "seed",
                        "origin_seed",
                        "shuffle_seed",
                        "shuffle_generation",
                        "continuation",
                        "prepared",
                        "quote_shoe",
                        "before",
                        "after"
                    ]
                    .contains(&key.as_str()),
                    "private field {key}: {value}"
                );
                if key == "order" {
                    assert!(
                        path.ends_with(".table.cadence"),
                        "private shoe order at {path}: {value}"
                    );
                    assert_eq!(
                        value,
                        &json!([
                            "accepted",
                            "dealt dragon",
                            "turned dragon",
                            "dealt tiger",
                            "turned tiger",
                            "outcome_determined",
                            "settled",
                            "credited",
                            "shoe"
                        ])
                    );
                }
                assert_private_fields_at(value, &format!("{path}.{key}"));
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                assert_private_fields_at(value, &format!("{path}.{index}"));
            }
        }
        _ => {}
    }
}

fn faces(value: &Value, found: &mut Vec<Value>) {
    match value {
        Value::Object(fields) if fields.contains_key("rank") && fields.contains_key("suit") => {
            found.push(value.clone());
        }
        Value::Object(fields) => fields.values().for_each(|value| faces(value, found)),
        Value::Array(values) => values.iter().for_each(|value| faces(value, found)),
        _ => {}
    }
}

#[derive(Default)]
struct PublicProbe {
    committed: BTreeSet<u64>,
    revealed: Vec<Value>,
    folded: Option<Snapshot>,
    hands: usize,
}

impl PublicProbe {
    fn events(&mut self, events: &[Value]) {
        for event in events {
            if event["kind"] == "committed" {
                let intent = event["intent"]
                    .as_u64()
                    .unwrap_or_else(|| unreachable!("{event}"));
                self.committed.insert(intent);
            }
            let mut cards = vec![];
            faces(event, &mut cards);
            if !cards.is_empty() {
                let intent = event["intent"]
                    .as_u64()
                    .unwrap_or_else(|| unreachable!("face without intent: {event}"));
                assert!(
                    self.committed.contains(&intent),
                    "face before its committed: {event}"
                );
                assert!(
                    ["dealt", "turned", "outcome_determined"]
                        .contains(&event["kind"].as_str().unwrap_or_default()),
                    "unexpected face-bearing event: {event}"
                );
                self.revealed.extend(cards);
            }
            if event["kind"] == "outcome_determined" {
                self.hands += 1;
            }
        }
    }

    fn value(&self, value: &Value) {
        assert_private_fields_absent(value);
        assert!(
            !value.to_string().contains(SECRET),
            "the development seed escaped"
        );
        let mut cards = vec![];
        faces(value, &mut cards);
        for card in cards {
            assert!(
                self.revealed.contains(&card),
                "a face preceded its public committed reveal: {card}"
            );
        }
    }

    fn reply(&mut self, reply: &Value) {
        let events = reply["events"]
            .as_array()
            .unwrap_or_else(|| unreachable!("{reply}"));
        self.events(events);
        self.value(reply);
        let folded = self.folded.get_or_insert_with(|| Snapshot::fold(&[]));
        for event in events {
            let event: PublicEvent = serde_json::from_value(event.clone())
                .unwrap_or_else(|e| unreachable!("event: {e}"));
            folded.apply(&event);
        }
        assert_eq!(
            serde_json::to_value(folded).unwrap_or_default(),
            reply["state"],
            "snapshot includes only the public stream"
        );
    }
}

fn call(client: &mut Client, probe: &mut PublicProbe, tool: &str, arguments: &Value) -> Value {
    // The real public rate limit is preserved. A refused attempt cannot mutate the
    // public stream; inspect it too, then retry after enough room for one command.
    for _ in 0..100 {
        let reply = client.call(tool, arguments);
        probe.reply(&reply);
        if reply["refused"]["rule"] == "rate_limit" {
            std::thread::sleep(Duration::from_millis(60));
        } else {
            assert!(reply["ok"].is_object(), "{tool}: {reply}");
            return reply;
        }
    }
    unreachable!("rate limit did not replenish for {tool}")
}

fn bundle(dir: &Path) -> String {
    let web = dir.with_extension("web");
    std::fs::create_dir_all(web.join("assets")).unwrap_or_else(|e| unreachable!("mkdir: {e}"));
    std::fs::write(web.join("index.html"), "<!doctype html><title>t</title>")
        .unwrap_or_else(|e| unreachable!("page: {e}"));
    std::fs::write(web.join("assets/table-0a1b2c3d.js"), "export {};")
        .unwrap_or_else(|e| unreachable!("asset: {e}"));
    web.to_string_lossy().into_owned()
}

fn play_five_hundred_hands(client: &mut Client) {
    let mut probe = PublicProbe::default();
    call(
        client,
        &mut probe,
        "open_table",
        &json!({"game": "dragon-tiger"}),
    );
    call(client, &mut probe, "select_chip", &json!({"value": 50}));
    for n in 0..500_u64 {
        if n == 100 || n == 300 {
            call(
                client,
                &mut probe,
                "open_table",
                &json!({"game": "dragon-tiger"}),
            );
        }
        if n == 0 {
            for target in ["dragon", "tiger"] {
                call(
                    client,
                    &mut probe,
                    "place",
                    &json!({"target": target, "chips": 1}),
                );
            }
        } else {
            let repeated = call(client, &mut probe, "rebet", &json!({}));
            assert_eq!(
                repeated["state"]["book"],
                json!({"dragon": 50, "tiger": 50})
            );
        }
        let committed = call(client, &mut probe, "commit", &json!({}));
        let outcome = committed["events"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|event| event["kind"] == "outcome_determined")
            .unwrap_or_else(|| unreachable!("accepted hand {n}: {committed}"));
        assert_eq!(outcome["outcome"]["shoe"], n / 208 + 1);
        assert_eq!(outcome["outcome"]["hand"], n % 208 + 1);
        assert_eq!(committed["state"]["shoe"]["shoe"], (n + 1) / 208 + 1);
        assert_eq!(
            committed["state"]["shoe"]["remaining"],
            416 - ((n + 1) % 208) * 2
        );
    }
    assert_eq!(probe.hands, 500);
}

fn assert_served_files_are_public(server: &support::Server, dir: &Path, seed_file: &Path) {
    let authority = authority(&server.url);
    for path in ["/", "/assets/table-0a1b2c3d.js"] {
        let response = send(
            &authority,
            "GET",
            path,
            &[("Host", &authority), ("Connection", "close")],
            "",
        );
        assert_eq!(response.status, "200", "{path}");
        assert!(!response.body.contains(SECRET));
        assert!(!response.body.contains("continuation"));
        assert!(!response.body.contains("\"rank\""));
    }
    let mut private_paths: Vec<String> = [
        "/seed",
        "/journal.jsonl",
        "/transcript.jsonl",
        "/wallet.jsonl",
        "/token",
        "/identities.json",
        "/../seed",
        "/../journal.jsonl",
        "/assets/../../seed",
        "/assets/../../journal.jsonl",
        "/%2e%2e/seed",
        "/%2e%2e/journal.jsonl",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let state_name = dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let seed_name = seed_file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    private_paths.extend([
        format!("/../{state_name}/journal.jsonl"),
        format!("/assets/../../{state_name}/journal.jsonl"),
        format!("/%2e%2e/{state_name}/journal.jsonl"),
        format!("/../{seed_name}"),
        format!("/assets/../../{seed_name}"),
        format!("/%2e%2e/{seed_name}"),
    ]);
    for path in private_paths {
        let response = send(
            &authority,
            "GET",
            &path,
            &[("Host", &authority), ("Connection", "close")],
            "",
        );
        assert_eq!(
            response.status, "404",
            "private file reachable: {path}: {}",
            response.body
        );
        assert!(!response.body.contains(SECRET));
    }
}

fn assert_persisted_files_are_public(dir: &Path) {
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl"))
        .unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let (header, records) = edge_table_server::transcript::parse(&transcript)
        .unwrap_or_else(|e| unreachable!("parse: {e}"));
    let mut persisted = PublicProbe::default();
    persisted.value(&serde_json::to_value(header).unwrap_or_default());
    for record in &records {
        let value = serde_json::to_value(record).unwrap_or_default();
        let events = value["events"]
            .as_array()
            .unwrap_or_else(|| unreachable!("record events"));
        persisted.events(events);
        persisted.value(&value);
    }
    assert_eq!(persisted.hands, 500);
    assert!(!transcript.contains(SECRET));
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .args(["audit", "--state-dir"])
        .arg(dir)
        .output()
        .unwrap_or_else(|e| unreachable!("audit: {e}"));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let audit: Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|e| unreachable!("audit JSON: {e}"));
    assert_private_fields_absent(&audit);
    assert!(!String::from_utf8_lossy(&output.stdout).contains(SECRET));
    assert_eq!(audit["settlements"].as_array().map(Vec::len), Some(500));
    assert_eq!(
        audit["canonical_journal"],
        json!(edge_table_server::transcript::canonical_journal(&records))
    );
    let mut audited = PublicProbe::default();
    for entry in audit["canonical_journal"].as_array().into_iter().flatten() {
        let events = entry["events"]
            .as_array()
            .unwrap_or_else(|| unreachable!("audit entry events"));
        audited.events(events);
        audited.value(entry);
    }
    assert_eq!(audited.hands, 500);
    assert_eq!(audit["custody"]["conserved"], true);
    assert_eq!(audit["wallet"]["reconciled"], true);
}

// Red on the `Exact::decimal` overflow (hooks.rs, shared), held by S27 item 5: see seam/issues/27-s21-follow-ups-prices-and-fees.md; not this slot's.
#[test]
fn five_hundred_real_mcp_hands_keep_transcripts_audits_and_served_files_public() {
    let dir = state_dir("dragon-tiger-public-files");
    let seed_file = dir.with_extension("seed");
    std::fs::write(&seed_file, SECRET).unwrap_or_else(|e| unreachable!("seed fixture: {e}"));
    let server = serve_with(
        &dir,
        &[
            "--seed-file",
            seed_file.to_str().unwrap_or_default(),
            "--web-dir",
            &bundle(&dir),
        ],
    );
    let mut client = Client::connect(&server);
    play_five_hundred_hands(&mut client);
    assert_served_files_are_public(&server, &dir, &seed_file);
    drop(client);
    drop(server);
    assert_persisted_files_are_public(&dir);
}
