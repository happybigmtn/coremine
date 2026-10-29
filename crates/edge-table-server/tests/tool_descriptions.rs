//! Game-free tool descriptions (S6; grill log Q132): the MCP tool list teaches the shared
//! grammar and names no game's targets, so an agent at any table is not told to bet on another
//! game's targets. Each table describes itself instead: `list_tables` gives a listed table's
//! example roster targets and the commands only it takes.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
    tools,
};
use serde_json::Value;

/// What a description must not carry: a roster target, a game's furniture or its verb. (A
/// tool's own name, such as `place_neighbours`, is the shared grammar's.)
const GAME_WORDS: [&str; 13] = [
    "straight-",
    "split-",
    "corner-",
    "street-",
    "dozen",
    "column",
    " red",
    "pocket",
    "racetrack",
    "wheel",
    "spin",
    "roulette",
    "american",
];

#[test]
fn no_tool_description_names_a_games_targets() {
    for tool in tools::list() {
        let name = tool["name"].as_str().unwrap_or_default();
        let description = tool["description"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        assert!(!description.is_empty(), "{name} is described");
        for word in GAME_WORDS {
            assert!(
                !description.contains(word),
                "{name}: `{word}` in {description}"
            );
        }
    }
}

#[test]
fn a_table_names_its_own_example_targets_and_commands_in_its_listing() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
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
    let reply = server.execute("test", Command::ListTables).to_json();
    let tables = reply["ok"]["tables"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let open: Vec<&Value> = tables.iter().filter(|t| t["available"] == true).collect();
    assert!(!open.is_empty());
    // American Roulette names its examples; a table that names none leaves its targets to its
    // roster (change request CR-S6-1 asks every open table to name a few).
    let roulette = open
        .iter()
        .find(|t| t["game"] == "american-roulette")
        .unwrap_or_else(|| unreachable!("American Roulette is open"));
    assert!(
        roulette["targets"]
            .as_array()
            .is_some_and(|targets| !targets.is_empty()),
        "American Roulette gives example targets: {roulette}"
    );
    for table in open {
        let targets = table["targets"].as_array().cloned().unwrap_or_default();
        // Every example is a target the table's own `place` takes.
        let game = table["game"].as_str().unwrap_or_default();
        server.execute("test", Command::OpenTable { game: game.into() });
        for target in &targets {
            let target = target.as_str().unwrap_or_default();
            let quoted = server
                .execute(
                    "test",
                    tools::command("quote", &serde_json::json!({ "target": target }))
                        .unwrap_or_else(|e| unreachable!("{e}")),
                )
                .to_json();
            assert!(quoted["refused"].is_null(), "{game}: {target}: {quoted}");
        }
        // Its own commands are tools of the shared grammar.
        let listed: Vec<Value> = tools::list().iter().map(|t| t["name"].clone()).collect();
        for command in table["commands"].as_array().cloned().unwrap_or_default() {
            assert!(
                listed.contains(&command["tool"]),
                "{game}: {command} is a listed tool"
            );
            assert!(
                command["description"]
                    .as_str()
                    .is_some_and(|d| !d.is_empty()),
                "{command}"
            );
        }
    }
}

/// Codex review of MB-41, finding 1: the reads say what a caller behind rounds gets: `state`
/// at the head, its events a round a page with the page's own snapshot in `page_state`.
#[test]
fn the_reads_say_state_is_the_heads_and_a_short_page_carries_its_own() {
    for name in ["state", "events"] {
        let tool = tools::list()
            .into_iter()
            .find(|tool| tool["name"] == name)
            .unwrap_or_else(|| unreachable!("{name} is listed"));
        let description = tool["description"].as_str().unwrap_or_default();
        for words in [
            "page_state",
            "page_math",
            "at the head",
            "one round whole a page",
        ] {
            assert!(
                description.contains(words),
                "{name}: `{words}` in {description}"
            );
        }
    }
}
