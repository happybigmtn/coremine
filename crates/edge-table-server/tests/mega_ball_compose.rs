//! Gilt Ball compose (MB-03): an agent composes a book over MCP with the shared command
//! grammar, and the table refuses at purchase in the order table rules, balance, house.
//! The local ledger admits one card per round (CR-MB1, "Measured"), so the live journeys
//! compose one-card books; books of many cards are composed on server-built fixtures (the
//! module with a fixture house), through the same `GameModule` commands.
mod support;

use serde_json::{json, Value};
use std::path::Path;
use support::{journal, serve_with, state_dir, Client, Server};

const GAME: &str = "mega-ball";
/// The journeys' opt-in development house donation (CR-MB1, option 1).
const DONATION: &str = "1000000000";

fn funded(dir: &Path, options: &[&str]) -> Server {
    let mut all = vec!["--house-donation", DONATION];
    all.extend_from_slice(options);
    serve_with(dir, &all)
}

fn kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .map(|events| {
            events
                .iter()
                .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn journal_len(dir: &Path) -> usize {
    journal(dir).0.len()
}

/// A funded server with the table open and the 0.01 price selected.
fn opened(name: &str) -> (std::path::PathBuf, Server, Client) {
    let dir = state_dir(name);
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 1}));
    (dir, server, client)
}

#[test]
fn the_public_book_lists_each_card_by_its_id_at_the_card_price() {
    let (dir, _server, mut client) = opened("mb-compose-ids");
    let before = journal_len(&dir);
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(bought["ok"].is_object(), "{bought}");
    assert_eq!(kinds(&bought["events"]), ["book_changed", "game_state"]);
    let state = &bought["state"];
    assert_eq!(state["book"], json!({"card-1": 1}));
    assert_eq!(state["total_bet"], 1);
    let game = &state["game"];
    assert_eq!(game["price"], 1);
    assert_eq!(game["purchases"], json!([1]));
    assert_eq!(game["cards"][0]["id"], "card-1");
    assert_eq!(
        game["cards"][0]["numbers"].as_array().map(Vec::len),
        Some(25)
    );
    assert_eq!(game["cards"][0]["numbers"][12], 0, "the free centre");
    assert_eq!(journal_len(&dir), before, "a purchase journals nothing");
}

fn refused(reply: &Value) -> (&str, &str) {
    assert!(reply.get("ok").is_none(), "accepted: {reply}");
    (
        reply["refused"]["rule"].as_str().unwrap_or_default(),
        reply["refused"]["reason"].as_str().unwrap_or_default(),
    )
}

fn place(client: &mut Client, chips: u32) -> Value {
    client.call("place", &json!({"target": "cards", "chips": chips}))
}

#[test]
fn reprice_removal_and_clear_are_book_edits_that_undo_restores() {
    let (dir, _server, mut client) = opened("mb-compose-undo");
    let before = journal_len(&dir);
    let bought = place(&mut client, 1);
    let card = bought["state"]["game"]["cards"][0].clone();
    let balance = bought["state"]["balance"].as_i64().unwrap_or_default();

    // A reprice of the held card: one edit, the chip and the card's price together.
    let repriced = client.call("select_chip", &json!({"value": 2}));
    assert_eq!(
        kinds(&repriced["events"]),
        ["chip_selected", "book_changed", "game_state"]
    );
    assert_eq!(repriced["state"]["book"], json!({"card-1": 2}));
    assert_eq!(repriced["state"]["chip"], 2);
    assert_eq!(repriced["state"]["game"]["price"], 2);
    assert_eq!(repriced["state"]["balance"], balance - 1);
    assert_eq!(repriced["state"]["game"]["cards"][0], card, "the same card");
    let undone = client.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({"card-1": 1}));
    assert_eq!(
        undone["state"]["chip"], 1,
        "the chip follows the restored price"
    );

    // Removal by ID, and by the purchase target (the newest card); undo brings it back.
    for target in ["card-1", "cards"] {
        let removed = client.call("remove", &json!({"target": target}));
        assert_eq!(kinds(&removed["events"]), ["book_changed", "game_state"]);
        assert_eq!(removed["state"]["book"], json!({}), "{target}");
        assert_eq!(removed["state"]["game"]["cards"], json!([]));
        let back = client.call("undo", &json!({}));
        assert_eq!(back["state"]["book"], json!({"card-1": 1}), "{target}");
        assert_eq!(back["state"]["game"]["cards"][0], card);
    }

    // Clear is an edit like any other.
    let cleared = client.call("clear", &json!({}));
    assert_eq!(cleared["state"]["book"], json!({}));
    let back = client.call("undo", &json!({}));
    assert_eq!(back["state"]["game"]["cards"][0], card);
    assert_eq!(back["state"]["game"]["purchases"], json!([1]));

    // Undo of the purchase itself; then nothing is left to undo.
    let unbought = client.call("undo", &json!({}));
    assert_eq!(unbought["state"]["book"], json!({}));
    assert_eq!(
        refused(&client.call("undo", &json!({}))),
        ("nothing_to_undo", "No book edit to take back")
    );
    // A later purchase takes a new ID: IDs are never reused within the session.
    let again = place(&mut client, 1);
    assert_eq!(again["state"]["book"], json!({"card-2": 1}));
    assert_ne!(again["state"]["game"]["cards"][0], card, "a fresh card");
    assert_eq!(journal_len(&dir), before, "no edit journals anything");
}

#[test]
fn every_refusal_of_the_grammar_is_a_value_with_its_text() {
    let (dir, _server, mut client) = opened("mb-compose-refusals");
    let before = journal_len(&dir);
    let cases = [
        (
            "remove",
            json!({"target": "cards"}),
            "nothing_on_target",
            "cards is not a card you hold",
        ),
        (
            "remove",
            json!({"target": "card-9"}),
            "nothing_on_target",
            "card-9 is not a card you hold",
        ),
        (
            "remove",
            json!({"target": "red"}),
            "unknown_target",
            "red is not on this table",
        ),
        ("clear", json!({}), "nothing_on_target", "No card is bought"),
        (
            "undo",
            json!({}),
            "nothing_to_undo",
            "No book edit to take back",
        ),
        (
            "rebet",
            json!({}),
            "nothing_to_rebet",
            "No round to repeat yet",
        ),
        (
            "double",
            json!({}),
            "not_at_this_table",
            "This table has no such command",
        ),
        (
            "place_neighbours",
            json!({"centre": "straight-17"}),
            "not_at_this_table",
            "This table has no such command",
        ),
        (
            "place",
            json!({"target": "red", "chips": 1}),
            "unknown_target",
            "red is not on this table; buy cards",
        ),
        (
            "place",
            json!({"target": "cards", "chips": 0}),
            "stake_step",
            "Buy at least one card",
        ),
        (
            "select_chip",
            json!({"value": 3}),
            "chip_unavailable",
            "3 is not a card price at this table",
        ),
        (
            "commit",
            json!({}),
            "empty_book",
            "Buy a card before drawing",
        ),
    ];
    for (tool, arguments, rule, reason) in cases {
        let reply = client.call(tool, &arguments);
        assert_eq!(refused(&reply), (rule, reason), "{tool} {arguments}");
        assert_eq!(kinds(&reply["events"]), ["refused"], "{tool}");
    }
    place(&mut client, 1);
    let held = client.call("rebet", &json!({}));
    assert_eq!(
        refused(&held),
        (
            "book_not_empty",
            "Cards are held; clear them to repeat the last round"
        )
    );
    assert_eq!(journal_len(&dir), before, "a refusal journals nothing");
}

#[test]
fn rebet_buys_the_previous_count_at_the_previous_price_with_fresh_cards() {
    let (_dir, _server, mut client) = opened("mb-compose-rebet");
    let bought = place(&mut client, 1);
    let drawn = bought["state"]["game"]["cards"][0]["numbers"].clone();
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    // Returns by card ID; a card that returned nothing is omitted (grill Q64, MB-29).
    let gross = committed["events"][4]["gross"].as_i64().unwrap_or(-1);
    let returns = committed["events"][2]["returns"].clone();
    let keyed = if gross > 0 {
        json!({"card-1": gross})
    } else {
        json!({})
    };
    assert_eq!(returns, keyed, "returns keyed by card");
    client.call("select_chip", &json!({"value": 2}));
    let again = client.call("rebet", &json!({}));
    assert!(again["ok"].is_object(), "{again}");
    assert_eq!(
        kinds(&again["events"]),
        ["chip_selected", "book_changed", "game_state"]
    );
    assert_eq!(again["state"]["book"], json!({"card-2": 1}));
    assert_eq!(again["state"]["chip"], 1, "the previous price");
    assert_eq!(
        again["state"]["game"]["previous"],
        json!({"count": 1, "price": 1})
    );
    assert_ne!(
        again["state"]["game"]["cards"][0]["numbers"], drawn,
        "fresh numbers"
    );
    let undone = client.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({}), "a rebet is one edit");
}

#[test]
fn a_draw_refused_after_another_identity_took_the_house_room_keeps_the_cards() {
    use support::reach::{issue, Mcp};
    let dir = state_dir("mb-compose-story-81");
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "agent", "--role", "writer"],
    );
    let bob = issue(
        &dir,
        &["--name", "bob", "--label", "agent", "--role", "writer"],
    );
    let server = funded(&dir, &[]);
    let authority = support::socket::authority(&server.url);
    let mut alice = Mcp::open(&authority, &alice).unwrap_or_else(|s| unreachable!("{s}"));
    let mut bob = Mcp::open(&authority, &bob).unwrap_or_else(|s| unreachable!("{s}"));
    for player in [&mut alice, &mut bob] {
        player.call("open_table", &json!({"game": GAME}));
        player.call("select_chip", &json!({"value": 2}));
        let bought = player.call("place", &json!({"target": "cards", "chips": 1}));
        assert!(bought["ok"].is_object(), "admitted at purchase: {bought}");
    }
    let drawn = bob.call("commit", &json!({}));
    assert_eq!(kinds(&drawn["events"])[1], "accepted", "{drawn}");

    let before = journal_len(&dir);
    let held = alice.call("state", &json!({}));
    let refused_draw = alice.call("commit", &json!({}));
    assert_eq!(
        kinds(&refused_draw["events"]),
        ["committed", "refused"],
        "{refused_draw}"
    );
    let reason = &refused_draw["events"][1];
    assert_eq!(reason["rule"], "A2", "{reason}");
    assert_eq!(reason["reason"], "A2 table hour");
    let state = &refused_draw["state"];
    assert_eq!(state["book"], json!({"card-1": 2}), "the cards stay bought");
    assert_eq!(state["game"], held["state"]["game"], "the same cards");
    assert_eq!(state["phase"], "open", "bets reopen");
    let written: Vec<Value> = journal(&dir).0[before..]
        .iter()
        .map(|envelope| serde_json::to_value(&envelope.event).unwrap_or_default())
        .collect();
    // Nothing of the round is journaled: no book, reservation or settlement; only the
    // economy's own record of its refusal (`play_recoverable` writes it, as the terminal's).
    assert_eq!(written.len(), 1, "{written:?}");
    assert_eq!(written[0]["type"], "refused", "{written:?}");
    assert_eq!(written[0]["reason"], "A2");
}

/// Places `n` cards and returns the refusal, or takes the purchase back and returns `None`.
fn try_place(client: &mut Client, n: u32) -> Option<Value> {
    let reply = place(client, n);
    if reply["ok"].is_object() {
        client.call("undo", &json!({}));
        None
    } else {
        Some(reply["refused"].clone())
    }
}

#[test]
fn table_rules_bind_before_the_balance_and_the_balance_before_the_house() {
    let (dir, _server, mut client) = opened("mb-compose-precedence");
    let before = journal_len(&dir);
    let balance = client.call("state", &json!({}))["state"]["balance"]
        .as_i64()
        .unwrap_or_default();
    assert!(
        balance < 1_000_000,
        "the identity holds less than 100 cards at 100"
    );

    // 401 cards at 0.01: the card limit, though the house refuses any two cards (A6).
    let limit = try_place(&mut client, 401).unwrap_or_default();
    assert_eq!(limit["rule"], "card_limit");
    assert_eq!(limit["reason"], "a round holds at most 400 cards");

    client.call("select_chip", &json!({"value": 10_000}));
    // 101 cards at 100: the round stake limit, though the balance covers neither.
    let stake = try_place(&mut client, 101).unwrap_or_default();
    assert_eq!(stake["rule"], "table_limit");
    assert_eq!(
        stake["reason"],
        "Round stake limit 10000 CMLOC reached — shared 500k CMLOC cap"
    );
    assert_eq!(stake["live_limit"], 1_000_000);
    // 100 cards at 100: within the table's rules, above the balance.
    let funds = try_place(&mut client, 100).unwrap_or_default();
    assert_eq!(funds["rule"], "insufficient_balance");
    assert_eq!(funds["reason"], "Insufficient balance");
    // One card at 100: within both, refused by the house (A1).
    let house = try_place(&mut client, 1).unwrap_or_default();
    assert_eq!(house["rule"], "A1");
    assert_eq!(house["reason"], "A1 single-book profit");
    assert_eq!(house["live_limit"], 20);

    client.call("select_chip", &json!({"value": 1}));
    // Two cards at 0.01: the house, at A6 (no exact multi-card law, CR-MB1).
    let joint = try_place(&mut client, 2).unwrap_or_default();
    assert_eq!(joint["rule"], "A6");
    assert_eq!(joint["reason"], "A6 Lundberg");

    // A reprice is admitted as a purchase is: one card at 0.05 meets the table hour (A2).
    place(&mut client, 1);
    let reprice = client.call("select_chip", &json!({"value": 5}));
    assert_eq!(refused(&reprice), ("A2", "A2 table hour"));
    assert_eq!(reprice["state"]["book"], json!({"card-1": 1}), "unchanged");
    assert_eq!(reprice["state"]["chip"], 1);
    assert_eq!(
        journal_len(&dir),
        before,
        "nothing is reserved or journaled"
    );
}

#[test]
fn a_bundle_quote_is_the_step_that_would_admit_or_refuse_its_purchase() {
    let (_dir, _server, mut client) = opened("mb-compose-quote");
    let mut seen = Vec::new();
    for price in [1, 10_000] {
        client.call("select_chip", &json!({"value": price}));
        for n in [1_u32, 10, 25, 100] {
            let quoted = client.call("quote", &json!({"target": format!("cards:{n}")}));
            let target = &quoted["ok"]["target"];
            assert_eq!(target["chip"], price, "{quoted}");
            // The shared tooltip's cost row is the chip's (one card, the live-limit probe's
            // leg); the bundle's own cost is the bundle's: n cards at the price (MB-30).
            assert_eq!(target["cost"]["stake"], price, "{quoted}");
            assert_eq!(
                target["bundle"]["cost"]["stake"],
                i64::from(n) * price,
                "{quoted}"
            );
            assert_eq!(target["id"], format!("cards:{n}"));
            let verdict = &target["admissibility"];
            match try_place(&mut client, n) {
                None => assert_eq!(*verdict, json!({"ok": true}), "{n} at {price}"),
                Some(refusal) => {
                    assert_eq!(*verdict, json!({"refused": refusal}), "{n} at {price}");
                }
            }
            seen.push((price, n, verdict.clone()));
        }
    }
    let rules: Vec<String> = seen
        .iter()
        .map(|(price, n, verdict)| {
            let rule = verdict["refused"]["rule"].as_str().unwrap_or("ok");
            format!("{n}@{price}:{rule}")
        })
        .collect();
    assert_eq!(
        rules,
        [
            "1@1:ok",
            "10@1:A2",
            "25@1:A1",
            "100@1:A1",
            "1@10000:A1",
            "10@10000:A1",
            "25@10000:insufficient_balance",
            "100@10000:insufficient_balance"
        ]
    );
    // `cards` alone quotes one card.
    let one = client.call("quote", &json!({"target": "cards"}));
    assert_eq!(one["ok"]["target"]["cost"]["stake"], 10_000, "{one}");
}

/// MB-30 (codex-d6f8b6fc finding 2): opening publishes the table's selected price (0.20,
/// grill Q22), so the snapshot, a quote and a purchase made without `select_chip` agree.
#[test]
fn opening_publishes_the_selected_price_that_quote_and_purchase_use() {
    let dir = state_dir("mb30-opening-price");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    assert_eq!(opened["state"]["chip"], 20, "{opened}");
    let state = client.call("state", &json!({}));
    assert_eq!(state["state"]["chip"], 20, "{state}");
    let quoted = client.call("quote", &json!({"target": "cards"}));
    let target = &quoted["ok"]["target"];
    assert_eq!(target["chip"], 20, "{quoted}");
    assert_eq!(target["cost"]["stake"], 20, "{quoted}");
    let bought = place(&mut client, 1);
    if bought["ok"].is_object() {
        assert_eq!(bought["state"]["book"], json!({"card-1": 20}), "{bought}");
    } else {
        assert_eq!(
            target["admissibility"],
            json!({"refused": bought["refused"]}),
            "the purchase met the quoted price's verdict"
        );
    }
    assert_eq!(bought["state"]["chip"], 20, "{bought}");
    let served = client.call("state", &json!({}))["state"].clone();
    assert_folds_to_served(&mut client, &served);
}

/// MB-30 (codex-d6f8b6fc finding 4): a bundle quote carries the bundle's own cost, the
/// totals after the purchase and the room left under each limit, beside a held card.
#[test]
fn a_bundle_quote_carries_its_cost_the_total_after_and_the_room_under_each_limit() {
    let (_dir, _server, mut client) = opened("mb30-bundle-amounts");
    let held = place(&mut client, 1);
    assert_eq!(held["state"]["book"], json!({"card-1": 1}), "{held}");
    let spendable = held["state"]["balance"].as_i64().unwrap_or_default() + 1;
    for n in [1_i64, 10, 25, 100] {
        let quoted = client.call("quote", &json!({"target": format!("cards:{n}")}));
        let target = &quoted["ok"]["target"];
        let bundle = &target["bundle"];
        assert_eq!(bundle["count"], n, "{quoted}");
        assert_eq!(bundle["price"], 1);
        assert_eq!(bundle["stake"], n, "n cards at 0.01");
        assert_eq!(
            bundle["cost"]["stake"], n,
            "the ledger's quote of the bundle"
        );
        assert!(bundle["cost"]["fees"].as_i64().is_some(), "{quoted}");
        assert_eq!(bundle["count_after"], 1 + n);
        assert_eq!(bundle["total_after"], 1 + n);
        let room = &bundle["room"];
        assert_eq!(room["card_limit"], 400 - (1 + n), "{quoted}");
        assert_eq!(room["table_limit"], 1_000_000 - (1 + n));
        assert_eq!(room["insufficient_balance"], spendable - (1 + n));
        // The house refuses any two cards at this donation (A6), so no room is left under it
        // (codex-d6f8b6fc round 2, finding 5; the amount itself: the test below).
        assert_eq!(room["house"], 0, "{quoted}");
        // The house's verdict on the would-be book is the admissibility (no table rule binds
        // first at these counts).
        assert_eq!(bundle["house"], target["admissibility"], "{quoted}");
        // The single-leg probe is unchanged: one card's cost and the live maximum.
        assert_eq!(target["cost"]["stake"], 1);
        assert!(target["live_maximum"].as_i64().is_some(), "{quoted}");
    }
    // 400 more would make 401: the table's amounts stand, but no book is built, so neither
    // the ledger's cost nor the house is asked.
    let over = client.call("quote", &json!({"target": "cards:400"}));
    let bundle = &over["ok"]["target"]["bundle"];
    assert_eq!(bundle["stake"], 400, "{over}");
    assert_eq!(bundle["total_after"], 401);
    assert_eq!(bundle["cost"], Value::Null, "{over}");
    assert_eq!(bundle["room"]["card_limit"], 0);
    assert_eq!(bundle["house"], Value::Null, "{over}");
}

/// MB-30 round 2 (codex-d6f8b6fc finding 5): the room under the house is an amount the
/// Table Server finds by asking the house about whole books. The local ledger admits one card
/// at 0.01 and refuses two (A6) and ten (A2), whatever the donation, so on an empty book the
/// one-card bundle is admitted with no room left above it; the amount itself is worked on a
/// fixture house below (`the_house_room_is_the_largest_admitted_book_less_the_book_after`).
#[test]
fn a_bundle_the_house_admits_carries_the_room_left_under_the_house() {
    let (_dir, _server, mut client) = opened("mb30-house-room");
    let quoted = client.call("quote", &json!({"target": "cards:1"}));
    let bundle = &quoted["ok"]["target"]["bundle"];
    assert_eq!(bundle["house"], json!({"ok": true}), "{quoted}");
    assert_eq!(
        bundle["room"]["house"], 0,
        "two cards are refused: {quoted}"
    );
    assert_eq!(try_place(&mut client, 2).unwrap_or_default()["rule"], "A6");
    assert_eq!(try_place(&mut client, 1), None, "one card is admitted");
}

/// Withdraws everything the account lets go of with the book on the felt; the balance left.
fn withdraw_all_but_the_book(client: &mut Client) -> i64 {
    let account = client.call("account", &json!({}));
    let state = client.call("state", &json!({}));
    let keep = state["state"]["total_bet"].as_i64().unwrap_or_default();
    let available = account["ok"]["account"]["available"]
        .as_i64()
        .or_else(|| account["ok"]["available"].as_i64())
        .unwrap_or_default();
    let amount = available - keep;
    let out = client.call("withdraw", &json!({ "amount": amount }));
    assert!(
        out["ok"].is_object(),
        "withdraw {amount} of {available}: {out}"
    );
    out["state"]["balance"].as_i64().unwrap_or(-1)
}

/// MB-30 (codex-d6f8b6fc finding 3): undo restores a holding only when the table would admit
/// it now; a refused undo keeps the current book and the undo history, and the balance never
/// goes below zero.
#[test]
fn undo_is_admitted_against_the_balance_and_a_refusal_keeps_the_book_and_its_history() {
    let (dir, _server, mut client) = opened("mb30-undo-admission");
    let before = journal_len(&dir);
    client.call("select_chip", &json!({"value": 2}));
    let bought = place(&mut client, 1);
    assert_eq!(bought["state"]["book"], json!({"card-1": 2}), "{bought}");
    let repriced = client.call("select_chip", &json!({"value": 1}));
    assert_eq!(
        repriced["state"]["book"],
        json!({"card-1": 1}),
        "{repriced}"
    );
    assert_eq!(withdraw_all_but_the_book(&mut client), 0);

    // Undoing the reprice would hold 2 against 1 spendable.
    let undo = client.call("undo", &json!({}));
    assert_eq!(
        refused(&undo),
        ("insufficient_balance", "Insufficient balance")
    );
    assert_eq!(undo["state"]["book"], json!({"card-1": 1}), "kept: {undo}");
    assert_eq!(undo["state"]["balance"], 0, "never negative: {undo}");
    assert_eq!(undo["state"]["chip"], 1);

    // The history is kept: funded again, the same undo restores the 2-unit card.
    let deposit = client.call("deposit", &json!({"amount": 1}));
    assert!(deposit["ok"].is_object(), "{deposit}");
    let undone = client.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({"card-1": 2}), "{undone}");
    assert_eq!(undone["state"]["balance"], 0, "{undone}");

    // After a clear and a full withdrawal, undoing the clear is refused the same way.
    let cleared = client.call("clear", &json!({}));
    assert_eq!(cleared["state"]["book"], json!({}), "{cleared}");
    assert_eq!(withdraw_all_but_the_book(&mut client), 0);
    let undo = client.call("undo", &json!({}));
    assert_eq!(
        refused(&undo),
        ("insufficient_balance", "Insufficient balance")
    );
    assert_eq!(undo["state"]["book"], json!({}), "kept: {undo}");
    assert_eq!(undo["state"]["balance"], 0, "never negative: {undo}");
    // An undo that only takes cards back needs no funds: the history below the clear
    // still holds the purchase, so a deposit lets the clear be undone.
    let deposit = client.call("deposit", &json!({"amount": 2}));
    assert!(deposit["ok"].is_object(), "{deposit}");
    let undone = client.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({"card-1": 2}), "{undone}");
    assert_eq!(
        journal_len(&dir),
        before + 4,
        "only the movements journal: two out, two in"
    );
}

/// MB-30 (codex-d6f8b6fc finding 1): an oversized bundle quote is the card limit, answered
/// without building the bundle, and the server goes on answering (covered by MB-28's bound).
#[test]
fn an_oversized_bundle_quote_is_the_card_limit_and_the_server_answers_the_next_command() {
    let (dir, _server, mut client) = opened("mb30-oversized-quote");
    let before = journal_len(&dir);
    for target in [
        "cards:18446744073709551615",
        "cards:4294967296",
        "cards:401",
    ] {
        let start = std::time::Instant::now();
        let quoted = client.call("quote", &json!({ "target": target }));
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{target} answered in {:?}",
            start.elapsed()
        );
        let verdict = &quoted["ok"]["target"]["admissibility"]["refused"];
        assert_eq!(verdict["rule"], "card_limit", "{target}: {quoted}");
        assert_eq!(verdict["reason"], "a round holds at most 400 cards");
        let next = client.call("state", &json!({}));
        assert_eq!(next["state"]["book"], json!({}), "{target}: alive, {next}");
    }
    assert_eq!(journal_len(&dir), before, "a quote journals nothing");
}

#[test]
fn the_roster_artifact_is_the_crate_and_is_committed() {
    use edge_table_server::games::mega_ball::roster;
    let artifact = roster::artifact();
    assert_eq!(artifact.target, "cards");
    assert_eq!(
        artifact.prices,
        [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2500, 10000]
    );
    assert_eq!(artifact.pay_table, [0, 1, 5, 50, 250, 1000, 10000]);
    assert_eq!(
        artifact.multipliers,
        [5, 10, 15, 20, 25, 50, 100],
        "ascending values"
    );
    assert_eq!(artifact.limits.max_cards, 400);
    assert_eq!(artifact.limits.max_round_stake, 1_000_000);
    assert_eq!(artifact.limits.max_return, 50_000_000);
    assert_eq!(
        artifact.layout.columns,
        [[1, 10], [11, 20], [21, 30], [31, 40], [41, 51]]
    );
    assert_eq!(artifact.lines.len(), 12);
    // Worked from the column-major layout numbers[column * 5 + row]:
    assert!(artifact.lines.contains(&[0, 5, 10, 15, 20]), "the top row");
    assert!(
        artifact.lines.contains(&[10, 11, 12, 13, 14]),
        "the middle column"
    );
    assert!(artifact.lines.contains(&[0, 6, 12, 18, 24]), "a diagonal");
    assert!(
        artifact.lines.contains(&[4, 8, 12, 16, 20]),
        "the other diagonal"
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("artifacts/mega-ball-roster.json");
    let generated = roster::artifact_json().unwrap_or_default();
    if std::env::var_os("EDGE_WRITE_ROSTER").is_some() {
        std::fs::write(&path, &generated).unwrap_or_else(|e| unreachable!("write: {e}"));
    }
    assert_eq!(
        std::fs::read_to_string(&path).unwrap_or_default(),
        generated,
        "regenerate with EDGE_WRITE_ROSTER=1 cargo test --test mega_ball_compose roster"
    );
}

/// The snapshot rebuilt by folding the whole stream equals the one the server served.
fn assert_folds_to_served(client: &mut Client, served: &Value) {
    use edge_table_server::protocol::{PublicEvent, Snapshot};
    let reply = client.call("events", &json!({"since": 0}));
    let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
        .unwrap_or_else(|e| unreachable!("events decode: {e}: {reply}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        *served,
        "fold of {} events differs from the served snapshot",
        events.len()
    );
}

/// Every command of the grammar on a one-card book, the draw and a repeat.
fn script() -> Vec<(&'static str, Value)> {
    vec![
        ("open_table", json!({"game": GAME})),
        ("select_chip", json!({"value": 1})),
        ("place", json!({"target": "cards", "chips": 2})),
        ("place", json!({"target": "cards", "chips": 1})),
        ("select_chip", json!({"value": 2})),
        ("undo", json!({})),
        ("remove", json!({"target": "card-1"})),
        ("undo", json!({})),
        ("remove", json!({"target": "cards"})),
        ("undo", json!({})),
        ("clear", json!({})),
        ("undo", json!({})),
        ("double", json!({})),
        ("quote", json!({"target": "cards:10"})),
        ("quote", json!({})),
        ("commit", json!({})),
        ("rebet", json!({})),
        ("remove", json!({"target": "card-2"})),
        ("place", json!({"target": "cards", "chips": 1})),
        ("commit", json!({})),
    ]
}

#[test]
fn one_seed_gives_two_servers_the_same_ids_and_layouts_and_the_transcript_replays() {
    use craps_terminal::economy::{
        clock::{ScriptedClock, UnixTime},
        units::Cents,
    };
    use edge_table_server::{
        backend::local::{LocalLedger, DEVELOPMENT},
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };
    let mut runs = Vec::new();
    let mut dirs = Vec::new();
    let seed = [0x3c; 32];
    for name in ["mb-compose-seed-a", "mb-compose-seed-b"] {
        let dir = state_dir(name);
        let seed_path = dir.with_extension("seed");
        std::fs::write(&seed_path, "3c".repeat(32)).unwrap_or_else(|e| unreachable!("{e}"));
        let server = funded(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let mut client = Client::connect(&server);
        let mut seen = Vec::new();
        let mut served = Value::Null;
        for (tool, arguments) in script() {
            let reply = client.call(tool, &arguments);
            if !reply["state"].is_null() {
                assert_folds_to_served(&mut client, &reply["state"]);
                served = reply["state"].clone();
            }
            seen.push(json!({
                "book": reply["state"]["book"],
                "game": reply["state"]["game"],
                "refused": reply["refused"],
            }));
        }
        assert!(
            served["history"][1]["balls"].is_array(),
            "two rounds drawn: {served}"
        );
        runs.push(seen);
        dirs.push((dir, served));
        drop(client);
        drop(server);
    }
    assert_eq!(
        runs[0], runs[1],
        "the same IDs, layouts and refusals at every step"
    );

    let (dir, served) = &dirs[0];
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (header, records) =
        transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let mut ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    if let Some(amount) = header.house_donation {
        ledger = ledger
            .with_house_donation(Cents(amount))
            .unwrap_or_else(|e| unreachable!("donation: {e}"));
    }
    let seated = ledger
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("seat: {e}"));
    let journal_handle = ledger.journal_handle();
    let mut replayed = TableServer::new(
        Box::new(seated),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    transcript::replay(&records, &mut replayed, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(
        journal_handle.envelopes(),
        journal(dir).0,
        "the same journal"
    );
    let snapshot = serde_json::to_value(replayed.snapshot()).unwrap_or_default();
    assert_eq!(snapshot, *served, "the same snapshot");
}

// ---- Books the local ledger cannot admit yet, composed on server-built fixtures (CR-MB1) ----

mod fixture {
    use edge_table_server::{
        game::{GameCommand, GameModule},
        games::mega_ball::BallDraw,
        protocol::{EventBody, Refusal},
    };
    use serde_json::{json, Value};

    const SEED: u64 = 0x6d62_0003;

    fn table(spendable: i64) -> BallDraw {
        BallDraw::fixture(SEED, spendable, |_, _| Ok(()))
    }

    fn place(n: u32) -> GameCommand {
        GameCommand::Place {
            target: "cards".into(),
            chips: n,
        }
    }

    fn chip(value: i64) -> GameCommand {
        GameCommand::SelectChip { value }
    }

    fn remove(target: &str) -> GameCommand {
        GameCommand::Remove {
            target: target.into(),
        }
    }

    /// The game state an edit published.
    fn state(table: &mut BallDraw, command: &GameCommand) -> Value {
        let edit = table
            .command(command)
            .unwrap_or_else(|r| unreachable!("{command:?} refused: {r:?}"));
        edit.events
            .iter()
            .find_map(|event| match event {
                EventBody::GameState { state, .. } => Some(state.clone()),
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("{command:?} published no state"))
    }

    /// Selects a price on an empty book: a chip selection, not an edit.
    fn select(table: &mut BallDraw, value: i64) {
        let edit = table
            .command(&chip(value))
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!(edit.events, [EventBody::ChipSelected { chip: value }]);
    }

    fn refusal(table: &mut BallDraw, command: &GameCommand) -> Refusal {
        match table.command(command) {
            Err(refusal) => refusal,
            Ok(edit) => unreachable!("{command:?} accepted: {edit:?}"),
        }
    }

    fn ids(state: &Value) -> Vec<String> {
        state["cards"]
            .as_array()
            .map(|cards| {
                cards
                    .iter()
                    .map(|card| card["id"].as_str().unwrap_or_default().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn serials(range: std::ops::RangeInclusive<u32>) -> Vec<String> {
        range.map(|n| format!("card-{n}")).collect()
    }

    #[test]
    fn a_book_of_many_cards_is_composed_and_undone_edit_by_edit() {
        let mut table = table(100_000_000);
        select(&mut table, 1);
        let ten = state(&mut table, &place(10));
        let both = state(&mut table, &place(25));
        assert_eq!(ids(&both), serials(1..=35));
        assert_eq!(both["purchases"], json!([10, 25]));
        let repriced = state(&mut table, &chip(2));
        assert_eq!(repriced["price"], 2);
        assert_eq!(
            repriced["cards"], both["cards"],
            "a reprice keeps every card"
        );
        let removed = state(&mut table, &remove("card-3"));
        assert_eq!(removed["purchases"], json!([9, 25]));
        assert!(!ids(&removed).contains(&"card-3".to_owned()));
        let last = state(&mut table, &remove("cards"));
        assert_eq!(ids(&last).last().map(String::as_str), Some("card-34"));
        assert_eq!(state(&mut table, &GameCommand::Undo), removed);
        assert_eq!(
            state(&mut table, &GameCommand::Undo),
            repriced,
            "card-3 back in place"
        );
        let cleared = state(&mut table, &GameCommand::Clear);
        assert_eq!(cleared["cards"], json!([]));
        assert_eq!(
            state(&mut table, &GameCommand::Undo),
            repriced,
            "clear undone"
        );
        assert_eq!(
            state(&mut table, &GameCommand::Undo),
            both,
            "reprice undone"
        );
        assert_eq!(
            state(&mut table, &GameCommand::Undo),
            ten,
            "purchase undone"
        );
        let book = table
            .quote_request()
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!(book.legs.len(), 10);
        // New purchases continue the serials: IDs are never reused.
        let more = state(&mut table, &place(1));
        assert_eq!(ids(&more).last().map(String::as_str), Some("card-36"));
    }

    #[test]
    fn four_hundred_cards_are_four_hundred_different_cards() {
        let mut table = table(100_000_000);
        select(&mut table, 1);
        let mut layouts = std::collections::BTreeSet::new();
        let full = state(&mut table, &place(400));
        for card in full["cards"].as_array().cloned().unwrap_or_default() {
            layouts.insert(card["numbers"].to_string());
        }
        assert_eq!(layouts.len(), 400, "no card repeats (grill Q35)");
        let over = refusal(&mut table, &place(1));
        assert_eq!(over.rule, "card_limit");
        assert_eq!(over.reason, "a round holds at most 400 cards");
        // 400 cards at 25 is exactly the round stake limit; at 100, above it.
        state(&mut table, &chip(2500));
        let reprice = refusal(&mut table, &chip(10_000));
        assert_eq!(reprice.rule, "table_limit");
        assert_eq!(reprice.live_limit, Some(1_000_000));
    }

    #[test]
    fn the_balance_binds_before_the_house_and_the_house_last() {
        let house = |_: usize, _: i64| -> Result<(), Refusal> {
            Err(Refusal::new("A6", "A6 Lundberg", None))
        };
        let mut table = BallDraw::fixture(SEED, 50, house);
        select(&mut table, 1);
        assert_eq!(refusal(&mut table, &place(401)).rule, "card_limit");
        assert_eq!(refusal(&mut table, &place(51)).rule, "insufficient_balance");
        assert_eq!(refusal(&mut table, &place(50)).rule, "A6");
    }

    #[test]
    fn a_committed_book_takes_no_edit_until_released() {
        let mut table = table(100_000);
        select(&mut table, 1);
        state(&mut table, &place(3));
        let book = table.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!(
            book.into_iter().collect::<Vec<_>>(),
            [
                ("card-1".into(), 1),
                ("card-2".into(), 1),
                ("card-3".into(), 1)
            ]
        );
        for command in [
            chip(2),
            place(1),
            remove("card-1"),
            GameCommand::Undo,
            GameCommand::Clear,
            GameCommand::Rebet,
        ] {
            assert_eq!(
                refusal(&mut table, &command).rule,
                "bets_closed",
                "{command:?}"
            );
        }
        table.release();
        assert_eq!(
            ids(&state(&mut table, &remove("card-1"))),
            ["card-2", "card-3"]
        );
    }

    #[test]
    fn one_seed_gives_the_same_ids_and_layouts_through_every_command() {
        let script = [
            chip(1),
            place(10),
            place(25),
            chip(2),
            remove("card-7"),
            remove("cards"),
            GameCommand::Undo,
            GameCommand::Clear,
            GameCommand::Undo,
            place(3),
        ];
        let run = || {
            let mut table = table(10_000_000);
            script
                .iter()
                .map(|command| format!("{:?}", table.command(command)))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn a_bundle_quote_on_a_held_book_is_the_would_be_book() {
        let mut table = table(10_000_000);
        select(&mut table, 5);
        state(&mut table, &place(10));
        let quote = table
            .target_quote("cards:25")
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        let added = quote.added.unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!(added.legs.len(), 35);
        assert_eq!(quote.stake, 50, "the book's stake now");
        assert_eq!(quote.room_rule, "card_limit");
        assert_eq!(quote.room, 390 * 5);
        let over = table
            .target_quote("cards:391")
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!(over.added.err().map(|r| r.rule), Some("card_limit".into()));
        assert_eq!(
            table.target_quote("red").err().map(|r| r.rule),
            Some("unknown_target".into())
        );
    }

    /// MB-30 round 2 (finding 5): the house's room after a bundle is the largest book the
    /// house admits less the book after the purchase, asked of whole books, capped by the card
    /// limit; 0 when the house refuses the would-be book.
    #[test]
    fn the_house_room_is_the_largest_admitted_book_less_the_book_after() {
        let mut table = table(10_000_000);
        select(&mut table, 5);
        state(&mut table, &place(10));
        let bundle = table
            .bundle_quote("cards:25")
            .unwrap_or_else(|| unreachable!("cards:25 is a bundle"));
        // A house admitting at most `largest` cards, and how many books it was asked about.
        let room = |largest: usize, after_admitted: bool| {
            let mut asked = 0;
            let room = bundle
                .house_room(after_admitted, |request| {
                    asked += 1;
                    Ok::<_, ()>(request.legs.len() <= largest)
                })
                .unwrap_or_else(|()| unreachable!());
            (room, asked)
        };
        // 35 cards after the purchase; a house of 120 leaves 85 more cards at 0.05.
        assert_eq!(room(120, true).0, 85 * 5);
        assert_eq!(
            room(35, true).0,
            0,
            "the would-be book is the house's largest"
        );
        assert_eq!(room(400, true).0, 365 * 5, "capped by the card limit");
        assert_eq!(room(10_000, true).0, 365 * 5);
        let (refused, asked) = room(120, false);
        assert_eq!(
            (refused, asked),
            (0, 0),
            "a refused book has no room, unasked"
        );
        assert!(room(120, true).1 <= 9, "halving: at most nine books asked");
    }

    /// MB-30: the bundle's amounts beside ten held cards at 0.05, worked by hand.
    #[test]
    fn a_bundle_quote_counts_its_cost_and_the_room_beside_held_cards() {
        let mut table = table(10_000_000);
        select(&mut table, 5);
        state(&mut table, &place(10));
        // (n, stake, total after, card room, round stake room, balance room) at 0.05.
        for (n, stake, total, cards, round, balance) in [
            (1_u64, 5, 55, 1_945, 999_945, 9_999_945),
            (10, 50, 100, 1_900, 999_900, 9_999_900),
            (25, 125, 175, 1_825, 999_825, 9_999_825),
            (100, 500, 550, 1_450, 999_450, 9_999_450),
        ] {
            let bundle = table
                .bundle_quote(&format!("cards:{n}"))
                .unwrap_or_else(|| unreachable!("cards:{n} is a bundle"));
            assert_eq!((bundle.count, bundle.price, bundle.stake), (n, 5, stake));
            assert_eq!((bundle.count_after, bundle.total_after), (10 + n, total));
            assert_eq!(
                bundle.room,
                [
                    ("card_limit", cards),
                    ("table_limit", round),
                    ("insufficient_balance", balance)
                ],
                "{n}"
            );
            let lengths = (
                bundle.alone.map(|r| r.legs.len()),
                bundle.after.map(|r| r.legs.len()),
            );
            let n = usize::try_from(n).unwrap_or_default();
            assert_eq!(lengths, (Some(n), Some(10 + n)));
        }
        let over = table
            .bundle_quote("cards:391")
            .unwrap_or_else(|| unreachable!("cards:391 is a bundle"));
        assert_eq!(over.stake, 391 * 5);
        assert!(
            over.alone.is_none(),
            "not priced: the purchase cannot be made"
        );
        assert!(over.after.is_none(), "401 cards are never built");
        assert!(table.bundle_quote("red").is_none());
        assert!(table.bundle_quote("card-1").is_none());
    }

    #[test]
    fn a_favourite_of_a_book_is_its_size_and_price() {
        let table = table(0);
        let book = [("card-4".to_owned(), 20), ("card-9".to_owned(), 20)].into();
        let facts = table
            .describe_book(&book)
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!(facts.chips, 2);
        let mixed = [("card-4".to_owned(), 20), ("card-9".to_owned(), 50)].into();
        assert!(table.describe_book(&mixed).is_err(), "one price per book");
    }

    /// CPU time this thread has used. A loaded machine delays an edit but does not make it
    /// do more work, so the bound below is on CPU time, not wall clock (MB-42).
    fn thread_cpu() -> std::time::Duration {
        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `now` is a valid, writable timespec for the duration of the call.
        let status = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut now) };
        assert_eq!(status, 0, "clock_gettime");
        std::time::Duration::new(
            u64::try_from(now.tv_sec).unwrap_or(0),
            u32::try_from(now.tv_nsec).unwrap_or(0),
        )
    }

    /// Grill Q59: an edit at 400 cards resends the whole state; measured here, in-process, in
    /// the CPU time of the thread that runs it.
    #[test]
    fn an_edit_at_four_hundred_cards_stays_well_inside_fifty_milliseconds() {
        let mut table = table(100_000_000);
        select(&mut table, 1);
        state(&mut table, &place(399));
        // The cheapest of three edits (purchase, undo, purchase).
        let mut elapsed = std::time::Duration::MAX;
        let mut bytes = 0;
        for command in [place(1), GameCommand::Undo, place(1)] {
            let start = thread_cpu();
            let edit = table
                .command(&command)
                .unwrap_or_else(|r| unreachable!("{r:?}"));
            bytes = serde_json::to_vec(&edit.events)
                .map(|b| b.len())
                .unwrap_or_default();
            elapsed = elapsed.min(thread_cpu().saturating_sub(start));
        }
        if let Some(path) = std::env::var_os("EDGE_MB_MEASURE") {
            let line = format!("edit at 400 cards: {elapsed:?} of CPU, {bytes} bytes of events\n");
            std::fs::write(path, line).unwrap_or_else(|e| unreachable!("measure: {e}"));
        }
        // An unoptimised build is the upper bound; load does not count against it.
        assert!(elapsed.as_millis() < 50, "{elapsed:?} of CPU");
        assert!(bytes < 64 * 1024, "{bytes}");
    }
}
