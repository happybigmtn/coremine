//! Blackjack's walking skeleton (seam S4) over MCP through the stdio proxy of the real binary
//! on the local ledger: hands dealt through the table seat, each waiting for `decide` until
//! the call that ends the players' turn settles it. The assertions are on the public stream,
//! the served snapshot (the stream's fold) and the economy's own exported journal.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use support::{journal_available, serve, serve_with, state_dir, Client};

const GAME: &str = "blackjack";

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// Calls `tool` and checks that the fold of the whole stream is the served snapshot.
fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    let all = client.call("events", &json!({"since": 0}));
    let events: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
        .unwrap_or_else(|e| unreachable!("events decode: {e}: {all}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        reply["state"],
        "the fold of the stream is the served snapshot after {tool}"
    );
    reply
}

#[test]
fn an_agent_plays_three_hands_deciding_over_mcp_and_the_balance_is_the_journals() {
    let dir = state_dir("blackjack-mcp");
    let server = serve(&dir);
    let mut client = Client::connect(&server);

    let tables = client.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|t| t["game"] == GAME))
        .cloned()
        .unwrap_or_else(|| unreachable!("listed: {tables}"));
    assert_eq!(listing["available"], true, "{listing}");
    assert_eq!(listing["projection"]["available"], false, "{listing}");

    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    let actions: Vec<&str> = opened["state"]["table"]["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|action| action["id"].as_str())
        .collect();
    assert_eq!(
        actions,
        [
            "hit",
            "stand",
            "double",
            "split",
            "insurance",
            "no_insurance"
        ]
    );
    assert_eq!(opened["state"]["balance"], journal_available(&dir));

    let mut request = 0;
    for round in 0..3 {
        step(&mut client, "select_chip", &json!({"value": 100}));
        step(
            &mut client,
            "place",
            &json!({"target": "hand-1.main", "chips": 2}),
        );
        // The quote line's codes are the economy's (grill F24, CR-BJ6 §3; ECONOMY §3.11,
        // D25): the Main is a policy estimate, with no exact cost, and the economy names the
        // unqualified decision policy as why it earns nothing.
        let quote = client.call("quote", &json!({}));
        let quote = &quote["ok"]["quote"];
        assert_eq!(quote["expected_cost"], "unpriced", "{quote}");
        assert_eq!(quote["unpriced"], "policy_estimate", "{quote}");
        assert_ne!(quote["eligibility"]["status"], "earns", "{quote}");
        assert_eq!(
            quote["eligibility"]["reason"], "decision_policy_unqualified",
            "{quote}"
        );
        let dealt = step(&mut client, "commit", &json!({}));
        let all = kinds(&dealt);
        assert_eq!(
            all[..2],
            ["committed", "accepted"],
            "round {round}: {all:?}"
        );
        let mut last = dealt;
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
            request += 1;
            let mut arguments = json!({
                "action": offer["action"],
                "intent": last["state"]["intent"],
                "revision": last["state"]["offers_revision"],
                "request": format!("r{request}"),
            });
            if let Some(target) = offer["target"].as_str() {
                arguments["target"] = json!(target);
            }
            last = step(&mut client, "decide", &arguments);
            assert!(last["ok"].is_object(), "{last}");
        }
        let all: Vec<String> = kinds(&last)
            .into_iter()
            .filter(|kind| kind != "shoe")
            .collect();
        // BJ-03: the settled stage's game state follows the outcome (grill Q99, G2).
        assert_eq!(
            all[all.len() - 4..],
            ["outcome_determined", "game_state", "settled", "credited"],
            "round {round} settles in the call that ends it: {all:?}"
        );
        assert!(all.contains(&"turned".to_owned()), "{all:?}");
        assert_eq!(last["state"]["phase"], "open");
        assert_eq!(
            last["state"]["balance"],
            journal_available(&dir),
            "round {round}: the balance is the economy journal's"
        );
    }
}

/// The journeys' seed (`blackjack_browser_seed.rs`, `SEED_HEX` in
/// `web/journeys/blackjack/decisions.journey.ts`): on a Main of 2.00 on spot 3 it deals an ace
/// up (insurance, then a hit that goes on and a stand), a pair (split, both hands stood) and a
/// two-card hand to double.
const JOURNEY_SEED_HEX: &str = "020d5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

/// The added principal each scripted decision pays: insurance half the Main, a split and a
/// double one Main; the rest add nothing.
fn paid(action: &str) -> Option<i64> {
    match action {
        "insurance" => Some(100),
        "split" | "double" => Some(200),
        _ => None,
    }
}

/// One decision's reply over MCP: it starts with `decided`; a paid decision carries exactly
/// one `stake_added` of its whole amount, a free one none; a hit deals the hand's third card
/// and the round goes on deciding.
fn assert_decision(action: &str, last: &Value) {
    let all = kinds(last);
    assert_eq!(all.first().map(String::as_str), Some("decided"), "{all:?}");
    let added: Vec<&Value> = last["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "stake_added")
        .collect();
    match paid(action) {
        Some(amount) => {
            assert_eq!(added.len(), 1, "one stake_added for {action}: {all:?}");
            assert_eq!(added[0]["amount"], amount, "{action}: {}", added[0]);
            assert_eq!(added[0]["stake_kind"], action, "{}", added[0]);
        }
        None => assert!(added.is_empty(), "{action} adds nothing: {all:?}"),
    }
    if action == "hit" {
        let dealt: Vec<&Value> = last["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|event| event["kind"] == "dealt")
            .collect();
        assert_eq!(
            (
                dealt.first().map(|e| &e["spot"]),
                dealt.first().map(|e| &e["index"])
            ),
            (Some(&json!("hand-3/1")), Some(&json!(2))),
            "the hit deals the hand's third card first: {all:?}"
        );
        assert_eq!(last["state"]["phase"], "deciding", "the hit goes on");
    }
}

/// BJ-25 #4 (S4 acceptance "MCP hit then stand"): over the real binary's stdio proxy an agent
/// hits, then stands, and in further rounds splits and doubles. After the hit a card is dealt
/// to the hand; each decision's reply starts its stage with `decided`; a paid decision carries
/// exactly one `stake_added` of its whole amount; and after every round the served balance is
/// the economy journal's.
#[test]
fn an_agent_hits_stands_splits_and_doubles_over_mcp_and_the_balance_is_the_journals() {
    let dir = state_dir("blackjack-mcp-decisions");
    let seed = dir.with_extension("seed");
    std::fs::write(&seed, format!("{JOURNEY_SEED_HEX}\n"))
        .unwrap_or_else(|e| unreachable!("seed: {e}"));
    let server = serve_with(&dir, &["--seed-file", &seed.to_string_lossy()]);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));

    let script: [&[&str]; 3] = [
        &["insurance", "hit", "stand"],
        &["split", "stand", "stand"],
        &["double"],
    ];
    let mut request = 0;
    let mut taken = Vec::new();
    for (round, actions) in script.iter().enumerate() {
        step(&mut client, "select_chip", &json!({"value": 100}));
        let placed = step(
            &mut client,
            "place",
            &json!({"target": "hand-3.main", "chips": 2}),
        );
        assert!(placed["ok"].is_object(), "{placed}");
        let mut last = step(&mut client, "commit", &json!({}));
        assert_eq!(last["state"]["phase"], "deciding", "round {round}: {last}");
        for action in *actions {
            let offer = last["state"]["offers"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|offer| offer["action"] == *action)
                .cloned()
                .unwrap_or_else(|| unreachable!("round {round}: {action} offered: {last}"));
            request += 1;
            let mut arguments = json!({
                "action": action,
                "intent": last["state"]["intent"],
                "revision": last["state"]["offers_revision"],
                "request": format!("agent-{request}"),
            });
            if let Some(target) = offer["target"].as_str() {
                arguments["target"] = json!(target);
            }
            last = step(&mut client, "decide", &arguments);
            assert!(last["ok"].is_object(), "round {round} {action}: {last}");
            assert_decision(action, &last);
            taken.push((*action).to_owned());
        }
        assert_eq!(
            last["state"]["phase"], "open",
            "round {round} settles: {last}"
        );
        let all = kinds(&last);
        assert!(
            all.contains(&"settled".to_owned()) && all.contains(&"credited".to_owned()),
            "round {round}: {all:?}"
        );
        assert_eq!(
            last["state"]["balance"],
            journal_available(&dir),
            "round {round}: the balance is the economy journal's"
        );
    }
    assert_eq!(
        taken,
        [
            "insurance",
            "hit",
            "stand",
            "split",
            "stand",
            "stand",
            "double"
        ]
    );
}
