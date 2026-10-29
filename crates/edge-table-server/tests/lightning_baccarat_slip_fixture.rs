//! LB-CX14 (Codex `e4584d6f` finding 3, at this table): the slip of Player 10 with the 1.00
//! chip. The Table Server's quote of the book is the fixture the web package's slip test reads
//! (`web/src/games/lightning-baccarat/fixtures/slip-player-10.json`), so the browser's unit
//! test prints a real quote, not a figure made by hand. This test pins the fixture to the
//! server (re-bless with `LB_BLESS_SLIP=1`) and checks the slip's expected back in exact
//! integers: the stake plus the mandatory 20% fee less C, never the stake less C.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../web/src/games/lightning-baccarat/fixtures/slip-player-10.json"
);

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

/// The quote of Player 10 with the 1.00 chip, as the server serves it.
fn quoted() -> Value {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [0x07; 32]).expect("ledger");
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
    let opened = run(
        &mut server,
        Command::OpenTable {
            game: "lightning-baccarat".into(),
        },
    );
    assert!(opened["ok"].is_object(), "{opened}");
    run(&mut server, Command::SelectChip { value: 100 });
    for _ in 0..10 {
        let placed = run(
            &mut server,
            Command::Place {
                target: "player".into(),
                chips: 1,
            },
        );
        assert!(placed["ok"].is_object(), "{placed}");
    }
    let reply = run(&mut server, Command::Quote);
    let quote = &reply["ok"]["quote"];
    assert!(quote.is_object(), "{reply}");
    json!({
        "stake": quote["stake"],
        "fees": quote["fees"],
        "expected_cost": quote["expected_cost"],
        "slip": quote["slip"],
    })
}

/// `n` cents as the table prints them with its unit: `11.85 CMLOC`.
fn text(cents: i128) -> String {
    format!("{}.{:02} CMLOC", cents / 100, cents % 100)
}

/// (stake + fees - C) in cents, rounded half up, from C's `p/q` text.
fn expected_back(stake: i64, fees: i64, cost: &str) -> i128 {
    let (p, q) = cost.split_once('/').unwrap_or((cost, "1"));
    let (p, q) = (p.parse::<i128>().expect("p"), q.parse::<i128>().expect("q"));
    let num = i128::from(stake + fees) * q - p;
    (2 * num + q) / (2 * q)
}

#[test]
fn the_slip_of_player_10_counts_the_mandatory_fee_in_its_expected_back() {
    let served = quoted();
    let stake = served["stake"].as_i64().expect("stake");
    let fees = served["fees"].as_i64().expect("fees");
    let cost = served["expected_cost"].as_str().expect("cost");
    assert_eq!((stake, fees), (1000, 200), "ten 1.00 chips and the 20% fee");
    let back = &served["slip"]["expected_back_text"];
    assert_eq!(*back, text(expected_back(stake, fees, cost)).as_str());
    assert_ne!(
        *back,
        text(expected_back(stake, 0, cost)).as_str(),
        "never the stake less C"
    );
    assert_eq!(served["slip"]["stake_text"], text(i128::from(stake)).as_str());
    let pretty = format!("{}\n", serde_json::to_string_pretty(&served).expect("json"));
    if std::env::var_os("LB_BLESS_SLIP").is_some() {
        std::fs::write(FIXTURE, &pretty).expect("write the fixture");
    }
    let held = std::fs::read_to_string(FIXTURE).unwrap_or_default();
    assert_eq!(
        held, pretty,
        "the web fixture is the server's quote (LB_BLESS_SLIP=1 re-blesses it)"
    );
}
