//! Fee-aware account movements at the real Lightning Baccarat table, through TableServer
//! and the real MCP stdio proxy. A 1.00 Player book reserves 1.20: account replies must
//! publish the model's balance, and withdrawal must leave both stake and mandatory fee.
mod support;

use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use support::{serve_with, state_dir, Client};

const GAME: &str = "lightning-baccarat";
const GENESIS: i64 = 1_792_108_800 + 10 * 3_600;
const DAY: i64 = 86_400;
const SEED: [u8; 32] = [3; 32];
const SEED_TEXT: &str = "0303030303030303030303030303030303030303030303030303030303030303";
const STAKE: i64 = 100;
const RESERVED: i64 = 120;
const OPENING: i64 = 100_000;

struct Fixture {
    server: TableServer,
    clock: ScriptedClock,
}

fn fixture() -> Fixture {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger = LocalLedger::development(clock.clone(), SEED)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    Fixture { server, clock }
}

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("agent", command).to_json()
}

fn ok(reply: &Value) -> &Value {
    assert!(reply["refused"].is_null(), "refused: {reply}");
    &reply["ok"]
}

fn kinds(reply: &Value) -> Vec<&str> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["kind"].as_str())
        .collect()
}

fn account(server: &mut TableServer) -> Value {
    ok(&run(server, Command::Account))["account"].clone()
}

fn available(server: &mut TableServer) -> i64 {
    account(server)["available"].as_i64().unwrap_or_default()
}

fn place(server: &mut TableServer, target: &str) -> Value {
    let placed = run(
        server,
        Command::Place {
            target: target.into(),
            chips: 1,
        },
    );
    ok(&placed);
    placed
}

fn funded(server: &mut TableServer) {
    let spendable = available(server);
    ok(&run(server, Command::OpenTable { game: GAME.into() }));
    place(server, "player");
    assert_eq!(server.snapshot().balance, spendable - RESERVED);
}

fn noon_of(fixture: &Fixture, day: i64) {
    let midnight = GENESIS - GENESIS.rem_euclid(DAY);
    fixture
        .clock
        .set(UnixTime(midnight + day * DAY + 12 * 3_600));
}

fn red_500(server: &mut TableServer) {
    ok(&run(server, Command::SelectChip { value: 50_000 }));
    place(server, "red");
    let committed = run(server, Command::Commit { quote_id: None });
    ok(&committed);
    assert_eq!(committed["state"]["last_net"], -50_000, "{committed}");
}

fn assert_corrected(reply: &Value, movement: &str, available: i64) {
    assert_eq!(kinds(reply), [movement, "book_changed"], "{reply}");
    let changed = &reply["events"][1];
    assert_eq!(changed["command"], "credited", "{changed}");
    assert_eq!(changed["book"]["player"], STAKE, "{changed}");
    assert_eq!(changed["total_bet"], STAKE, "{changed}");
    assert_eq!(changed["balance"], available - RESERVED, "{changed}");
    assert_eq!(reply["state"]["balance"], available - RESERVED, "{reply}");
}

#[test]
fn table_server_deposit_publishes_the_fee_aware_book_balance() {
    let mut fixture = fixture();
    funded(&mut fixture.server);
    let deposited = run(&mut fixture.server, Command::Deposit { amount: 1_000 });
    ok(&deposited);
    assert_corrected(&deposited, "deposited", OPENING + 1_000);
    assert_eq!(fixture.server.snapshot().balance, OPENING + 1_000 - RESERVED);
}

#[test]
fn table_server_withdrawal_uses_the_fee_inclusive_reservation_boundary() {
    let mut fixture = fixture();
    funded(&mut fixture.server);
    let refused = run(&mut fixture.server, Command::Withdraw {
        amount: OPENING - STAKE,
    });
    assert_eq!(refused["refused"]["rule"], "book_on_felt", "{refused}");
    assert_eq!(refused["refused"]["live_limit"], OPENING - RESERVED);
    assert_eq!(fixture.server.snapshot().balance, OPENING - RESERVED);

    let withdrawn = run(&mut fixture.server, Command::Withdraw {
        amount: OPENING - RESERVED,
    });
    ok(&withdrawn);
    assert_corrected(&withdrawn, "withdrawn", RESERVED);
    assert_eq!(fixture.server.snapshot().balance, 0);
    assert_eq!(available(&mut fixture.server), RESERVED);
}

#[test]
fn table_server_claim_publishes_the_fee_aware_book_balance() {
    let mut fixture = fixture();
    ok(&run(&mut fixture.server, Command::OpenTable {
        game: "american-roulette".into(),
    }));
    ok(&run(&mut fixture.server, Command::Deposit { amount: 50_000 }));
    red_500(&mut fixture.server);
    noon_of(&fixture, 1);
    red_500(&mut fixture.server);
    noon_of(&fixture, 2);
    let before = account(&mut fixture.server);
    let claimable = before["claimable"].as_i64().unwrap_or_default();
    assert!(claimable > 0, "the close paid holders: {before}");
    let available = before["available"].as_i64().unwrap_or_default();
    funded(&mut fixture.server);

    let claimed = run(&mut fixture.server, Command::Claim);
    ok(&claimed);
    assert_corrected(&claimed, "claimed", available + claimable);
    assert_eq!(fixture.server.snapshot().balance, available + claimable - RESERVED);
}

#[test]
fn one_events_reply_carries_movement_and_wager_with_both_fee_aware_balances() {
    let mut fixture = fixture();
    funded(&mut fixture.server);
    let placed = place(&mut fixture.server, "player");
    let since = placed["seq"].as_u64().unwrap_or_default();
    let withdrawn = run(&mut fixture.server, Command::Withdraw { amount: 1_000 });
    ok(&withdrawn);
    place(&mut fixture.server, "player");

    let reply = fixture
        .server
        .execute("browser", Command::Events { since: Some(since) })
        .to_json();
    assert_eq!(kinds(&reply), ["withdrawn", "book_changed", "book_changed"], "{reply}");
    assert_eq!(reply["events"][1]["balance"], OPENING - 1_000 - 2 * RESERVED);
    assert_eq!(reply["events"][2]["balance"], OPENING - 1_000 - 3 * RESERVED);
    assert_eq!(reply["events"][2]["total_bet"], 3 * STAKE);
    assert_eq!(reply["state"]["balance"], OPENING - 1_000 - 3 * RESERVED);
}

fn started(name: &str) -> (support::Server, PathBuf) {
    let dir = state_dir(name);
    let seed = dir.with_extension("seed");
    std::fs::write(&seed, SEED_TEXT).unwrap_or_else(|e| unreachable!("{e}"));
    let clock = dir.with_extension("clock");
    std::fs::write(&clock, "0").unwrap_or_else(|e| unreachable!("{e}"));
    let options = [
        "--seed-file",
        seed.to_str().unwrap_or_default(),
        "--clock-file",
        clock.to_str().unwrap_or_default(),
    ];
    (serve_with(&dir, &options), clock)
}

fn noon_after(clock: &Path, days: i64) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or_default());
    let target = now - now.rem_euclid(DAY) + days * DAY + 12 * 3_600;
    std::fs::write(clock, (target - now).to_string()).unwrap_or_else(|e| unreachable!("{e}"));
}

fn mcp_funded(client: &mut Client) {
    ok(&client.call("open_table", &json!({"game": GAME})));
    ok(&client.call("place", &json!({"target": "player"})));
}

fn mcp_red_500(client: &mut Client) {
    ok(&client.call("select_chip", &json!({"value": 50_000})));
    ok(&client.call("place", &json!({"target": "red"})));
    let committed = client.call("commit", &json!({}));
    ok(&committed);
    assert_eq!(committed["state"]["last_net"], -50_000, "{committed}");
}

#[test]
fn mcp_deposit_with_a_funded_book_publishes_the_corrected_balance() {
    let (server, _clock) = started("lb-account-deposit");
    let mut client = Client::connect(&server);
    mcp_funded(&mut client);
    let deposited = client.call("deposit", &json!({"amount": 1_000}));
    ok(&deposited);
    assert_corrected(&deposited, "deposited", OPENING + 1_000);
}

#[test]
fn mcp_withdrawal_with_a_funded_book_enforces_the_fee_inclusive_boundary() {
    let (server, _clock) = started("lb-account-withdraw");
    let mut client = Client::connect(&server);
    mcp_funded(&mut client);
    let refused = client.call("withdraw", &json!({"amount": OPENING - STAKE}));
    assert_eq!(refused["refused"]["rule"], "book_on_felt", "{refused}");
    assert_eq!(refused["refused"]["live_limit"], OPENING - RESERVED);

    let withdrawn = client.call("withdraw", &json!({"amount": OPENING - RESERVED}));
    ok(&withdrawn);
    assert_corrected(&withdrawn, "withdrawn", RESERVED);
}

#[test]
fn mcp_claim_with_a_funded_book_publishes_the_corrected_balance() {
    let (server, clock) = started("lb-account-claim");
    let mut client = Client::connect(&server);
    ok(&client.call("open_table", &json!({"game": "american-roulette"})));
    ok(&client.call("deposit", &json!({"amount": 50_000})));
    mcp_red_500(&mut client);
    noon_after(&clock, 1);
    mcp_red_500(&mut client);
    noon_after(&clock, 2);
    let before = ok(&client.call("account", &json!({})))["account"].clone();
    let claimable = before["claimable"].as_i64().unwrap_or_default();
    assert!(claimable > 0, "the close paid holders: {before}");
    let available = before["available"].as_i64().unwrap_or_default();
    mcp_funded(&mut client);

    let claimed = client.call("claim", &json!({}));
    ok(&claimed);
    assert_corrected(&claimed, "claimed", available + claimable);
}
