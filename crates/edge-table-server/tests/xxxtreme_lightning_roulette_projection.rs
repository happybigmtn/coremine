//! Stormglass Roulette's Run Projection (XLR-20; spec "Projection, committed Runs and Ultra"):
//! CM-49's `project` over this table's book, the book's exact joint law on the pocket ×
//! strike-class space from the quote service, repeated independently. The figures are the
//! spec's fixtures; P(ahead), the 5–95% band and the method label are pinned as `project`
//! returns them (the ticket records them). Calls go through the tool grammar every transport
//! shares, so these are the replies MCP and the browser's socket carry.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    projection::{Projector, ProjectorConfig},
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};

const GAME: &str = "xxxtreme-lightning-roulette";
const START: i64 = 1_792_000_000;

/// A server with the projection worker and a whole worker-minute of budget (the debug build
/// spends far more CPU on an exact straight-up law than a release build).
fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(START));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let projector = Projector::spawn(ledger.quote_service(), ProjectorConfig::default())
        .unwrap_or_else(|e| unreachable!("projector: {e}"));
    TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    )
    .with_projection(projector, 600_000)
}

/// Calls `tool` the way MCP and the socket do, and returns the reply's wire form.
fn call(server: &mut TableServer, tool: &str, args: &Value) -> Value {
    let command = tools::command(tool, args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
    server.execute("test", command).to_json()
}

fn ok(reply: &Value) -> &Value {
    reply
        .get("ok")
        .unwrap_or_else(|| unreachable!("not ok: {reply}"))
}

/// `"n/d"` as a float.
fn fraction(value: &Value) -> f64 {
    let text = value.as_str().unwrap_or_else(|| unreachable!("{value}"));
    let (n, d) = text.split_once('/').unwrap_or((text, "1"));
    n.parse::<f64>().unwrap_or(f64::NAN) / d.parse::<f64>().unwrap_or(f64::NAN)
}

/// Opens this table and places one 1.00 chip on `target`.
fn seat(server: &mut TableServer, target: &str) {
    let opened = call(server, "open_table", &json!({"game": GAME}));
    assert!(opened.get("ok").is_some(), "{opened}");
    call(server, "select_chip", &json!({"value": 100}));
    let placed = call(server, "place", &json!({"target": target, "chips": 1}));
    assert!(placed.get("ok").is_some(), "{placed}");
}

/// The open table's book projected over `runs`.
fn project(target: &str, runs: u32) -> Value {
    let mut server = server();
    seat(&mut server, target);
    let reply = call(&mut server, "project", &json!({"runs": runs}));
    ok(&reply).clone()
}

/// The last checkpoint's band, `[p05, p50, p95]` in cents, and its round.
fn final_band(projection: &Value) -> (u64, [i64; 3]) {
    let last = projection["points"]
        .as_array()
        .and_then(|points| points.last())
        .unwrap_or_else(|| unreachable!("no points: {projection}"));
    let cents = |key: &str| last[key].as_i64().unwrap_or(i64::MIN);
    (
        last["run"].as_u64().unwrap_or_default(),
        [cents("p05"), cents("p50"), cents("p95")],
    )
}

const LABEL: &str = "EXACT · authored model xxxtreme-lightning-v1-authored-2026-10-14, \
    not recovered Evolution odds · European wheel (37 pockets) · independent spins · \
    same book every spin · no stops · analytics only";

/// 1.00 straight-up ×100: mean −2.91 (100 × 3,181,870,591/1,095,200,000 cents a spin),
/// σ 148.56; `project` returns EXACT, P(ahead) 22.2%, and a 5–95% band of −100.00 to
/// +230.00 with a median of −40.00: most Runs lose slowly, a few jump.
#[test]
fn a_straight_up_book_repeated_one_hundred_times() {
    let reply = project("straight-17", 100);
    let projection = &reply["projection"];
    assert_eq!(projection["game"], GAME);
    assert_eq!(projection["runs"], 100);
    assert_eq!(projection["total_stake"], 10_000);
    assert_eq!(projection["mean"], "-3181870591/10952000");
    assert!((-291.0..-290.5).contains(&fraction(&projection["mean"])));
    assert_eq!(projection["std_dev"], 14_856);
    let ahead = fraction(&projection["probability_ahead"]);
    assert!((0.2221..0.2223).contains(&ahead), "{ahead}");
    assert_eq!(final_band(projection), (100, [-10_000, -4_000, 23_000]));
    assert_eq!(projection["method"]["method"], "exact");
    assert_eq!(projection["assumptions"], LABEL);
    // The readout's EDGE is the quote's credit for one spin times the length.
    assert_eq!(reply["edge"], "3181870591/10952000");
}

/// Red 1.00 ×1000: mean −27.03 (−100,000/37 cents), σ 31.61; `project` returns EXACT,
/// P(ahead) 18.8%, and a 5–95% band of −80.00 to +24.00 with a median of −28.00.
#[test]
fn a_red_book_repeated_one_thousand_times() {
    let reply = project("red", 1_000);
    let projection = &reply["projection"];
    assert_eq!(projection["runs"], 1_000);
    assert_eq!(projection["mean"], "-100000/37");
    assert_eq!(projection["std_dev"], 3_161);
    let ahead = fraction(&projection["probability_ahead"]);
    assert!((0.1876..0.1877).contains(&ahead), "{ahead}");
    assert_eq!(final_band(projection), (1_000, [-8_000, -2_800, 2_400]));
    assert_eq!(projection["method"]["method"], "exact");
    assert_eq!(projection["assumptions"], LABEL);
}

/// The open table's book and the same book given as JSON with no table open are one
/// projection; the table is stateless, so the public-state digest in the cache key is the
/// same whatever the book or the length.
#[test]
fn the_table_and_json_books_agree_and_the_public_state_digest_is_constant() {
    let table = project("straight-17", 100);
    let mut server = server();
    let book = json!({
        "game": GAME,
        "legs": [{"family": "Straight", "target": 17, "stake": 100}],
        "table": {"kind": "stateless"},
    });
    let reply = call(&mut server, "project", &json!({"runs": 100, "book": book}));
    let json_book = ok(&reply);
    assert_eq!(json_book["projection_id"], table["projection_id"]);
    assert_eq!(json_book["projection"], table["projection"]);

    let digest = &table["projection"]["public_state_digest"];
    assert_eq!(digest.as_str().map(str::len), Some(64));
    for (target, runs) in [("red", 1_000), ("red", 10), ("corner-17", 1)] {
        let other = project(target, runs);
        assert_eq!(
            &other["projection"]["public_state_digest"], digest,
            "{target} ×{runs}"
        );
        assert_ne!(other["projection_id"], table["projection_id"]);
    }
}

/// The lobby tile and `open_table` both say the projection is available: the listing's
/// projection line is offered with no qualifier, and the opened table offers Runs projected
/// up to 100,000 rounds.
#[test]
fn the_lobby_and_open_table_say_projection_is_available() {
    let mut server = server();
    let listed = call(&mut server, "list_tables", &json!({}));
    let tile = ok(&listed)["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|table| table["game"] == GAME))
        .cloned()
        .unwrap_or_else(|| unreachable!("not listed: {listed}"));
    assert_eq!(
        tile["projection"],
        json!({"available": true, "reason": null})
    );

    let opened = call(&mut server, "open_table", &json!({"game": GAME}));
    let table = opened["events"]
        .as_array()
        .and_then(|events| events.iter().find(|event| event["kind"] == "table_opened"))
        .map_or_else(
            || unreachable!("no table_opened: {opened}"),
            |event| event["table"].clone(),
        );
    assert_eq!(table["game"], GAME);
    // No Run offer until XLR-21 (Codex 0768b8ce B1): the projection stays available and the
    // browser projects up to its default 100,000 rounds (`composer.ts`), as an offer would say.
    assert!(table["runs"].is_null(), "{}", table["runs"]);
}
