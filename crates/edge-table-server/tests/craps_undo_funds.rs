//! Undo must reserve only the wallet's current spendable funds, including with a
//! contract already locked in a ledger book. Exercise the public command seam.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::{PublicEvent, Snapshot},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

struct Table {
    server: TableServer,
    journal: JournalHandle,
}

impl Table {
    fn new() -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), [5; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let journal = ledger.journal_handle();
        Self {
            server: TableServer::new(
                Box::new(ledger),
                GameRegistry::standard(),
                Identity {
                    id: DEVELOPMENT,
                    name: "dev".into(),
                    label: "agent".into(),
                },
                Box::new(clock),
            ),
            journal,
        }
    }

    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("test", command).to_json();
        let events = self
            .server
            .execute("fold", Command::Events { since: Some(0) })
            .to_json();
        let events: Vec<PublicEvent> = serde_json::from_value(events["events"].clone())
            .unwrap_or_else(|e| unreachable!("events: {e}"));
        assert_eq!(
            serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
            reply["state"],
            "event fold differs after {reply}"
        );
        reply
    }

    fn accept(&mut self, command: Command) -> Value {
        let reply = self.run(command);
        assert!(reply["ok"].is_object(), "{reply}");
        reply
    }

    fn lock_pass(&mut self) {
        self.accept(Command::SelectChip { value: 500 });
        for _ in 0..50 {
            if !self.server.snapshot().book.contains_key("craps.pass") {
                self.accept(place("craps.pass"));
            }
            let rolled = self.accept(Command::Commit { quote_id: None });
            if !rolled["state"]["game"]["point"].is_null() {
                assert_eq!(rolled["state"]["locked"], json!(["craps.pass"]));
                return;
            }
        }
        unreachable!("no point in fifty rolls")
    }
}

fn place(target: &str) -> Command {
    Command::Place {
        target: target.into(),
        chips: 1,
    }
}

fn withdrawal_then_undo(locked: bool) {
    let mut table = Table::new();
    table.accept(Command::OpenTable {
        game: "craps".into(),
    });
    if locked {
        table.lock_pass();
    }
    table.accept(Command::SelectChip { value: 50 });
    table.accept(place("craps.field"));
    let cleared = table.accept(Command::Clear);
    let free = cleared["state"]["balance"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("balance missing: {cleared}"));
    table.accept(Command::Withdraw { amount: free });
    let mut before = table.server.snapshot().clone();
    let journal_before = table.journal.envelopes();
    assert_eq!(before.balance, 0);
    if locked {
        assert_eq!(before.book.get("craps.pass"), Some(&500));
        assert!(before.locked.contains("craps.pass"));
    } else {
        assert!(before.book.is_empty());
    }

    let refused = table.run(Command::Undo);
    assert_eq!(
        refused["refused"]["rule"], "insufficient_balance",
        "{refused}"
    );
    let after = table.server.snapshot();
    before.seq = after.seq;
    assert_eq!(
        &before, after,
        "refused undo must leave the whole layout unchanged"
    );
    assert_eq!(
        table.journal.envelopes(),
        journal_before,
        "undo cannot move money"
    );

    // Refusal retains the undo entry: once funds return, exactly that edit is restored.
    table.accept(Command::Deposit { amount: 50 });
    let restored = table.accept(Command::Undo);
    assert_eq!(restored["state"]["book"]["craps.field"], 50, "{restored}");
    assert_eq!(restored["state"]["balance"], 0, "{restored}");
    if locked {
        assert_eq!(restored["state"]["book"]["craps.pass"], 500);
        assert_eq!(restored["state"]["locked"], json!(["craps.pass"]));
    } else {
        assert_eq!(restored["state"]["book"], json!({"craps.field": 50}));
    }
}

#[test]
fn undo_after_withdrawing_all_funds_is_refused_atomically_and_can_be_retried() {
    withdrawal_then_undo(false);
}

#[test]
fn undo_cannot_spend_a_locked_contracts_principal_after_withdrawal() {
    withdrawal_then_undo(true);
}
