//! LJ-15 through the real binary: one identity, several MCP clients (one standing in for the
//! browser), one account (ADR 0002, grill log Q57, G13, seam request R8). The node gives a
//! writer identity one Table Server session, whatever transport it arrives on
//! (`node.rs` `principal`), and never reaps it while the node runs; an MCP client's session is
//! only its transport. So
//!
//! - after every hand of either client, both read the same `carry`, the ledger's;
//! - a client that exits mid-decision leaves the hand where it was: another client of the
//!   identity reattaches, reads the same `offered` (offers and revision) and finishes it; and
//!   the canonical journal and the economy's journal equal an uninterrupted run's, one caller
//!   sending the same commands at the same times.
mod support;

use craps_terminal::blackjack::economy::Variant;
use craps_terminal::blackjack::rules::{Bet, Decision, Phase, Table};
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use craps_terminal::lightning_blackjack::rules::Lightning;
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    games::lightning_blackjack::book,
    seat::table_seed,
    server::{Identity, TableServer},
    transcript::{self, canonical_journal},
};
use serde_json::{json, Value};
use std::{fmt::Write, path::Path};
use support::{serve_with, state_dir, Client, Server};

const GAME: &str = "lightning-blackjack";
const MAIN: &str = "hand-1.main";
/// The journeys' development donation (LJ-02): stock genesis admits no Main.
const DONATION: i64 = 1_000_000_000;

fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

fn hex(seed: &[u8; 32]) -> String {
    seed.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// A served node on `seed` with the donation, its economic clock a day ahead so a healthy
/// close anchors the donated capacity (as LJ-02's journeys).
fn served(dir: &Path, seed: &[u8; 32]) -> Server {
    let seed_file = dir.join("fixed-seed");
    must(std::fs::write(&seed_file, hex(seed)));
    let clock = dir.join("clock-offset");
    must(std::fs::write(&clock, "0"));
    let server = serve_with(
        dir,
        &[
            "--seed-file",
            seed_file.to_str().unwrap_or_default(),
            "--house-donation",
            &DONATION.to_string(),
            "--clock-file",
            clock.to_str().unwrap_or_default(),
        ],
    );
    must(std::fs::write(&clock, "86401"));
    server
}

/// The twin deals a 1.00 Main: whether the hand then waits for a decision.
fn deal(table: &mut Table, lightning: &mut Lightning) -> bool {
    must(table.clear());
    table.balance = 1_000_000_000;
    must(table.place(0, Bet::Main, 100));
    let offer = lightning.pending_offer();
    lightning.freeze(table, offer);
    lightning.publish_offer();
    must(table.deal());
    must(table.reveal_opening());
    matches!(table.phase, Phase::Insurance | Phase::Player)
}

/// The twin declines insurance and stands; whether the hand earned a charge.
fn stand(table: &mut Table, lightning: &Lightning) -> bool {
    if table.phase == Phase::Insurance {
        must(table.decide(Decision::DeclineInsurance));
    }
    while table.phase == Phase::Player {
        must(table.decide(Decision::Stand));
    }
    must(table.complete_dealer());
    let results = table.projected_settlements().unwrap_or_default();
    let earned = Variant::Lightning(lightning.boost())
        .earned(&results, table)
        .is_some();
    must(table.settle());
    earned
}

/// A seed whose identity's first table deals a first hand that waits for a decision and wins
/// by standing, a second hand that waits, and a third that waits.
fn seed() -> [u8; 32] {
    (0..=u16::MAX)
        .find_map(|counter| {
            let mut seed = [0x5e; 32];
            seed[..2].copy_from_slice(&counter.to_le_bytes());
            let (mut table, mut lightning) =
                book::configured(table_seed(&seed, DEVELOPMENT, GAME, 0));
            let wins = deal(&mut table, &mut lightning) && stand(&mut table, &lightning);
            let second = wins && deal(&mut table, &mut lightning);
            if second {
                stand(&mut table, &lightning);
            }
            (second && deal(&mut table, &mut lightning)).then_some(seed)
        })
        .unwrap_or_else(|| unreachable!("a seed for the three hands"))
}

/// The account's carry in the exported journal, in `game_state.carry`'s shape.
fn ledger_carry(dir: &Path) -> Value {
    let (envelopes, journal) = support::journal(dir);
    let account = support::player(&envelopes);
    let state = journal.state();
    state
        .exposure
        .carries
        .get(&account)
        .map_or(Value::Null, |open| {
            let left = open
                .forfeit_at
                .0
                .checked_sub(state.clock.open_epoch.0)
                .map_or(0, |days| days + 1);
            json!({
                "multiplier": open.carry.multiplier.0,
                "limit": open.carry.limit.0,
                "closes_left": left,
                "reserve": open.exposure.0,
            })
        })
}

fn ok(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    assert!(reply["ok"].is_object(), "{tool}: {reply}");
    reply
}

/// Decides `action` on the reply's offer of it.
fn decide(client: &mut Client, last: &Value, action: &str, request: &str) -> Value {
    let offer = last["state"]["offers"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|offer| offer["action"] == action && offer["unavailable"].is_null())
        .unwrap_or_else(|| unreachable!("{action} offered: {last}"));
    let mut arguments = json!({
        "action": action,
        "intent": last["state"]["intent"],
        "revision": last["state"]["offers_revision"],
        "request": request,
    });
    if let Some(target) = offer["target"].as_str() {
        arguments["target"] = json!(target);
    }
    ok(client, "decide", &arguments)
}

/// Declines insurance and stands until the hand is over.
fn stand_out(client: &mut Client, mut last: Value, tag: &str) -> Value {
    let mut count = 0;
    while last["state"]["phase"] == "deciding" {
        count += 1;
        let insurance = last["state"]["offers"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|offer| offer["action"] == "no_insurance");
        let action = if insurance { "no_insurance" } else { "stand" };
        last = decide(client, &last, action, &format!("{tag}-{count}"));
    }
    last
}

/// Places a 1.00 Main and DEALs: the hand waits for a decision.
fn deal_hand(client: &mut Client) -> Value {
    ok(client, "select_chip", &json!({"value": 100}));
    ok(client, "place", &json!({"target": MAIN}));
    let dealt = ok(client, "commit", &json!({}));
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    dealt
}

/// Both clients read the account's charge, the ledger's.
fn same_carry(dir: &Path, clients: [&mut Client; 2]) -> Value {
    let carries: Vec<Value> = clients
        .into_iter()
        .map(|client| ok(client, "state", &json!({}))["state"]["game"]["carry"].clone())
        .collect();
    assert_eq!(carries[0], carries[1], "one account, one charge");
    assert_eq!(carries[0], ledger_carry(dir), "the ledger's charge");
    carries[0].clone()
}

/// One caller sends the transcript's commands at their times to a fresh ledger on the seed:
/// its canonical journal and economy journal equal the served run's.
fn assert_uninterrupted(dir: &Path, seed: [u8; 32]) {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (header, records) = must(transcript::parse(&text));
    assert!(
        records
            .iter()
            .map(|record| record.caller.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            >= 3,
        "three MCP clients sent the served run's commands"
    );
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let ledger = must(
        LocalLedger::development(clock.clone(), seed)
            .and_then(|ledger| ledger.with_house_donation(Cents(DONATION))),
    );
    let journal = ledger.journal_handle();
    let mut one = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    for record in &records {
        clock.set(UnixTime(record.time));
        one.execute("uninterrupted", record.command.clone());
    }
    assert_eq!(
        canonical_journal(&records),
        canonical_journal(one.transcript()),
        "the canonical journal of an uninterrupted run"
    );
    assert_eq!(journal.envelopes(), support::journal(dir).0);
}

#[test]
fn two_clients_of_one_identity_share_the_charge_and_a_reattached_client_finishes_the_hand() {
    let seed = seed();
    let dir = state_dir("leyden-sessions");
    let server = served(&dir, &seed);
    let mut agent = Client::connect(&server);
    let mut browser = Client::connect(&server);
    assert_eq!(
        same_carry(&dir, [&mut agent, &mut browser]),
        Value::Null,
        "no charge yet"
    );
    ok(&mut agent, "open_table", &json!({"game": GAME}));

    // Hand 1, the agent's: it wins and keeps a charge both clients read.
    let dealt = deal_hand(&mut agent);
    let won = stand_out(&mut agent, dealt, "one");
    assert!(won["state"]["game"]["carry"].is_object(), "{won}");
    let earned = same_carry(&dir, [&mut agent, &mut browser]);
    assert_eq!(earned["closes_left"], 7, "{earned}");

    // Hand 2, the browser's: its Main redeems the charge, which neither client reads while the
    // hand holds it; after it, both read what the ledger holds.
    let dealt = deal_hand(&mut browser);
    let consumed = dealt["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "game_state")
        .map(|event| event["state"]["consumed"].clone())
        .unwrap_or_default();
    assert_eq!(consumed["multiplier"], earned["multiplier"], "{dealt}");
    assert_eq!(
        same_carry(&dir, [&mut agent, &mut browser]),
        Value::Null,
        "the redeeming hand holds it"
    );
    stand_out(&mut browser, dealt, "two");
    same_carry(&dir, [&mut agent, &mut browser]);

    // Hand 3, the agent's: the agent exits mid-decision.
    let dealt = deal_hand(&mut agent);
    let offered = (
        dealt["state"]["offers"].clone(),
        dealt["state"]["offers_revision"].clone(),
    );
    drop(agent);

    // Another client of the identity reattaches: the same hand, at the same offer.
    let mut reattached = Client::connect(&server);
    let resumed = ok(&mut reattached, "state", &json!({}));
    assert_eq!(resumed["state"]["phase"], "deciding", "{resumed}");
    assert_eq!(
        (
            resumed["state"]["offers"].clone(),
            resumed["state"]["offers_revision"].clone()
        ),
        offered,
        "the hand resumes at the same offered"
    );
    assert_eq!(resumed["state"]["game"], dealt["state"]["game"]);
    assert!(
        resumed["state"]["cards"]["dealer"][1].is_null(),
        "{resumed}"
    );
    let finished = stand_out(&mut reattached, resumed, "three");
    assert_eq!(finished["state"]["phase"], "open", "{finished}");
    same_carry(&dir, [&mut browser, &mut reattached]);

    drop((browser, reattached));
    drop(server);
    assert_uninterrupted(&dir, seed);
}
