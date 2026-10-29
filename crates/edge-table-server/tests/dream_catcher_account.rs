//! DC-17, the Lantern Wheel's editable balance against custody (Codex review of d090b5e5,
//! finding 1; ADR DC-0002): deposits, withdrawals and claims that arrive while a book is on
//! the felt keep that book's reservation, and undo and clear afterwards restore books, not
//! the balances custody held before the movement. After every step the balance the table
//! serves is the ledger's available less the book on the felt (the public fold's rule).
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

/// 2026-10-16 10:00 UTC: ten hours into an EDGE day.
const GENESIS: i64 = 1_792_108_800 + 10 * 3_600;
const DAY: i64 = 86_400;

struct Table {
    server: TableServer,
    clock: ScriptedClock,
}

/// A development ledger whose first two red books both lose (seed 3, as `account.rs`), with
/// the Lantern Wheel open.
fn table() -> Table {
    let mut table = ledger();
    table.server.execute(
        "agent",
        Command::OpenTable {
            game: "dream-catcher".into(),
        },
    );
    table
}

fn ledger() -> Table {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger =
        LocalLedger::development(clock.clone(), [3; 32]).unwrap_or_else(|e| unreachable!("{e}"));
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
    Table { server, clock }
}

impl Table {
    /// Runs `command`, which must be accepted, and checks the served balance against custody.
    fn run(&mut self, command: Command) -> Value {
        self.clock.advance(2);
        let reply = self.server.execute("agent", command).to_json();
        assert!(reply["ok"].is_object(), "refused: {reply}");
        self.assert_reconciled(&reply);
        reply
    }

    /// The editable balance is custody's available less the book: in the reply's state, in
    /// the last `book_changed` the module emitted, and in a snapshot folded from nothing.
    fn assert_reconciled(&mut self, reply: &Value) {
        let state = &reply["state"];
        let book: i64 = state["book"]
            .as_object()
            .map(|b| b.values().filter_map(Value::as_i64).sum())
            .unwrap_or_default();
        assert_eq!(state["total_bet"], book, "{reply}");
        let available = self.available();
        assert_eq!(
            state["balance"],
            available - book,
            "served balance: {reply}"
        );
        if let Some(changed) = reply["events"].as_array().and_then(|events| {
            events
                .iter()
                .rev()
                .find(|event| event["type"] == "book_changed")
        }) {
            assert_eq!(
                changed["balance"],
                available - book,
                "the module's balance: {changed}"
            );
        }
    }

    fn available(&mut self) -> i64 {
        let reply = self.server.execute("agent", Command::Account).to_json();
        reply["ok"]["account"]["available"]
            .as_i64()
            .unwrap_or_else(|| unreachable!("{reply}"))
    }

    fn place(&mut self, target: &str, chips: u32) -> Value {
        self.run(Command::Place {
            target: target.into(),
            chips,
        })
    }
}

#[test]
fn a_withdrawal_between_a_placement_and_its_undo_leaves_the_book_reserved() {
    let mut table = table();
    let opened = table.available();
    table.place("two", 1);
    table.run(Command::Withdraw { amount: 100 });
    let undone = table.run(Command::Undo);
    assert_eq!(undone["state"]["book"], json!({}));
    assert_eq!(undone["state"]["balance"], opened - 100);
}

#[test]
fn a_withdrawal_between_a_placement_and_a_clear_returns_only_the_book() {
    let mut table = table();
    let opened = table.available();
    table.place("one", 1);
    table.run(Command::Withdraw { amount: 100 });
    let cleared = table.run(Command::Clear);
    // 1,000.00 opened, 1.00 withdrawn, the 0.10 book cleared: 999.00, not 999.10.
    assert_eq!(cleared["state"]["balance"], opened - 100);
}

#[test]
fn a_deposit_between_two_placements_survives_undoing_both() {
    let mut table = table();
    let opened = table.available();
    table.place("five", 2);
    table.run(Command::Deposit { amount: 2_500 });
    table.place("all", 1);
    let once = table.run(Command::Undo);
    assert_eq!(once["state"]["book"], json!({"five": 20}));
    let twice = table.run(Command::Undo);
    assert_eq!(twice["state"]["book"], json!({}));
    assert_eq!(twice["state"]["balance"], opened + 2_500);
}

impl Table {
    /// Two losing 500.00 red books at American Roulette on EDGE days 0 and 1, then noon of
    /// day 2: close 1 has paid holders, so there is a distribution to claim (as `account.rs`).
    fn earn_a_distribution(&mut self) {
        let midnight = GENESIS - GENESIS.rem_euclid(DAY);
        for command in [
            Command::OpenTable {
                game: "american-roulette".into(),
            },
            Command::Deposit { amount: 50_000 },
        ] {
            let reply = self.server.execute("agent", command).to_json();
            assert!(reply["ok"].is_object(), "{reply}");
        }
        for day in [None, Some(1)] {
            if let Some(day) = day {
                self.clock.set(UnixTime(midnight + day * DAY + 12 * 3_600));
            }
            for command in [
                Command::SelectChip { value: 50_000 },
                Command::Place {
                    target: "red".into(),
                    chips: 1,
                },
                Command::Commit { quote_id: None },
            ] {
                self.clock.advance(2);
                let reply = self.server.execute("agent", command).to_json();
                assert!(reply["ok"].is_object(), "{reply}");
            }
        }
        self.clock.set(UnixTime(midnight + 2 * DAY + 12 * 3_600));
    }
}

#[test]
fn a_claim_with_a_book_on_the_felt_keeps_the_book_reserved() {
    let mut table = ledger();
    table.earn_a_distribution();
    let opened = table.run(Command::OpenTable {
        game: "dream-catcher".into(),
    });
    let opened = opened["state"]["balance"].as_i64().unwrap_or_default();
    table.place("ten", 3);
    let claimed = table.run(Command::Claim);
    let amount = claimed["events"][0]["amount"].as_i64().unwrap_or_default();
    assert!(amount > 0, "a distribution was claimed: {claimed}");
    let undone = table.run(Command::Undo);
    assert_eq!(undone["state"]["book"], json!({}));
    assert_eq!(undone["state"]["balance"], opened + amount);
    table.place("forty", 1);
    let cleared = table.run(Command::Clear);
    assert_eq!(cleared["state"]["balance"], opened + amount);
}

#[test]
fn a_deposit_straight_after_a_placement_survives_its_undo() {
    let mut table = table();
    let opened = table.available();
    table.place("twenty", 1);
    table.run(Command::Deposit { amount: 500 });
    let undone = table.run(Command::Undo);
    assert_eq!(undone["state"]["book"], json!({}));
    assert_eq!(undone["state"]["balance"], opened + 500);
}
