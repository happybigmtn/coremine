//! The Table Server's `project` command (CM-49; spec "Run Projection", "Identity budgets"):
//! a Run Projection of the open table's book or of a book given as JSON, served by the node's
//! one projection worker behind its cache, charged to the identity's projection-CPU budget.
//! Calls go through the tool grammar every transport shares, so these are the replies MCP
//! and the browser's socket carry.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    quote::QuoteService,
    run_projection::ProjectionRequest,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT, SYMBOL},
    game::GameRegistry,
    projection::{Allowance, Projector, ProjectorConfig},
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};

const START: i64 = 1_792_000_000;

fn server_with(config: ProjectorConfig, budget_ms: u64) -> (TableServer, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(START));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let projector = Projector::spawn(ledger.quote_service(), config)
        .unwrap_or_else(|e| unreachable!("projector: {e}"));
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    )
    .with_projection(projector, budget_ms);
    (server, clock)
}

fn server() -> TableServer {
    server_with(ProjectorConfig::default(), 60_000).0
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

/// `"n/d"` as a float, for bracketing an exact probability.
fn fraction(value: &Value) -> f64 {
    let text = value.as_str().unwrap_or_else(|| unreachable!("{value}"));
    let (n, d) = text.split_once('/').unwrap_or((text, "1"));
    n.parse::<f64>().unwrap_or(f64::NAN) / d.parse::<f64>().unwrap_or(f64::NAN)
}

fn seat(server: &mut TableServer, target: &str, chips: u32) {
    call(server, "open_table", &json!({"game": "american-roulette"}));
    call(server, "select_chip", &json!({"value": 100}));
    let placed = call(server, "place", &json!({"target": target, "chips": chips}));
    assert!(placed.get("ok").is_some(), "{placed}");
}

/// Spec fixtures through `project` on the open table's book: a 1.00 straight-up ×100 gives
/// mean −5.26, σ 57.63, P(ahead) 49.2%; Red ×1000 gives mean −52.63, σ 31.58, P(ahead) 4.5%.
#[test]
fn american_roulette_fixtures_through_project_on_the_open_table() {
    let mut server = server();
    seat(&mut server, "straight-17", 1);
    let reply = call(&mut server, "project", &json!({"runs": 100}));
    let projection = &ok(&reply)["projection"];
    assert_eq!(projection["game"], "american-roulette");
    assert_eq!(projection["runs"], 100);
    assert_eq!(projection["mean"], "-10000/19");
    assert_eq!(projection["std_dev"], 5_763);
    let ahead = fraction(&projection["probability_ahead"]);
    assert!((0.4915..0.4916).contains(&ahead), "{ahead}");
    assert_eq!(projection["method"]["method"], "exact");

    let mut server = self::server();
    seat(&mut server, "red", 1);
    let reply = call(&mut server, "project", &json!({"runs": 1_000}));
    let projection = &ok(&reply)["projection"];
    assert_eq!(projection["mean"], "-100000/19");
    assert_eq!(projection["std_dev"], 3_158);
    let ahead = fraction(&projection["probability_ahead"]);
    assert!((0.0447..0.0448).contains(&ahead), "{ahead}");
    assert_eq!(projection["total_stake"], 100_000);
}

fn json_book(game: &str, legs: &Value) -> Value {
    json!({"game": game, "legs": legs, "table": {"kind": "stateless"}})
}

/// One fixture each for `XXXtreme`, Dream Catcher and single-card Mega Ball, given as JSON
/// books with no table open: the mean is −N·C with C the authored or captured exact cost
/// (ECONOMY's identities, as CM-20's fixtures state them), the label names the model, and
/// the amounts are the economy's cents.
#[test]
fn json_books_project_the_three_other_independent_draw_games_with_no_table_open() {
    let mut server = server();
    let cases = [
        (
            json_book(
                "xxxtreme-lightning-roulette",
                &json!([{"family": "Straight", "target": 17, "stake": 100}]),
            ),
            // 100 × 3181870591/1095200000 cents a spin.
            "-318187059100/1095200000",
            "xxxtreme-lightning-v1-authored-2026-10-14",
        ),
        (
            json_book(
                "mega-ball",
                &json!([{"family": "CardPurchase", "target": null, "stake": 10}]),
            ),
            // 100 × 10 × (1 − 89248849882487103/92303756699000000) cents a draw.
            "-3054906816512897000/92303756699000000",
            "mega-ball-authored-v1",
        ),
    ];
    for (book, mean, model) in cases {
        let reply = call(&mut server, "project", &json!({"runs": 100, "book": book}));
        let ok = ok(&reply);
        let projection = &ok["projection"];
        assert_eq!(projection["game"], book["game"]);
        assert_eq!(
            projection["mean"].as_str().map(ratio),
            Some(ratio(mean)),
            "{book}"
        );
        let label = projection["assumptions"].as_str().unwrap_or_default();
        assert!(label.contains(model), "{label}");
        assert!(label.contains("not recovered Evolution odds"), "{label}");
        assert_eq!(
            ok["unit"],
            json!({"symbol": SYMBOL, "atomic_per_unit": 100})
        );
        assert_eq!(projection["points"].as_array().map(Vec::len), Some(48));
    }

    // Dream Catcher Number 1: a 4.659% edge (ECONOMY, 4 s.f.), so ×100 of 1.00 costs
    // between 465.85 and 465.95 cents in all.
    let reply = call(
        &mut server,
        "project",
        &json!({"runs": 100, "book": json_book("dream-catcher",
            &json!([{"family": "One", "target": null, "stake": 100}]))}),
    );
    let projection = &ok(&reply)["projection"];
    let cost = -fraction(&projection["mean"]);
    assert!((465.85..465.95).contains(&cost), "{cost}");
    assert!(projection["assumptions"]
        .as_str()
        .is_some_and(|label| label.contains("captured Dream Catcher wheel")));
}

/// `"n/d"` reduced, so equal ratios written differently compare equal.
fn ratio(text: &str) -> (i128, i128) {
    let (n, d) = text.split_once('/').unwrap_or((text, "1"));
    let (n, d): (i128, i128) = (n.parse().unwrap_or(0), d.parse().unwrap_or(1));
    let gcd = |mut a: i128, mut b: i128| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a.abs().max(1)
    };
    let g = gcd(n, d);
    (n / g, d / g)
}

/// The readout's EDGE is the quote's κ·C of one round times the length, and the same book,
/// length and public state give the same `projection_id` whatever the order of its legs.
#[test]
fn the_reply_carries_edge_and_a_projection_id_independent_of_leg_order() {
    let mut server = server();
    seat(&mut server, "red", 1);
    let quote = call(&mut server, "quote", &json!({}));
    let credit = ok(&quote)["quote"]["credit"].as_str().map(ratio);
    let reply = call(&mut server, "project", &json!({"runs": 10}));
    let edge = ok(&reply)["edge"].as_str().map(ratio);
    assert_eq!(edge, credit.map(|(n, d)| ratio(&format!("{}/{d}", n * 10))));

    let legs = [
        json!({"family": "Red", "target": null, "stake": 100}),
        json!({"family": "Straight", "target": 17, "stake": 100}),
    ];
    let forward = call(
        &mut server,
        "project",
        &json!({"runs": 10, "book": json_book("american-roulette", &json!(legs))}),
    );
    let backward = call(
        &mut server,
        "project",
        &json!({"runs": 10, "book": json_book("american-roulette",
            &json!([legs[1].clone(), legs[0].clone()]))}),
    );
    let id = &ok(&forward)["projection_id"];
    assert_eq!(id.as_str().map(str::len), Some(64));
    assert_eq!(*id, ok(&backward)["projection_id"]);
    let other_length = call(
        &mut server,
        "project",
        &json!({"runs": 11, "book": json_book("american-roulette", &json!(legs))}),
    );
    assert_ne!(*id, ok(&other_length)["projection_id"]);
    // The same legs in another game are another projection.
    let xxxtreme = call(
        &mut server,
        "project",
        &json!({"runs": 10, "book": json_book("xxxtreme-lightning-roulette", &json!(legs))}),
    );
    assert_ne!(*id, ok(&xxxtreme)["projection_id"]);
}

fn red_book(stake: i64) -> Value {
    json_book(
        "american-roulette",
        &json!([{"family": "Red", "target": null, "stake": stake}]),
    )
}

/// The projection-CPU budget (milliseconds per minute) refuses a projection that needs
/// computing once its bound is reached, as the value `budget{rule, used, remaining,
/// resets_at}`; a cached projection is still served and costs nothing; the window resets a
/// minute after it opened.
#[test]
fn the_projection_cpu_budget_refuses_at_its_bound_and_a_cached_request_costs_nothing() {
    let (mut server, clock) = server_with(ProjectorConfig::default(), 3);
    let first = call(
        &mut server,
        "project",
        &json!({"runs": 20, "book": red_book(100)}),
    );
    let charged = ok(&first)["cost_ms"].as_u64().unwrap_or_default();
    assert!(
        charged >= 1,
        "a computed projection costs at least 1 ms: {first}"
    );
    let budget = &ok(&first)["budget"];
    assert_eq!(budget["rule"], "projection_cpu_ms_per_minute");
    assert_eq!(budget["used"], charged);
    assert_eq!(budget["remaining"], 3_u64.saturating_sub(charged));
    assert_eq!(budget["resets_at"], START + 60);

    // Distinct books until the bound: each computed one is charged (at least 1 ms each).
    let mut refused = None;
    for stake in 2..=4 {
        let reply = call(
            &mut server,
            "project",
            &json!({"runs": 20, "book": red_book(stake * 100)}),
        );
        if reply.get("budget").is_some() {
            refused = Some(reply);
            break;
        }
    }
    let refused = refused.unwrap_or_else(|| unreachable!("never refused within 3 ms"));
    assert!(
        refused.get("ok").is_none() && refused.get("refused").is_none(),
        "{refused}"
    );
    let budget = &refused["budget"];
    assert_eq!(budget["rule"], "projection_cpu_ms_per_minute");
    assert!(budget["used"].as_u64().unwrap_or_default() >= 3, "{budget}");
    assert_eq!(budget["remaining"], 0);
    assert_eq!(budget["resets_at"], START + 60);
    assert!(refused["state"].is_object() && refused["events"].is_array());

    // Exhausted, yet the first projection is served from the cache for nothing.
    let again = call(
        &mut server,
        "project",
        &json!({"runs": 20, "book": red_book(100)}),
    );
    assert_eq!(ok(&again)["cost_ms"], 0);
    assert_eq!(ok(&again)["budget"]["used"], budget["used"]);
    assert_eq!(ok(&again)["projection"], ok(&first)["projection"]);
    assert_eq!(ok(&again)["projection_id"], ok(&first)["projection_id"]);

    // A minute later the window has reset.
    clock.set(UnixTime(START + 60));
    let fresh = call(
        &mut server,
        "project",
        &json!({"runs": 20, "book": red_book(900)}),
    );
    let budget = &ok(&fresh)["budget"];
    assert_eq!(budget["used"], ok(&fresh)["cost_ms"]);
    assert_eq!(budget["resets_at"], START + 120);
}

/// Every way `project` can fail is a refusal value with a stable rule.
#[test]
fn project_refuses_as_values() {
    let mut server = server();
    let cases = [
        (json!({"runs": 10}), "no_table"),
        (
            json!({"runs": 0, "book": red_book(100)}),
            "invalid_run_length",
        ),
        (
            json!({"runs": 100_001, "book": red_book(100)}),
            "invalid_run_length",
        ),
        (
            json!({"runs": 10, "book": json_book("baccarat",
                &json!([{"family": "Player", "target": null, "stake": 100}]))}),
            "projection_method_reserved",
        ),
        (
            json!({"runs": 10, "book": json_book("american-roulette", &json!([]))}),
            "run_book_quote_refused",
        ),
    ];
    for (args, rule) in cases {
        let reply = call(&mut server, "project", &args);
        assert_eq!(reply["refused"]["rule"], rule, "{args}: {reply}");
    }
    // A table with an empty book has nothing to project.
    call(
        &mut server,
        "open_table",
        &json!({"game": "american-roulette"}),
    );
    let reply = call(&mut server, "project", &json!({"runs": 10}));
    assert!(reply.get("refused").is_some(), "{reply}");
    // A read: nothing joins the public stream.
    let events = call(&mut server, "events", &json!({"since": 0}));
    assert!(events["events"]
        .as_array()
        .is_some_and(|events| events.iter().all(|e| e["kind"] != "refused")));

    let clock = ScriptedClock::at(UnixTime(START));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut bare = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let reply = call(
        &mut bare,
        "project",
        &json!({"runs": 10, "book": red_book(100)}),
    );
    assert_eq!(reply["refused"]["rule"], "projection_unavailable");
    assert!(tools::command("project", &json!({"runs": 10, "seed": 1})).is_err());
}

fn request(game: &str, family: &str, target: &Value, runs: u32) -> ProjectionRequest {
    serde_json::from_value(json!({
        "book": json_book(game, &json!([{"family": family, "target": target, "stake": 100}])),
        "runs": runs,
    }))
    .unwrap_or_else(|e| unreachable!("request: {e}"))
}

fn quote_service() -> QuoteService {
    LocalLedger::development(ScriptedClock::at(UnixTime(START)), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"))
        .quote_service()
}

/// The node's worker is one thread, named `edge-projection`, at nice 19 (Linux keeps a nice
/// value per thread, read here from /proc as the thread's own field 19).
#[cfg(target_os = "linux")]
#[test]
fn the_worker_is_one_thread_at_nice_19() {
    let projector = Projector::spawn(quote_service(), ProjectorConfig::default())
        .unwrap_or_else(|e| unreachable!("projector: {e}"));
    // A projection answered means the worker has started and set its priority.
    let answered = projector.project(
        &request("american-roulette", "Red", &Value::Null, 5),
        Allowance::Compute,
    );
    assert!(answered.is_ok());
    let tasks = std::fs::read_dir("/proc/self/task").unwrap_or_else(|e| unreachable!("{e}"));
    let nices: Vec<i64> = tasks
        .filter_map(Result::ok)
        .filter(|task| {
            std::fs::read_to_string(task.path().join("comm"))
                .is_ok_and(|comm| comm.trim() == "edge-projection")
        })
        .filter_map(|task| {
            let stat = std::fs::read_to_string(task.path().join("stat")).ok()?;
            // Fields after the parenthesised name: state is field 3, nice is field 19.
            let rest = stat.rsplit_once(')')?.1;
            rest.split_whitespace().nth(16)?.parse().ok()
        })
        .collect();
    assert!(!nices.is_empty(), "no edge-projection thread");
    assert!(nices.iter().all(|nice| *nice == 19), "{nices:?}");
}

/// The queue is bounded: while the worker computes, a request with no room is refused
/// `projection_busy` at once instead of waiting.
#[test]
fn a_full_queue_is_refused_busy() {
    let projector = Projector::spawn(
        quote_service(),
        ProjectorConfig {
            queue: 0,
            ..ProjectorConfig::default()
        },
    )
    .unwrap_or_else(|e| unreachable!("projector: {e}"));
    let long = projector.clone();
    // The slow projection retries until the worker takes it (a rendezvous queue refuses it
    // while the worker is busy with a probe).
    let slow = std::thread::spawn(move || loop {
        match long.project(
            &request("xxxtreme-lightning-roulette", "Straight", &json!(17), 1_000),
            Allowance::Compute,
        ) {
            Err(error) if error.rule() == "projection_busy" => std::thread::yield_now(),
            answered => break answered.is_ok(),
        }
    });
    let mut busy = None;
    for runs in (2..).take(100_000) {
        if slow.is_finished() {
            break;
        }
        if let Err(error) = projector.project(
            &request("american-roulette", "Red", &Value::Null, runs),
            Allowance::Compute,
        ) {
            busy = Some(error.rule());
            break;
        }
    }
    assert_eq!(busy, Some("projection_busy"));
    assert!(slow.join().unwrap_or(false));
}

/// A request the worker refuses still spent its CPU, so it is charged (at least 1 ms):
/// refused requests are not a free way to occupy the node's one worker.
#[test]
fn a_refused_projection_is_charged_its_cpu() {
    let mut server = server();
    let reserved = json!({"runs": 10, "book": json_book("baccarat",
        &json!([{"family": "Player", "target": null, "stake": 100}]))});
    let refused = call(&mut server, "project", &reserved);
    assert_eq!(refused["refused"]["rule"], "projection_method_reserved");
    let reply = call(
        &mut server,
        "project",
        &json!({"runs": 10, "book": red_book(100)}),
    );
    let ok = ok(&reply);
    let cost = ok["cost_ms"].as_u64().unwrap_or_default();
    assert!(
        ok["budget"]["used"].as_u64().unwrap_or_default() > cost,
        "{ok}"
    );
}

/// A table whose listing shows no projection (CR-BJ6 §1, S4's "projection and Runs show the
/// economy's `SharedShoe` reason") refuses `project` of its own book with the listing's words,
/// never the projection worker's developer reservation.
#[test]
fn project_at_a_table_without_projection_is_refused_with_the_listings_reason() {
    for (game, target) in [("blackjack", "hand-1.main"), ("baccarat", "player")] {
        let mut server = server();
        call(&mut server, "open_table", &json!({"game": game}));
        call(&mut server, "select_chip", &json!({"value": 100}));
        call(&mut server, "place", &json!({"target": target, "chips": 1}));
        let tables = call(&mut server, "list_tables", &json!({}));
        let listing = ok(&tables)["tables"]
            .as_array()
            .and_then(|tables| tables.iter().find(|t| t["game"] == game))
            .cloned()
            .unwrap_or_else(|| unreachable!("{game}: {tables}"));
        assert_eq!(listing["projection"]["available"], false, "{listing}");
        let reply = call(&mut server, "project", &json!({"runs": 10}));
        assert_eq!(
            reply["refused"]["rule"], "projection_unavailable",
            "{game}: {reply}"
        );
        assert_eq!(
            reply["refused"]["reason"], listing["projection"]["reason"],
            "{game}: {reply}"
        );
    }
}
