//! S21: an unpriced book (Blackjack's main, a policy estimate) makes the session's cost
//! unknown: never a smaller exact figure.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    decide::DecideArgs,
    game::GameRegistry,
    hooks::Ledger,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::path::PathBuf;

fn server_with(miner: Option<PathBuf>) -> (TableServer, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [21; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    if let Some(path) = miner {
        server = server.with_miner_status(path);
    }
    (server, clock)
}

fn place(target: &str, chips: u32) -> Command {
    Command::Place {
        target: target.into(),
        chips,
    }
}

/// Plays one Blackjack hand of two chips on the main to its settlement, standing (and
/// declining insurance) at every decision; returns the last reply.
fn blackjack_hand(server: &mut TableServer, clock: &ScriptedClock, request: &mut u32) -> Value {
    server.execute("test", place("hand-1.main", 2));
    clock.advance(20);
    let mut last = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    while last["state"]["phase"] == "deciding" {
        let offers = last["state"]["offers"].clone();
        let pick = |word: &str| {
            offers
                .as_array()
                .into_iter()
                .flatten()
                .find(|offer| offer["action"] == word)
                .cloned()
        };
        let offer = pick("no_insurance")
            .or_else(|| pick("stand"))
            .unwrap_or_else(|| unreachable!("stand or no insurance is offered: {offers}"));
        *request += 1;
        let mut arguments = json!({
            "action": offer["action"],
            "intent": last["state"]["intent"],
            "revision": last["state"]["offers_revision"],
            "request": format!("r{request}"),
        });
        if let Some(target) = offer["target"].as_str() {
            arguments["target"] = json!(target);
        }
        let args: DecideArgs =
            serde_json::from_value(arguments).unwrap_or_else(|e| unreachable!("decide args: {e}"));
        last = server.execute("test", Command::Decide(args)).to_json();
    }
    last
}

#[test]
fn an_unpriced_book_makes_the_session_cost_unknown_never_a_smaller_exact_figure() {
    // The Blackjack main is a policy estimate: the economy accepts it unpriced. Twenty hands
    // of it cost something, so the session's cost is unknown, not 0.00, and so are its
    // mining time and its cost an hour.
    let dir = std::env::temp_dir().join(format!("s21-unpriced-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| unreachable!("{e}"));
    let status = dir.join("status.json");
    std::fs::write(
        &status,
        json!({
            "version": 1, "family": "coremine", "status": "mining", "recipient": "test",
            "currentEpoch": {"epochNumber": "12", "pending": false},
            "totals": {"epochsCollected": 12, "epochsExpired": 0, "rewardTokens": "6000000"},
            "budget": {"budgetLeftLamports": "0", "newEpochFunded": true}
        })
        .to_string(),
    )
    .unwrap_or_else(|e| unreachable!("{e}"));
    let (mut server, clock) = server_with(Some(status));
    server.execute(
        "test",
        Command::OpenTable {
            game: "blackjack".into(),
        },
    );
    let mut request = 0;
    let mut last = Value::Null;
    for _ in 0..20 {
        last = blackjack_hand(&mut server, &clock, &mut request);
    }
    let cost = &last["math"]["session"];
    assert_eq!(cost["rounds"], 20, "{cost}");
    assert_eq!(cost["expected_cost"], "unpriced", "{cost}");
    assert_eq!(cost["expected_cost_text"], "unknown", "{cost}");
    assert_eq!(cost["mining"]["status"], "unknown", "{cost}");
    assert!(cost.get("cost_per_hour_text").is_none(), "{cost}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_ledger_line_priced_by_the_session_cost_goes_unpriced_after_an_unpriced_book() {
    // `{session_cost}` is Σ C like the session's own readout, so an unpriced book leaves it
    // unknown there too: the line is unpriced and prints no figure, never 0.00.
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [21; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut games = GameRegistry::standard();
    let line = json!([{
        "id": "session_spend", "name": "The session so far", "class": "process",
        "kind": "exact", "formula": "session_cost",
        "trigger": {"kind": "command", "command": "commit"}, "off": "opt_in",
        "copy": "{session_cost} over {rounds} rounds"
    }]);
    games.attach_ledger(
        "blackjack",
        Ledger::parse(&line.to_string()).unwrap_or_else(|e| unreachable!("{e:?}")),
    );
    let mut server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    server.execute(
        "test",
        Command::OpenTable {
            game: "blackjack".into(),
        },
    );
    let mut request = 0;
    blackjack_hand(&mut server, &clock, &mut request);
    let entry = server
        .ledger_entries()
        .into_iter()
        .find(|entry| entry.id == "session_spend")
        .unwrap_or_else(|| unreachable!("the attached entry is served"));
    assert!(!entry.priced, "{entry:?}");
    assert!(entry.text.starts_with('—'), "{entry:?}");
}
