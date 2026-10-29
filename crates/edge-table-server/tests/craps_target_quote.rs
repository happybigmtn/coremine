//! CR-23: `quote {target}` answers at the Craps table for every base target, for the odds
//! behind a point and behind a travelled Come, and refuses odds that nothing backs, with the
//! server's own reason. Pricing, maxima and refusals come from the Rust rule crate.
mod support;

use craps_terminal::craps::demo::{odds_ratio, Bet, DemoTable, POINTS};
use edge_table_server::{backend::local::DEVELOPMENT, seat::table_seed};
use rand::{rngs::StdRng, Rng as _, SeedableRng as _};
use serde_json::{json, Value};
use std::path::Path;
use support::{
    reach::{issue, Mcp},
    serve_with,
    socket::authority,
    state_dir, Client, Server,
};

fn must<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| unreachable!("{e:?}"))
}

fn assert_ok(reply: &Value) {
    assert!(reply["ok"].is_object(), "{reply}");
}

fn serve_seed(dir: &Path, seed: u8) -> Server {
    let path = dir.with_extension("seed");
    must(std::fs::write(&path, format!("{seed:02x}").repeat(32)));
    serve_with(dir, &["--seed-file", path.to_str().unwrap_or_default()])
}

/// The first seed whose first roll sets a point (the Pass stays up), and the point.
fn point_seed() -> (u8, u8) {
    for seed in 1..=255 {
        let mut rng = StdRng::seed_from_u64(table_seed(&[seed; 32], DEVELOPMENT, "craps", 0));
        let mut table = DemoTable::default();
        must(table.place(Bet::Pass, 500));
        let dice = [rng.random_range(1..=6_u8), rng.random_range(1..=6_u8)];
        must(table.roll(dice));
        if let Some(point) = table.point {
            return (seed, point);
        }
    }
    unreachable!("no point seed")
}

/// A seed whose second roll travels a Come to a number while the Pass point stays up:
/// the Pass point and the Come's number.
fn travel_seed() -> (u8, u8, u8) {
    for seed in 1..=255 {
        let mut rng = StdRng::seed_from_u64(table_seed(&[seed; 32], DEVELOPMENT, "craps", 0));
        let mut throw = || [rng.random_range(1..=6_u8), rng.random_range(1..=6_u8)];
        let mut table = DemoTable::default();
        must(table.place(Bet::Pass, 500));
        must(table.roll(throw()));
        let Some(point) = table.point else { continue };
        must(table.place(Bet::Come, 500));
        must(table.roll(throw()));
        let travelled = table
            .wagers()
            .iter()
            .find(|w| w.bet == Bet::Come)
            .and_then(|w| w.point);
        if let (Some(number), Some(_)) = (travelled, table.point) {
            return (seed, point, number);
        }
    }
    unreachable!("no travel seed")
}

fn open(name: &str, seed: u8) -> (Server, Client) {
    let dir = state_dir(name);
    let server = serve_seed(&dir, seed);
    let mut client = Client::connect(&server);
    assert_ok(&client.call("open_table", &json!({"game": "craps"})));
    assert_ok(&client.call("select_chip", &json!({"value": 500})));
    (server, client)
}

fn target(client: &mut Client, id: &str) -> Value {
    client.call("quote", &json!({"target": id}))
}

#[test]
fn every_base_target_answers_with_its_payout_and_maxima() {
    let (_server, mut client) = open("craps-tq-base", 5);
    let ids: Vec<String> = Bet::all().iter().map(|bet| bet.target_id()).collect();
    assert_eq!(ids.len(), 28);
    for bet in Bet::all() {
        let id = bet.target_id();
        let reply = target(&mut client, &id);
        let view = &reply["ok"]["target"];
        assert!(view.is_object(), "{id}: {reply}");
        assert_eq!(view["id"], json!(id), "{reply}");
        assert_eq!(view["limit"], json!(bet.limit()), "{id}: {reply}");
        assert!(view["payout"].is_number(), "{id}: {reply}");
        assert_eq!(view["name"], json!(bet.label()), "{id}: {reply}");
        // At the come-out the line and one-roll bets can take a chip; Come needs a point.
        let live = view["live_maximum"].as_i64().unwrap_or(-1);
        // The live maximum is the most one more stake could add under the table and the
        // ledger's own limit; Come needs a point, so it takes nothing at the come-out.
        if matches!(bet, Bet::Come | Bet::DontCome) {
            assert_eq!(live, 0, "{id}: {reply}");
            assert_eq!(
                view["admissibility"]["refused"]["rule"], "unavailable",
                "{id}: {reply}"
            );
        } else {
            assert!(live > 0 && live <= bet.limit(), "{id}: {reply}");
            assert!(view["live_rule"].is_string(), "{id}: {reply}");
        }
    }
}

#[test]
fn pass_odds_with_a_point_answer_the_points_odds_and_the_flat_as_maximum() {
    let (seed, point) = point_seed();
    let (_server, mut client) = open("craps-tq-odds", seed);
    assert_ok(&client.call("place", &json!({"target": "craps.pass", "chips": 1})));
    assert_ok(&client.call("commit", &json!({})));
    let reply = target(&mut client, "craps.pass.odds");
    let view = &reply["ok"]["target"];
    let (n, d) = odds_ratio(point, false);
    assert_eq!(view["id"], "craps.pass.odds", "{reply}");
    assert_eq!(view["payout_line"], json!(format!("{n}:{d}")), "{reply}");
    assert_eq!(view["limit"], 500, "{reply}");
    // The odds ride the Pass's own draw (CR-34): the room is the flat's 1x, not zero.
    assert_eq!(view["live_maximum"], 500, "{reply}");
    assert_eq!(view["admissibility"], json!({"ok": true}), "{reply}");
    // Odds taken use up the room.
    assert_ok(&client.call("place", &json!({"target": "craps.pass.odds", "chips": 1})));
    let after = target(&mut client, "craps.pass.odds");
    assert_eq!(after["ok"]["target"]["stake"], 500, "{after}");
    assert_eq!(after["ok"]["target"]["live_maximum"], 0, "{after}");
}

#[test]
fn odds_with_no_point_refuse_with_the_servers_reason() {
    let (_server, mut client) = open("craps-tq-nopoint", 5);
    let reply = target(&mut client, "craps.pass.odds");
    assert_eq!(reply["refused"]["rule"], "odds_unavailable", "{reply}");
    assert!(
        reply["refused"]["reason"]
            .as_str()
            .is_some_and(|r| r.contains("Odds need")),
        "{reply}"
    );
}

#[test]
fn a_come_contracts_odds_answer_after_it_travels() {
    let (seed, _point, number) = travel_seed();
    let (_server, mut client) = open("craps-tq-come", seed);
    assert_ok(&client.call("place", &json!({"target": "craps.pass", "chips": 1})));
    assert_ok(&client.call("commit", &json!({})));
    assert_ok(&client.call("place", &json!({"target": "craps.come", "chips": 1})));
    assert_ok(&client.call("commit", &json!({})));
    let id = format!("craps.come.{number}.odds");
    let reply = target(&mut client, &id);
    let view = &reply["ok"]["target"];
    let (n, d) = odds_ratio(number, false);
    assert_eq!(view["id"], json!(id), "{reply}");
    assert_eq!(view["payout_line"], json!(format!("{n}:{d}")), "{reply}");
    assert_eq!(view["limit"], 500, "{reply}");
}

#[test]
fn mcp_and_the_browser_socket_answer_the_same_quote_for_the_same_state() {
    let (seed, _) = point_seed();
    let (_server, mut client) = open("craps-tq-same-a", seed);
    assert_ok(&client.call("place", &json!({"target": "craps.pass", "chips": 1})));
    assert_ok(&client.call("commit", &json!({})));

    let dir = state_dir("craps-tq-same-b");
    let token = issue(
        &dir,
        &["--name", "player", "--label", "agent", "--role", "writer"],
    );
    let server = serve_seed(&dir, seed);
    let mut mcp = must(Mcp::open(&authority(&server.url), &token));
    assert_ok(&mcp.call("open_table", &json!({"game": "craps"})));
    assert_ok(&mcp.call("select_chip", &json!({"value": 500})));
    assert_ok(&mcp.call("place", &json!({"target": "craps.pass", "chips": 1})));
    assert_ok(&mcp.call("commit", &json!({})));
    for id in [
        "craps.pass.odds",
        "craps.field",
        "craps.win.6",
        "craps.come",
    ] {
        let browser = target(&mut client, id);
        let agent = mcp.call("quote", &json!({"target": id}));
        assert_eq!(browser["ok"]["target"], agent["ok"]["target"], "{id}");
    }
}

#[test]
fn every_base_target_still_answers_with_a_point_on() {
    let (seed, _) = point_seed();
    let (_server, mut client) = open("craps-tq-pointon", seed);
    assert_ok(&client.call("place", &json!({"target": "craps.pass", "chips": 1})));
    assert_ok(&client.call("commit", &json!({})));
    for bet in Bet::all() {
        let id = bet.target_id();
        let reply = target(&mut client, &id);
        let view = &reply["ok"]["target"];
        assert!(view.is_object(), "{id}: {reply}");
        assert_eq!(view["limit"], json!(bet.limit()), "{id}: {reply}");
        assert!(view["live_maximum"].is_i64(), "{id}: {reply}");
    }
    // The Pass is up and cannot take another chip; Come now can.
    let pass = target(&mut client, "craps.pass");
    assert_eq!(pass["ok"]["target"]["live_maximum"], 0, "{pass}");
    let come = target(&mut client, "craps.come");
    assert!(
        come["ok"]["target"]["live_maximum"].as_i64().unwrap_or(0) > 0,
        "{come}"
    );
}

// ---- CR-34: target quotes agree with what the journal admits ----

/// The first seed whose first roll sets `point` under a Pass.
fn seed_for(point: u8) -> u8 {
    for seed in 1..=255 {
        let mut rng = StdRng::seed_from_u64(table_seed(&[seed; 32], DEVELOPMENT, "craps", 0));
        let mut table = DemoTable::default();
        must(table.place(Bet::Pass, 500));
        let dice = [rng.random_range(1..=6_u8), rng.random_range(1..=6_u8)];
        must(table.roll(dice));
        if table.point == Some(point) {
            return seed;
        }
    }
    unreachable!("no seed sets {point}")
}

/// A writer agent over MCP on `seed`, at the table with `chip` selected.
fn agent(name: &str, seed: u8, chip: i64) -> (Server, Mcp) {
    let dir = state_dir(name);
    let token = issue(
        &dir,
        &["--name", "player", "--label", "agent", "--role", "writer"],
    );
    let server = serve_seed(&dir, seed);
    let mut mcp = must(Mcp::open(&authority(&server.url), &token));
    assert_ok(&mcp.call("open_table", &json!({"game": "craps"})));
    assert_ok(&mcp.call("select_chip", &json!({"value": chip})));
    (server, mcp)
}

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}

/// Codex 562c83ff blocking 1 and non-blocking 1: on each point (4, 5, 6 and the matching 10,
/// 9, 8) the Pass odds quote prices the point's odds, caps them at the flat, and reads the
/// ledger on the contract's own draw: the room a chip leaves, and an admission that agrees
/// with the plan quote and with the book the commit accepts.
#[test]
fn mcp_pass_odds_on_every_point_quote_the_contracts_draw_and_agree_with_the_commit() {
    for point in POINTS {
        let seed = seed_for(point);
        let (_server, mut mcp) = agent(&format!("craps-tq34-odds-{point}"), seed, 500);
        assert_ok(&mcp.call("place", &json!({"target": "craps.pass", "chips": 1})));
        let rolled = mcp.call("commit", &json!({}));
        assert_eq!(rolled["state"]["locked"], json!(["craps.pass"]), "{rolled}");
        assert_ok(&mcp.call("select_chip", &json!({"value": 100})));

        let reply = mcp.call("quote", &json!({"target": "craps.pass.odds"}));
        let view = &reply["ok"]["target"];
        let (n, d) = odds_ratio(point, false);
        assert_eq!(
            view["payout_line"],
            json!(format!("{n}:{d}")),
            "{point}: {reply}"
        );
        assert_eq!(
            view["name"],
            json!(format!("Pass Line odds on {point}")),
            "{reply}"
        );
        assert_eq!(view["limit"], 500, "the 1x cap is the flat: {reply}");
        assert_eq!(view["stake"], 0, "{reply}");
        assert_eq!(view["live_maximum"], 500, "{point}: {reply}");
        assert_eq!(
            view["admissibility"],
            json!({"ok": true}),
            "{point}: {reply}"
        );

        // One chip of 100 leaves 400 of room under the flat.
        assert_ok(&mcp.call("place", &json!({"target": "craps.pass.odds", "chips": 1})));
        let after = mcp.call("quote", &json!({"target": "craps.pass.odds"}));
        assert_eq!(after["ok"]["target"]["stake"], 100, "{after}");
        assert_eq!(
            after["ok"]["target"]["live_maximum"], 400,
            "{point}: {after}"
        );
        assert_eq!(
            after["ok"]["target"]["admissibility"],
            json!({"ok": true}),
            "{point}: {after}"
        );
        assert_ok(&mcp.call("place", &json!({"target": "craps.pass.odds", "chips": 4})));
        let full = mcp.call("quote", &json!({"target": "craps.pass.odds"}));
        assert_eq!(full["ok"]["target"]["stake"], 500, "{full}");
        assert_eq!(full["ok"]["target"]["live_maximum"], 0, "{full}");
        assert_eq!(
            full["ok"]["target"]["admissibility"]["refused"]["rule"], "odds_cap",
            "{full}"
        );

        // The whole plan is admitted, and the commit accepts the 500 odds book.
        let plan = mcp.call("quote", &json!({}));
        assert_eq!(
            plan["ok"]["quote"]["admissibility"],
            json!({"ok": true}),
            "{plan}"
        );
        let committed = mcp.call("commit", &json!({}));
        assert_ok(&committed);
        let accepted = events_of(&committed, "accepted");
        assert_eq!(accepted.len(), 1, "{point}: {committed}");
        assert_eq!(accepted[0]["stake"], 500, "{point}: {committed}");
    }
}

/// Codex 562c83ff blocking 2: one more chip on Win 6 is checked in the one-roll book it
/// joins (with the Hardway 6), as the plan quote and the commit check it.
#[test]
fn mcp_win_6_chip_is_admitted_or_refused_in_its_joint_book_as_the_commit_does() {
    let (_server, mut mcp) = agent("craps-tq34-joint-refused", 5, 50);
    assert_ok(&mcp.call("place", &json!({"target": "craps.win.6", "chips": 1068})));
    assert_ok(&mcp.call("place", &json!({"target": "craps.hardway.6", "chips": 853})));
    let target = mcp.call("quote", &json!({"target": "craps.win.6"}));
    let said = target["ok"]["target"]["admissibility"].clone();
    assert!(said.is_object(), "{target}");
    assert_ok(&mcp.call("place", &json!({"target": "craps.win.6", "chips": 1})));
    let plan = mcp.call("quote", &json!({}));
    let planned = plan["ok"]["quote"]["admissibility"].clone();
    assert_eq!(planned["refused"]["rule"], "A6", "{plan}");
    assert_eq!(said, planned, "target {target} vs plan {plan}");
    let committed = mcp.call("commit", &json!({}));
    assert!(events_of(&committed, "accepted").is_empty(), "{committed}");
    assert_eq!(committed["refused"]["rule"], "A6", "{committed}");
    assert_eq!(
        committed["refused"]["live_limit"], planned["refused"]["live_limit"],
        "{committed}"
    );

    // A joint book well inside the house's capacity: admitted by all three.
    let (_server, mut mcp) = agent("craps-tq34-joint-admitted", 5, 50);
    assert_ok(&mcp.call("place", &json!({"target": "craps.win.6", "chips": 10})));
    assert_ok(&mcp.call("place", &json!({"target": "craps.hardway.6", "chips": 10})));
    let target = mcp.call("quote", &json!({"target": "craps.win.6"}));
    assert_eq!(
        target["ok"]["target"]["admissibility"],
        json!({"ok": true}),
        "{target}"
    );
    assert_ok(&mcp.call("place", &json!({"target": "craps.win.6", "chips": 1})));
    let plan = mcp.call("quote", &json!({}));
    assert_eq!(
        plan["ok"]["quote"]["admissibility"],
        json!({"ok": true}),
        "{plan}"
    );
    let committed = mcp.call("commit", &json!({}));
    let accepted = events_of(&committed, "accepted");
    assert_eq!(accepted.len(), 1, "{committed}");
    assert_eq!(accepted[0]["stake"], 1050, "{committed}");
}

/// Codex 562c83ff non-blocking 2: a malformed odds ID is an unknown target, as placement
/// says; `odds_unavailable` is for a well-formed ID whose contract is not established.
#[test]
fn mcp_malformed_odds_ids_are_unknown_and_absent_contracts_unavailable() {
    let (_server, mut mcp) = agent("craps-tq34-ids", 5, 500);
    for id in [
        "craps.pass.bogus.odds",
        "craps.pass.6.odds",
        "craps.pass.odds.odds",
        "craps.come.bogus.odds",
        "craps.come.7.odds",
        "craps.come.4.1.odds",
        "craps.come.4.02.odds",
        "craps.come.4.2.x.odds",
        "craps.field.odds",
    ] {
        let quoted = mcp.call("quote", &json!({"target": id}));
        assert_eq!(
            quoted["refused"]["rule"], "unknown_target",
            "{id}: {quoted}"
        );
        let placed = mcp.call("place", &json!({"target": id, "chips": 1}));
        assert_eq!(
            placed["refused"]["rule"], "unknown_target",
            "{id}: {placed}"
        );
    }
    for id in [
        "craps.pass.odds",
        "craps.dont-pass.odds",
        "craps.come.4.odds",
        "craps.dont-come.10.odds",
        "craps.come.6.2.odds",
    ] {
        let quoted = mcp.call("quote", &json!({"target": id}));
        assert_eq!(
            quoted["refused"]["rule"], "odds_unavailable",
            "{id}: {quoted}"
        );
    }
}

/// CR-34 review round 1 (blocking): a chip on Any Craps joins the one-roll book, which the
/// roll submits before the Don't Pass contract's book; the chip's exposure tips that later,
/// otherwise admitted book over A6. The target's admissibility is that refusal, as the plan
/// quote and the commit give it.
#[test]
fn mcp_a_chip_that_tips_a_later_book_is_refused_as_the_plan_and_the_commit_refuse_it() {
    let (_server, mut mcp) = agent("craps-tq34-later-book", 5, 50);
    assert_ok(&mcp.call(
        "place",
        &json!({"target": "craps.dont-pass", "chips": 1440}),
    ));
    let alone = mcp.call("quote", &json!({}));
    assert_eq!(
        alone["ok"]["quote"]["admissibility"],
        json!({"ok": true}),
        "{alone}"
    );
    assert_eq!(alone["ok"]["quote"]["stake"], 72_000, "{alone}");

    let target = mcp.call("quote", &json!({"target": "craps.craps"}));
    let said = target["ok"]["target"]["admissibility"].clone();
    assert!(said.is_object(), "{target}");
    assert_ok(&mcp.call("place", &json!({"target": "craps.craps", "chips": 1})));
    let plan = mcp.call("quote", &json!({}));
    let planned = plan["ok"]["quote"]["admissibility"].clone();
    assert_eq!(planned["refused"]["rule"], "A6", "{plan}");
    assert_eq!(said, planned, "target {target} vs plan {plan}");

    // The commit accepts the Any Craps book and refuses the Don't Pass under A6.
    let committed = mcp.call("commit", &json!({}));
    assert_ok(&committed);
    let accepted = events_of(&committed, "accepted");
    assert_eq!(accepted.len(), 1, "{committed}");
    assert_eq!(accepted[0]["stake"], 50, "{committed}");
    let refused = committed.to_string();
    assert!(refused.contains("Refused before roll: A6"), "{committed}");
}
