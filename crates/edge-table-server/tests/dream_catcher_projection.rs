//! DC-12, the projection at the Lantern Wheel (spec "Listing"; grill Q109–Q111, Q115): a fixture
//! book of two numbers and ALL SIX passes through `project` with the exact method, the same over
//! MCP and the browser's socket; the projection reads only the book and the economy's law (a
//! hidden-state probe: other draws, a consumed draw and a projection taken before a round change
//! nothing, and projecting consumes nothing of the draw); and the listing's projection and Runs
//! lines are the economy's.
//!
//! The fixture: chip 0.10 on 1, on 40, then ALL SIX, so 1 and 40 hold 0.20 and 2, 5, 10 and 20
//! hold 0.10 (0.80 a spin). Its expected net is worked by linearity from ECONOMY's published
//! per-number edges (`docs/ECONOMY.md`, "Dream Catcher", 4 s.f.): 1 4.659%, 2 4.489%, 5 8.764%,
//! 10 3.429%, 20 7.285%, 40 9.220%, so one spin costs 0.20×4.659% + 0.10×(4.489 + 8.764 +
//! 3.429 + 7.285)% + 0.20×9.220% = 5.1725 cents, ±0.0004 for the rounding of the edges.
mod support;

use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    projection::{Projector, ProjectorConfig},
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};
use support::{serve_with, socket::Socket, state_dir, Client};

const GAME: &str = "dream-catcher";
const START: i64 = 1_792_000_000;
/// The economy's method label for the wheel (`run_projection::game_terms`), which the browser
/// package shows with "Lantern Wheel" in place of the identifier-derived phrase (grill Q111).
const LABEL: &str =
    "captured Dream Catcher wheel (54 segments, 2× and 7×) · profit odds capped at 20,000×";
/// The fixture's book in cents, as `project` takes a JSON book.
const LEGS: [(&str, i64); 6] = [
    ("One", 20),
    ("Two", 10),
    ("Five", 10),
    ("Ten", 10),
    ("Twenty", 10),
    ("Forty", 20),
];
/// One spin's expected cost in cents and its tolerance (module docs).
const SPIN_COST: (f64, f64) = (5.1725, 0.0004);

fn server(seed: u8) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(START));
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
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
    .with_projection(projector, 60_000)
}

/// Calls `tool` through the grammar every transport shares and returns the reply's wire form.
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

/// The fixture composed at the table the way a player does: chip 0.10, 1, 40, ALL SIX.
fn compose(mut call: impl FnMut(&str, &Value) -> Value) {
    call("open_table", &json!({"game": GAME}));
    call("select_chip", &json!({"value": 10}));
    for target in ["one", "forty", "all"] {
        let placed = call("place", &json!({"target": target}));
        assert!(placed.get("ok").is_some(), "{target}: {placed}");
    }
}

fn json_book() -> Value {
    let legs: Vec<Value> = LEGS
        .iter()
        .map(|(family, stake)| json!({"family": family, "target": null, "stake": stake}))
        .collect();
    json!({"game": GAME, "legs": legs, "table": {"kind": "stateless"}})
}

/// The figures of a projection, without the identity's budget and CPU cost.
fn figures(reply: &Value) -> Value {
    let ok = ok(reply);
    json!({"projection_id": ok["projection_id"], "edge": ok["edge"],
           "unit": ok["unit"], "projection": ok["projection"]})
}

/// The fixture's projection over `runs` by `method` ("exact" or "sampled"), its mean the exact
/// expectation of the economy's law whatever the band's method, and its label the economy's.
fn assert_fixture(projection: &Value, runs: u32, method: &str) {
    assert_eq!(projection["game"], GAME);
    assert_eq!(projection["runs"], runs);
    assert_eq!(projection["method"]["method"], method, "{projection}");
    assert_eq!(projection["total_stake"], 80 * i64::from(runs));
    let cost = -fraction(&projection["mean"]);
    let (per_spin, tolerance) = SPIN_COST;
    let runs = f64::from(runs);
    assert!(
        (cost - per_spin * runs).abs() <= tolerance * runs,
        "expected net −{cost} cents over {runs} spins"
    );
    let label = projection["assumptions"].as_str().unwrap_or_default();
    assert!(
        label.starts_with(&format!("{} · ", method.to_uppercase())),
        "{label}"
    );
    assert!(label.contains(LABEL), "{label}");
}

#[test]
fn the_fixture_book_projects_exactly_from_the_open_table_and_as_json() {
    let mut server = server(7);
    compose(|tool, args| call(&mut server, tool, args));
    let state = call(&mut server, "state", &json!({}));
    assert_eq!(
        state["state"]["book"],
        json!({"one": 20, "two": 10, "five": 10, "ten": 10, "twenty": 10, "forty": 20}),
        "the fixture as the table holds it"
    );

    // The law is `IndependentDraws` over `dream_law`: the band is the exact convolution while it
    // fits the worker's state budget (one and two spins of this six-leg book), and sampled
    // with its DKW band beyond; the mean is the law's exact expectation at every length.
    for runs in [1, 2] {
        let exact = call(&mut server, "project", &json!({ "runs": runs }));
        assert_fixture(&ok(&exact)["projection"], runs, "exact");
    }
    let table = call(&mut server, "project", &json!({"runs": 100}));
    assert_fixture(&ok(&table)["projection"], 100, "sampled");
    // No EDGE on this table until the cap basis is final (grill Q14): κ·C is zero.
    assert!(
        ok(&table)["edge"]
            .as_str()
            .is_some_and(|edge| edge.split('/').next() == Some("0")),
        "{table}"
    );

    // The same book given as JSON is the same projection, from the cache.
    let given = call(
        &mut server,
        "project",
        &json!({"runs": 100, "book": json_book()}),
    );
    assert_eq!(figures(&given), figures(&table));
    assert_eq!(ok(&given)["cost_ms"], 0, "{given}");
}

/// The hidden-state probe (grill Q115): the projection of a book is a function of the book, the
/// length and the economy's law. Servers whose ledgers will draw different wheels, a server that
/// has already drawn and settled a round, and one projecting before its round all answer the
/// same figures and `projection_id`; and projecting draws nothing, so the round after it stops
/// where the same seed's round stops with no projection asked.
#[test]
fn the_projection_reads_the_book_and_the_law_and_never_the_draw() {
    // 0.10 on 1, a book the development house admits for a round.
    let seat = |server: &mut TableServer| {
        call(server, "open_table", &json!({"game": GAME}));
        call(server, "select_chip", &json!({"value": 10}));
        let placed = call(server, "place", &json!({"target": "one"}));
        assert!(placed.get("ok").is_some(), "{placed}");
    };
    let project =
        |server: &mut TableServer| figures(&call(server, "project", &json!({"runs": 100})));

    let mut first = server(1);
    seat(&mut first);
    let mut second = server(2);
    seat(&mut second);
    let before = project(&mut first);
    assert_eq!(project(&mut second), before, "another seed's future draws");

    // A round drawn and settled, then the same book placed again: the same projection.
    let spun = spin(&mut first);
    let placed = call(&mut first, "place", &json!({"target": "one"}));
    assert!(placed.get("ok").is_some(), "{placed}");
    assert_eq!(project(&mut first), before, "after a consumed draw");

    // Projecting consumed nothing: the same seed spun with no projection stops alike.
    let mut quiet = server(1);
    seat(&mut quiet);
    assert_eq!(spin(&mut quiet), spun, "the draw after a projection");
    let mut other = server(2);
    seat(&mut other);
    assert_ne!(spin(&mut other), spun, "the probe can see a different draw");
}

/// Commits the open book and returns the round's outcome as the server published it.
fn spin(server: &mut TableServer) -> Value {
    let reply = call(server, "commit", &json!({}));
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "outcome_determined")
        .map_or_else(
            || unreachable!("no outcome: {reply}"),
            |event| event["outcome"].clone(),
        )
}

/// Over MCP (the stdio proxy) and the browser's socket on one real server: the same fixture
/// composed on each answers the same projection.
#[test]
fn mcp_and_the_socket_answer_the_same_projection() {
    let dir = state_dir("dc-projection");
    let server = serve_with(&dir, &[]);
    let mut mcp = Client::connect(&server);
    compose(|tool, args| mcp.call(tool, args));
    let over_mcp = mcp.call("project", &json!({"runs": 100}));
    assert_fixture(&ok(&over_mcp)["projection"], 100, "sampled");

    let mut socket = Socket::connect(&server.url, &dir);
    compose(|tool, args| socket.call(tool, args));
    let over_socket = socket.call("project", &json!({"runs": 100}));
    assert_eq!(figures(&over_socket), figures(&over_mcp));
}

/// The lobby's lines for this table over MCP (story 2; spec "Listing"): a projection offered with
/// no qualifier, and Runs as the economy and the core offer them.
#[test]
fn the_listing_offers_a_projection_and_runs_over_mcp() {
    let dir = state_dir("dc-projection-listing");
    let server = serve_with(&dir, &[]);
    let mut mcp = Client::connect(&server);
    let reply = mcp.call("list_tables", &json!({}));
    let tables = ok(&reply)["tables"].as_array().cloned().unwrap_or_default();
    let table = tables
        .iter()
        .find(|t| t["game"] == GAME)
        .unwrap_or_else(|| unreachable!("{reply}"));
    assert_eq!(table["name"], "Lantern Wheel");
    assert_eq!(
        table["projection"],
        json!({"available": true, "reason": null})
    );
    assert_eq!(table["runs"], json!({"available": true, "reason": null}));
}
