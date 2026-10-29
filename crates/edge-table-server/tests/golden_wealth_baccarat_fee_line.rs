//! The fee line's numbers are the server's (GW-04c; grill Q53, Q115; Codex review of 8ab4e80c):
//! every `game_state` this table emits carries `book: {stake, fee}` for the book on the felt,
//! the crate's `total_bet()` and `fees()`. An accepted edit's reply and a movement's reply each
//! carry a fresh `game_state` beside their `book_changed`; a coup's reveal states carry the
//! committed book's, and its clearing state the next book's. A 1.00 chip at this table takes a
//! 0.20 fee (brief §4 "Fee line"). Played in process through [`TableServer::execute`].
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const GENESIS: i64 = 1_792_000_000;
const ONE: i64 = 100;
const DAY: i64 = 86_400;

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"))
        .with_house_donation(Cents(100_000_000_000_000))
        .unwrap_or_else(|e| unreachable!("donation: {e}"));
    clock.advance(DAY + 1);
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
    let open = run(
        &mut server,
        Command::OpenTable {
            game: "golden-wealth-baccarat".into(),
        },
    );
    assert_eq!(
        game_states(&open)[0]["book"],
        json!({"stake": 0, "fee": 0}),
        "{open}"
    );
    run(&mut server, Command::SelectChip { value: ONE });
    server
}

fn run(server: &mut TableServer, command: Command) -> Value {
    let reply = server.execute("test", command).to_json();
    assert!(reply["ok"].is_object(), "{reply}");
    reply
}

fn place(server: &mut TableServer, target: &str, chips: u32) -> Value {
    run(
        server,
        Command::Place {
            target: target.into(),
            chips,
        },
    )
}

fn game_states(reply: &Value) -> Vec<Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == "game_state")
        .map(|e| e["state"].clone())
        .collect()
}

/// The reply's own `game_state` (exactly one, unpaced, after its `book_changed`) and the
/// snapshot's `game`, both carrying `{stake, fee}`.
fn served(reply: &Value, stake: i64, fee: i64) {
    let kinds: Vec<&str> = reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["kind"].as_str())
        .collect();
    let changed = kinds.iter().position(|k| *k == "book_changed");
    let state = kinds.iter().position(|k| *k == "game_state");
    assert!(
        changed.is_some() && state > changed,
        "a game_state after the book_changed: {kinds:?}"
    );
    let states = game_states(reply);
    assert_eq!(states.len(), 1, "{reply}");
    let book = json!({"stake": stake, "fee": fee});
    assert_eq!(states[0]["book"], book, "{reply}");
    assert_eq!(reply["state"]["game"]["book"], book, "{reply}");
    assert_eq!(reply["state"]["total_bet"], stake, "{reply}");
    // The state keeps what it carried: the charged cards (none between coups) and the badge.
    assert_eq!(states[0]["charged"], json!([]), "{reply}");
    assert!(states[0]["late_shoe"].is_boolean(), "{reply}");
}

#[test]
fn every_accepted_edit_serves_the_books_stake_and_fee() {
    let mut server = server();
    served(&place(&mut server, "player", 1), ONE, 20);
    served(&place(&mut server, "banker", 2), 3 * ONE, 60);
    served(&run(&mut server, Command::Undo), ONE, 20);
    served(
        &run(
            &mut server,
            Command::Remove {
                target: "player".into(),
            },
        ),
        0,
        0,
    );
    place(&mut server, "player", 1);
    served(&run(&mut server, Command::Double), 2 * ONE, 40);
    served(&run(&mut server, Command::Clear), 0, 0);
}

#[test]
fn a_deposit_and_a_withdrawal_under_the_book_serve_its_stake_and_fee() {
    let mut server = server();
    place(&mut server, "player", 1);
    served(&run(&mut server, Command::Deposit { amount: 10 }), ONE, 20);
    served(&place(&mut server, "player", 1), 2 * ONE, 40);
    served(
        &run(&mut server, Command::Withdraw { amount: 10 }),
        2 * ONE,
        40,
    );
}

/// Deals 1.00 on Player until a coup with `net` of the wanted sign; returns the commit reply.
fn coup_where(server: &mut TableServer, won: bool) -> Value {
    for _ in 0..40 {
        if server
            .execute("test", Command::Rebet)
            .to_json()
            .get("ok")
            .is_none()
        {
            place(server, "player", 1);
        }
        let committed = run(server, Command::Commit { quote_id: None });
        let net: i64 = committed["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["kind"] == "settled")
            .filter_map(|e| e["net"].as_i64())
            .sum();
        if (won && net > 0) || (!won && net < 0) {
            return committed;
        }
    }
    unreachable!("no coup with the wanted result in 40 coups");
}

#[test]
fn a_coups_reveal_states_carry_the_committed_book_and_its_clear_the_next() {
    let mut server = server();
    let committed = coup_where(&mut server, false);
    let states = game_states(&committed);
    assert!(states.len() >= 2, "{committed}");
    let (clear, reveal) = states.split_last().expect("states");
    for state in reveal {
        assert_eq!(
            state["book"],
            json!({"stake": ONE, "fee": 20}),
            "{committed}"
        );
    }
    assert_eq!(clear["book"], json!({"stake": 0, "fee": 0}), "{committed}");
    assert_eq!(clear["charged"], json!([]), "{committed}");
}

#[test]
fn double_and_deal_after_a_losing_and_a_winning_coup_serves_the_doubled_books_fee() {
    for won in [false, true] {
        let mut server = server();
        coup_where(&mut server, won);
        served(&run(&mut server, Command::Rebet), ONE, 20);
        served(&run(&mut server, Command::Double), 2 * ONE, 40);
    }
}
