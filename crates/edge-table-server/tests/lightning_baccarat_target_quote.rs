//! The hover quote of a target whose maximum is below the selected chip (LB-CX4, Codex
//! 2a498113 finding 2). The table offers 500.00 and 1,000.00 chips, while Tie's maximum is
//! 250.00 and each Pair's 500.00, so an agent or the browser can select a chip the target
//! cannot take. The quote must still answer with the target's facts and its maximum, carry
//! the table's own placement refusal (`target_limit`), and leave the book and the economy's
//! journal untouched; only a commit is admitted, and its validation is unchanged.
mod support;

use serde_json::{json, Value};
use support::{journal, serve_with, state_dir, Client};

const GAME: &str = "lightning-baccarat";

/// Every chip the table offers above a target's own maximum, with that maximum in cents
/// (Tie 250.00, Player Pair and Banker Pair 500.00: the roster's limits).
const ABOVE_MAXIMUM: [(&str, i64, i64); 4] = [
    ("tie", 50_000, 25_000),
    ("tie", 100_000, 25_000),
    ("player_pair", 100_000, 50_000),
    ("banker_pair", 100_000, 50_000),
];

fn quote(client: &mut Client, target: &str) -> Value {
    client.call("quote", &json!({ "target": target }))
}

#[test]
fn a_chip_above_a_targets_maximum_quotes_its_facts_maximum_and_the_tables_refusal() {
    for (target, chip, maximum) in ABOVE_MAXIMUM {
        let dir = state_dir(&format!("lightning-baccarat-target-quote-{target}-{chip}"));
        let server = serve_with(&dir, &[]);
        let mut client = Client::connect(&server);
        client.call("open_table", &json!({ "game": GAME }));
        client.call("select_chip", &json!({ "value": 100 }));
        let placed = client.call("place", &json!({ "target": "player", "chips": 1 }));
        assert!(placed["ok"].is_object(), "{placed}");
        // The same target's facts under a chip it can take, for comparison.
        let within = quote(&mut client, target);
        let within = &within["ok"]["target"];
        assert_eq!(within["limit"], maximum, "{within}");

        let selected = client.call("select_chip", &json!({ "value": chip }));
        let book = selected["state"]["book"].clone();
        assert_eq!(book, json!({ "player": 100 }), "{selected}");
        let written = journal(&dir).0.len();

        let reply = quote(&mut client, target);
        let quoted = &reply["ok"]["target"];
        assert!(
            quoted.is_object(),
            "{target} with the {chip} chip: the quote answers, not refuses: {reply}"
        );
        assert_eq!(quoted["id"], target, "{quoted}");
        assert_eq!(quoted["name"], within["name"], "{quoted}");
        assert_eq!(quoted["payout"], within["payout"], "{quoted}");
        assert_eq!(quoted["payout_line"], within["payout_line"], "{quoted}");
        assert_eq!(quoted["stake"], 0, "{quoted}");
        assert_eq!(quoted["chip"], chip, "{quoted}");
        assert_eq!(quoted["limit"], maximum, "{quoted}");
        // The live maximum is the same with either chip: it never depends on the chip.
        assert_eq!(quoted["live_maximum"], within["live_maximum"], "{quoted}");
        assert_eq!(quoted["live_rule"], within["live_rule"], "{quoted}");
        let live = quoted["live_maximum"].as_i64().unwrap_or(-1);
        assert!((0..=maximum).contains(&live), "{quoted}");
        // The table's own placement refusal, as `place` would give it.
        let refusal = &quoted["admissibility"]["refused"];
        assert_eq!(refusal["rule"], "target_limit", "{quoted}");
        // The cost row prices no stake above the target's maximum.
        let cost = quoted["cost"]["stake"].as_i64().unwrap_or(-1);
        assert!((1..=maximum).contains(&cost), "{quoted}");

        // A quote is a read: no event, the book unchanged and nothing journaled.
        assert_eq!(reply["events"], json!([]), "{reply}");
        assert_eq!(reply["state"]["book"], book, "{reply}");
        assert_eq!(journal(&dir).0.len(), written, "a quote journals nothing");

        // Placing is refused with the same rule, and the book still stands.
        let placing = client.call("place", &json!({ "target": target }));
        assert_eq!(placing["refused"]["rule"], refusal["rule"], "{placing}");
        assert_eq!(placing["state"]["book"], book, "{placing}");
        assert_eq!(
            journal(&dir).0.len(),
            written,
            "a refused place journals nothing"
        );
    }
}

#[test]
fn a_chip_the_target_can_take_still_prices_that_chip() {
    let dir = state_dir("lightning-baccarat-target-quote-within");
    let server = serve_with(&dir, &[]);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({ "game": GAME }));
    client.call("select_chip", &json!({ "value": 50_000 }));
    let reply = quote(&mut client, "player_pair");
    let quoted = &reply["ok"]["target"];
    assert_eq!(quoted["cost"]["stake"], 50_000, "{reply}");
    assert_eq!(quoted["chip"], 50_000, "{reply}");
}
