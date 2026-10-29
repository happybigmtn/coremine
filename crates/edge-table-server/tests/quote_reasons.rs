//! The quote line's reasons (CR-BJ6 §3, grill F24): a `quote` reply carries the economy's own
//! eligibility and unpriced codes, so the shell's formatter can say why a book earns no EDGE
//! without a game's wording.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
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
}

fn call(server: &mut TableServer, tool: &str, args: &Value) -> Value {
    let command = tools::command(tool, args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
    server.execute("test", command).to_json()
}

/// Every available table's quote of a one-chip book on the first target its seated listing
/// names.
fn quotes() -> Vec<(String, Value)> {
    let mut lobby = server();
    let tables = call(&mut lobby, "list_tables", &json!({}));
    let games: Vec<String> = tables["ok"]["tables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|listing| listing["available"] == true)
        .filter_map(|listing| listing["game"].as_str().map(str::to_owned))
        .collect();
    let mut quotes = Vec::new();
    for game in games {
        let mut table = server();
        let opened = call(&mut table, "open_table", &json!({"game": game}));
        let chip = opened["state"]["table"]["chips"][0].clone();
        let seated = call(&mut table, "list_tables", &json!({}));
        let Some(target) = seated["ok"]["tables"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|listing| listing["game"] == game.as_str())
            .and_then(|listing| listing["targets"][0].as_str().map(str::to_owned))
        else {
            continue;
        };
        call(&mut table, "select_chip", &json!({"value": chip}));
        let placed = call(&mut table, "place", &json!({"target": target, "chips": 1}));
        assert!(placed.get("ok").is_some(), "{game}: {placed}");
        let reply = call(&mut table, "quote", &json!({}));
        quotes.push((game, reply["ok"]["quote"].clone()));
    }
    quotes
}

/// Each quote carries the economy's codes: `unpriced` exactly when it has no exact C, and
/// an eligibility of `earns` exactly when it credits EDGE. A game's own slot tests assert its
/// codes where the economy gives one (a shoe table's unpriced Main, for example).
#[test]
fn every_quote_carries_the_economys_eligibility_and_unpriced_codes() {
    let quotes = quotes();
    assert!(!quotes.is_empty(), "no table names a target");
    for (game, quote) in &quotes {
        let unpriced = quote["expected_cost"] == "unpriced";
        assert_eq!(quote["unpriced"].is_string(), unpriced, "{game}: {quote}");
        assert_eq!(
            quote["eligibility"]["status"] == "earns",
            quote["credit"] != "0",
            "{game}: {quote}"
        );
        if quote["eligibility"]["status"] != "earns" {
            assert!(!quote["eligibility"]["reason"].is_null(), "{game}: {quote}");
        }
    }
}
