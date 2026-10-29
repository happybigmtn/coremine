//! Gilt Ball's listing on the local ledger (MB-27, CR-MB1 "Decision for local play"): on the
//! stock ledger the house's capacity refuses even one card at A1, so the lobby lists the table
//! unavailable with the economy's rule and the hint to start the funded local profile, and
//! opening it is refused writing nothing; with `--funded-local` it is open and the one-card
//! round draws.
mod support;

use serde_json::{json, Value};
use std::path::Path;
use support::{journal_available, serve_with, state_dir, Client};

const GAME: &str = "mega-ball";
const HINT: &str = "start with --funded-local";

fn listing(client: &mut Client, game: &str) -> Value {
    let tables = client.call("list_tables", &json!({}));
    tables["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|t| t["game"] == game))
        .cloned()
        .unwrap_or_else(|| unreachable!("{game} listed: {tables}"))
}

fn journal_bytes(dir: &Path) -> Vec<u8> {
    std::fs::read(dir.join("journal.jsonl")).unwrap_or_default()
}

#[test]
fn on_the_stock_ledger_the_table_is_listed_unavailable_with_the_rule_and_the_hint() {
    let dir = state_dir("mega-ball-listing-stock");
    let server = serve_with(&dir, &[]);
    let mut client = Client::connect(&server);
    let journal_before = journal_bytes(&dir);

    let listed = listing(&mut client, GAME);
    assert_eq!(listed["available"], false, "{listed}");
    let reason = listed["reason"].as_str().unwrap_or_default().to_owned();
    assert!(
        reason.starts_with("A1 single-book profit"),
        "the economy's rule: {reason}"
    );
    assert!(reason.ends_with(HINT), "the hint: {reason}");

    let opened = client.call("open_table", &json!({"game": GAME}));
    assert_eq!(opened["refused"]["rule"], "table_unavailable", "{opened}");
    assert_eq!(opened["refused"]["reason"], reason.as_str());
    assert!(opened["state"]["table"].is_null(), "{opened}");
    let events = client.call("events", &json!({"since": 0}));
    assert!(
        events["events"]
            .as_array()
            .is_some_and(|events| events.iter().all(|e| e["kind"] != "table_opened")),
        "{events}"
    );
    assert_eq!(journal_bytes(&dir), journal_before, "nothing is journaled");

    // The reference table is listed and plays unchanged on the same ledger.
    let roulette = listing(&mut client, "american-roulette");
    assert_eq!(roulette["available"], true, "{roulette}");
    assert!(roulette["reason"].is_null(), "{roulette}");
    let opened = client.call("open_table", &json!({"game": "american-roulette"}));
    assert!(opened["ok"].is_object(), "{opened}");
    client.call("select_chip", &json!({"value": 100}));
    let placed = client.call("place", &json!({"target": "red", "chips": 1}));
    assert!(placed["ok"].is_object(), "{placed}");
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    assert_eq!(
        committed["state"]["balance"],
        journal_available(&dir),
        "{committed}"
    );
}

#[test]
fn with_the_funded_local_profile_the_table_is_open_and_one_card_draws() {
    let dir = state_dir("mega-ball-listing-funded");
    let server = serve_with(&dir, &["--funded-local"]);
    let mut client = Client::connect(&server);

    let listed = listing(&mut client, GAME);
    assert_eq!(listed["available"], true, "{listed}");
    assert!(listed["reason"].is_null(), "{listed}");

    let opened = client.call("open_table", &json!({"game": GAME}));
    assert!(opened["ok"].is_object(), "{opened}");
    let start = journal_available(&dir);
    client.call("select_chip", &json!({"value": 1}));
    let two = client.call("place", &json!({"target": "cards", "chips": 2}));
    assert_eq!(two["refused"]["rule"], "A6", "a second card: {two}");
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    // MB-03 keys the book by card.
    assert_eq!(bought["state"]["book"], json!({"card-1": 1}), "{bought}");
    let committed = client.call("commit", &json!({}));
    let kinds: Vec<&str> = committed["events"]
        .as_array()
        .map(|events| events.iter().filter_map(|e| e["kind"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(
        kinds,
        [
            "committed",
            "accepted",
            "outcome_determined",
            "game_state",
            "settled",
            "credited"
        ],
        "{committed}"
    );
    let gross = committed["events"][4]["gross"].as_i64().unwrap_or(-1);
    assert_eq!(journal_available(&dir), start - 1 + gross);

    // After a round the table is still listed open.
    assert_eq!(listing(&mut client, GAME)["available"], true);
}

/// Withdraws everything the identity has free, so the economy would answer any purchase
/// with `InsufficientBalance` before the house rules (MB-33, codex-73abc7a1 finding 1).
fn empty_the_balance(client: &mut Client) {
    let account = client.call("account", &json!({}));
    let available = account["ok"]["account"]["available"].as_i64().unwrap_or(0);
    assert!(available > 0, "{account}");
    let out = client.call("withdraw", &json!({"amount": available}));
    assert_eq!(out["ok"]["account"]["available"], 0, "{out}");
}

/// The listing and opening verdicts of Gilt Ball, the journal unchanged across both.
fn house_verdict(client: &mut Client, dir: &Path) -> (Value, Value, Value) {
    let before = journal_bytes(dir);
    let listed = listing(client, GAME);
    let opened = client.call("open_table", &json!({"game": GAME}));
    assert_eq!(journal_bytes(dir), before, "the probe journals nothing");
    let opening = if opened["ok"].is_object() {
        json!("opened")
    } else {
        opened["refused"].clone()
    };
    (
        listed["available"].clone(),
        listed["reason"].clone(),
        opening,
    )
}

#[test]
fn on_the_stock_ledger_an_empty_balance_leaves_the_house_verdict_unchanged() {
    let dir = state_dir("mega-ball-listing-stock-empty");
    let server = serve_with(&dir, &[]);
    let mut client = Client::connect(&server);
    let funded = house_verdict(&mut client, &dir);
    assert_eq!(funded.0, false, "the stock house refuses: {funded:?}");

    empty_the_balance(&mut client);
    let empty = house_verdict(&mut client, &dir);
    assert_eq!(empty, funded, "the house, not the balance, decides");
}

#[test]
fn with_the_funded_local_profile_an_empty_balance_leaves_the_table_open() {
    let dir = state_dir("mega-ball-listing-funded-empty");
    let server = serve_with(&dir, &["--funded-local"]);
    let mut client = Client::connect(&server);
    let funded = house_verdict(&mut client, &dir);
    assert_eq!(funded, (json!(true), Value::Null, json!("opened")));

    empty_the_balance(&mut client);
    let empty = house_verdict(&mut client, &dir);
    assert_eq!(empty, funded, "the house, not the balance, decides");
}

const HOUR: i64 = 3_600;

/// Sets the economic clock (`--clock-file`) to `seconds` past the start of the UTC hour
/// `hours` after the current one.
fn into_hour(clock: &Path, hours: i64, seconds: i64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or_default());
    let target = now - now.rem_euclid(HOUR) + hours * HOUR + seconds;
    std::fs::write(clock, (target - now).to_string()).unwrap_or_else(|e| unreachable!("{e}"));
}

/// One card at the lowest price, drawn; the round's own refusal when the house refuses.
fn one_card_round(client: &mut Client) -> Value {
    client.call("select_chip", &json!({"value": 1}));
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    if !bought["ok"].is_object() {
        return bought["refused"].clone();
    }
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    Value::Null
}

#[test]
fn an_hours_exhausted_a2_returns_with_the_next_hour_without_an_account_read() {
    let dir = state_dir("mega-ball-listing-a2-hour");
    let clock = dir.with_extension("clock");
    into_hour(&clock, 1, 60);
    let server = serve_with(
        &dir,
        &[
            "--funded-local",
            "--clock-file",
            clock.to_str().unwrap_or_default(),
        ],
    );
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    assert!(opened["ok"].is_object(), "{opened}");

    // Rounds of one card until the house's table hour (A2) refuses the next.
    let mut rounds = 0;
    let refusal = loop {
        let refusal = one_card_round(&mut client);
        if !refusal.is_null() {
            break refusal;
        }
        rounds += 1;
        assert!(rounds < 200, "A2 binds within the hour");
    };
    assert_eq!(refusal["rule"], "A2", "after {rounds} rounds: {refusal}");
    let listed = listing(&mut client, GAME);
    assert_eq!(listed["available"], false, "{listed}");
    assert!(
        listed["reason"]
            .as_str()
            .is_some_and(|r| r.starts_with("A2")),
        "{listed}"
    );
    let reopened = client.call("open_table", &json!({"game": GAME}));
    assert_eq!(
        reopened["refused"]["rule"], "table_unavailable",
        "{reopened}"
    );

    // The next hour, and no `account` call: listing and opening follow the clock.
    into_hour(&clock, 2, 60);
    let listed = listing(&mut client, GAME);
    assert_eq!(listed["available"], true, "{listed}");
    let reopened = client.call("open_table", &json!({"game": GAME}));
    assert!(reopened["ok"].is_object(), "{reopened}");
    assert!(
        one_card_round(&mut client).is_null(),
        "the hour's allowance is back"
    );
}

/// MB-38 item 1 (codex-8584d308 finding 2, f18b308f, 81db0738): `list_tables` names the
/// purchase target, so an MCP caller discovers it there (the roster artifact is empty) and
/// buys its first card with the target it discovered.
#[test]
fn the_listing_names_the_purchase_target_an_agent_buys_with() {
    let dir = state_dir("mega-ball-listing-targets");
    let server = serve_with(&dir, &["--funded-local"]);
    let mut client = Client::connect(&server);

    let listed = listing(&mut client, GAME);
    assert_eq!(listed["targets"], json!(["cards"]), "{listed}");

    let opened = client.call("open_table", &json!({"game": GAME}));
    assert!(opened["ok"].is_object(), "{opened}");
    client.call("select_chip", &json!({"value": 1}));
    let target = listed["targets"][0].as_str().unwrap_or_default();
    let bought = client.call("place", &json!({"target": target, "chips": 1}));
    assert_eq!(bought["state"]["book"], json!({"card-1": 1}), "{bought}");
    let quoted = client.call("quote", &json!({"target": target}));
    assert!(quoted["ok"]["target"].is_object(), "{quoted}");
}

/// MB-38 item 2 (codex-791bcae3 finding 2): the purchase gate judges at the command's economic
/// hour. After an hour's A2 refusal, the next hour's purchase is admitted with nothing in
/// between: no account read, no listing, no reopening.
#[test]
fn a_purchase_after_an_exhausted_hour_is_admitted_in_the_next_hour_with_nothing_between() {
    let dir = state_dir("mega-ball-purchase-a2-hour");
    let clock = dir.with_extension("clock");
    into_hour(&clock, 1, 60);
    let server = serve_with(
        &dir,
        &[
            "--funded-local",
            "--clock-file",
            clock.to_str().unwrap_or_default(),
        ],
    );
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    assert!(opened["ok"].is_object(), "{opened}");

    let mut rounds = 0;
    let refusal = loop {
        let refusal = one_card_round(&mut client);
        if !refusal.is_null() {
            break refusal;
        }
        rounds += 1;
        assert!(rounds < 200, "A2 binds within the hour");
    };
    assert_eq!(refusal["rule"], "A2", "after {rounds} rounds: {refusal}");

    into_hour(&clock, 2, 60);
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(bought["ok"].is_object(), "{bought}");
    assert_eq!(
        bought["state"]["book"]
            .as_object()
            .map(serde_json::Map::len),
        Some(1),
        "one card held: {bought}"
    );
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
}
