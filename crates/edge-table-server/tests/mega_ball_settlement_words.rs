//! MB-76 (CR-MB21): the settlement the browser words a result from. One-card rounds on the
//! funded local server, seeded: every `settled` event carries a net that is the gross less the
//! stake, so a win (net above zero), a push (gross equals the stake, net zero) and no return
//! (gross zero, net the stake) are told apart by the served net and gross alone. The browser's
//! `settled` fixtures (`generated/*.json`) are built with the same relation. A returned stake
//! (a gross between zero and the stake) needs several cards, which the local ledger does not yet
//! admit (CR-MB1, A6): its fixture is the rule crate's, and no served round of it exists.
mod support;

use serde_json::{json, Value};
use support::{serve_with, state_dir, Client};

const STAKE: i64 = 1;

fn settled(events: &Value) -> Value {
    events
        .as_array()
        .and_then(|all| all.iter().find(|e| e["kind"] == "settled"))
        .cloned()
        .unwrap_or_default()
}

/// Plays one-card rounds on a fresh server seeded from `n` until the house's table-hour limit
/// (A2) refuses another; returns each served settlement's (gross, net).
fn rounds_of(n: u8) -> Vec<(i64, i64)> {
    let dir = state_dir(&format!("mb76-settlement-words-{n}"));
    let seed = dir.with_extension("seed");
    std::fs::write(&seed, format!("{n:02x}").repeat(32))
        .unwrap_or_else(|e| unreachable!("seed: {e}"));
    let server = serve_with(
        &dir,
        &[
            "--seed-file",
            seed.to_str().unwrap_or_default(),
            "--house-donation",
            "1000000000",
        ],
    );
    let mut client = Client::connect(&server);
    assert!(client.call("open_table", &json!({"game": "mega-ball"}))["ok"].is_object());
    // 0.01 a card: the most the house admits at genesis capacity (A1, A2).
    assert!(client.call("select_chip", &json!({"value": STAKE}))["ok"].is_object());
    let mut served = Vec::new();
    loop {
        let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
        if !bought["ok"].is_object() {
            return served;
        }
        let drawn = client.call("commit", &json!({}));
        let s = settled(&drawn["events"]);
        assert!(s.is_object(), "{drawn}");
        served.push((
            s["gross"].as_i64().unwrap_or(-1),
            s["net"].as_i64().unwrap_or(-1),
        ));
    }
}

#[test]
fn served_settlements_tell_a_win_a_push_and_no_return_apart_by_net_and_gross() {
    let (mut win, mut push, mut none) = (false, false, false);
    for n in 0..=255u8 {
        for (gross, net) in rounds_of(n) {
            assert_eq!(net, gross - STAKE, "net is the gross less the stake");
            match (net.cmp(&0), gross) {
                (std::cmp::Ordering::Greater, _) => win = true,
                (std::cmp::Ordering::Equal, STAKE) => push = true,
                (std::cmp::Ordering::Less, 0) => none = true,
                (_, g) => unreachable!("one card cannot return {g} of {STAKE}"),
            }
        }
        if win && push && none {
            return;
        }
    }
    unreachable!("256 seeded servers met a win {win}, a push {push} and no return {none}");
}
