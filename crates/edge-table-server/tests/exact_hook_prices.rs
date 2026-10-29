//! S89: consuming checks for the shared hook formatter. The supplied baseline has no
//! playable Dragon Tiger server module, so these do not certify its 209-hand shoe journey.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    ratio::Ratio,
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    hooks::Tracker,
    protocol::{PublicBook, Unit},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

fn unit() -> Unit {
    Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit: 100,
    }
}

fn record(name: &str, value: &Value) {
    if let Some(dir) = std::env::var_os("S89_EVIDENCE_DIR") {
        let path = std::path::Path::new(&dir).join(format!("{name}.json"));
        std::fs::write(path, serde_json::to_vec_pretty(value).expect("JSON"))
            .expect("write served evidence");
    }
}

#[test]
fn tiny_signed_prices_agree_on_the_math_tag_and_slip_as_exact_fractions() {
    for (index, (cost, edge, back)) in [
        ("1/1000000", "1/1000000%", "1.00 CMLOC"),
        ("-1/1000000", "−1/1000000%", "1.00 CMLOC"),
        ("0", "0.00%", "1.00 CMLOC"),
        ("1", "1.00%", "0.99 CMLOC"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut tracker = Tracker::default();
        tracker.price_lone_bet(Some(("fixture".into(), cost.into(), 100)));
        let book = PublicBook::from([("fixture".into(), 100)]);
        let math = tracker.math(&book, &unit(), Err("no miner"));
        let slip = tracker.slip(cost, 100, 0, None, &unit()).expect("slip");
        record(
            &format!("price-{index}"),
            &json!({"cost": cost, "math": math, "slip": slip}),
        );
        assert_eq!(math.edges["fixture"], edge);
        assert_eq!(slip.house_edge, edge);
        assert_eq!(slip.stake_text, "1.00 CMLOC");
        assert_eq!(slip.expected_back_text, back);
        let price = slip
            .lines
            .iter()
            .find(|line| line.price)
            .expect("price line");
        assert_eq!(price.figure, edge);
        if edge.contains('/') {
            let shown: Ratio = edge
                .trim_end_matches('%')
                .replace('−', "-")
                .parse()
                .expect("fraction");
            let input: Ratio = cost.parse().expect("cost");
            // At stake 100, the numerical percentage is C itself.
            assert_eq!(shown, input);
        }
    }
}

fn run(server: &mut TableServer, command: Command) -> Value {
    let reply = server.execute("S89", command).to_json();
    assert!(reply["ok"].is_object(), "{reply}");
    reply
}

#[test]
fn a_public_minimum_card_keeps_its_exact_nonzero_cost_and_ordinary_slip() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [21; 32])
        .and_then(|ledger| ledger.with_house_donation(Cents(1_000_000_000)))
        .expect("funded development ledger");
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let opened = run(
        &mut server,
        Command::OpenTable {
            game: "mega-ball".into(),
        },
    );
    let start = opened["state"]["balance"].as_i64().expect("balance");
    run(&mut server, Command::SelectChip { value: 1 });
    let placed = run(
        &mut server,
        Command::Place {
            target: "cards".into(),
            chips: 1,
        },
    );
    let quoted = run(&mut server, Command::Quote);
    let committed = run(&mut server, Command::Commit { quote_id: None });
    let state = run(&mut server, Command::State);
    record(
        "minimum-card",
        &json!({"opened": opened, "placed": placed, "quoted": quoted, "committed": committed, "state": state}),
    );

    let cost = "3054906816512897/92303756699000000";
    let quote = &quoted["ok"]["quote"];
    assert_eq!(quote["expected_cost"], cost);
    assert_eq!(quote["credit"], cost);
    assert_eq!(
        quote["quote_id"],
        "346f2773429a47ba88b4b0ff31a2e794b7fcb065eeb5933e8d4e07b7ca9a634f"
    );
    assert_eq!(quote["stake"], 1);
    assert_eq!(quote["fees"], 0);
    assert_eq!(quote["slip"]["stake_text"], "0.01 CMLOC");
    assert_eq!(quote["slip"]["expected_back_text"], "0.01 CMLOC");
    assert_eq!(quote["slip"]["house_edge"], "3.31%");
    // `cards` names the purchase command; the held card is keyed by its ID.
    assert_eq!(placed["state"]["book"], json!({"card-1": 1}));
    assert_eq!(
        placed["math"]["edges"],
        json!({"card-1": quote["slip"]["house_edge"]})
    );
    let events = committed["events"].as_array().expect("events");
    let accepted = events
        .iter()
        .find(|e| e["kind"] == "accepted")
        .expect("accepted");
    assert_eq!(accepted["expected_cost"], cost);
    assert_eq!(accepted["credit"], cost);
    assert_eq!(accepted["stake"], 1);
    assert_eq!(accepted["fees"], 0);
    let settled = events
        .iter()
        .find(|e| e["kind"] == "settled")
        .expect("settled");
    let gross = settled["gross"].as_i64().expect("gross");
    assert_eq!(gross, 0);
    assert_eq!(settled["net"], -1);
    assert_eq!(settled["paid_now"], 0);
    assert_eq!(settled["queued"], 0);
    assert_eq!(settled["net"], gross - 1);
    assert_eq!(state["state"]["balance"], start - 1 + gross);
    assert_eq!(start, 100_000);
    assert_eq!(state["state"]["balance"], 99_999);
    assert_eq!(state["math"]["session"]["expected_cost"], cost);
    assert_eq!(state["math"]["session"]["rounds"], 1);
    assert_eq!(
        state["math"]["session"]["expected_cost_text"],
        "3054906816512897/9230375669900000000 CMLOC"
    );
}
