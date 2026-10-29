//! DT-21 (`codex-7e0866bf`): another table's owed book is paid before a Dragon Tiger hand,
//! and the Dragon Tiger wager is then refused. The served balance carries the recovered
//! payment, the unaccepted book stays on the felt, and the public stream replays to the same
//! snapshot. Direct seat calls only arrange the other table's owed book.
use craps_terminal::{
    american_roulette::{economy as roulette, rules::Bet as Spot},
    dragon_tiger::{
        economy as dragon,
        rules::{Bet as DragonBet, Table as DragonTable},
    },
    economy::{
        adapter::{Play, Wallet},
        clock::{Clock, UnixTime},
        units::Cents,
    },
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    game::GameRegistry,
    protocol::{PublicEvent, Snapshot},
    seat::{table_seed, Step},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc,
    },
};

const GAME: &str = "dragon-tiger";
const NOW: i64 = 1_792_000_000;
const SEED: [u8; 32] = [0x2d; 32];

/// Every read fails settlement while the count is 0; -1 never fails.
#[derive(Clone)]
struct Failing(Arc<AtomicI64>);

impl Clock for Failing {
    fn now(&self) -> UnixTime {
        if self.0.load(Ordering::SeqCst) == 0 {
            UnixTime(NOW - 3 * 86_400)
        } else {
            UnixTime(NOW)
        }
    }
}

struct Table {
    server: TableServer,
    wallet: Wallet,
}

impl Table {
    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("recovered", command).to_json();
        let stream = self
            .server
            .execute("fold", Command::Events { since: Some(0) })
            .to_json();
        let events: Vec<PublicEvent> = serde_json::from_value(stream["events"].clone())
            .unwrap_or_else(|error| unreachable!("public stream: {error}"));
        assert_eq!(
            serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
            serde_json::to_value(self.server.snapshot()).unwrap_or_default(),
            "the replayed snapshot equals the served one after {reply}"
        );
        reply
    }
}

/// A session whose seat owes another table's 200 gross: its settlement failed once, and the
/// next commit's payable rule pays it.
fn owed_elsewhere() -> Table {
    let clock = Failing(Arc::new(AtomicI64::new(-1)));
    let ledger = LocalLedger::development(clock.clone(), SEED)
        .unwrap_or_else(|error| unreachable!("ledger: {error}"));
    let seat = ledger
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("development seat"));
    let stakes = BTreeMap::from([(Spot::Red, 100)]);
    let (book, _) = seat
        .commit(roulette::request(&stakes), &roulette::rules())
        .unwrap_or_else(|refusal| unreachable!("roulette book: {refusal:?}"))
        .unwrap_or_else(|refused| unreachable!("roulette accepted: {refused:?}"));
    clock.0.store(0, Ordering::SeqCst);
    let owed = seat.settle(book, Cents(200), None);
    assert!(
        matches!(owed.as_slice(), [Step::Credited { .. }]),
        "owed: {owed:?}"
    );
    clock.0.store(-1, Ordering::SeqCst);
    let wallet = seat.wallet().clone();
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
    Table { server, wallet }
}

#[test]
fn a_refused_wager_after_another_tables_owed_book_pays_serves_the_recovered_balance() {
    let mut table = owed_elsewhere();
    let opened = table.run(Command::OpenTable { game: GAME.into() });
    assert!(opened["ok"].is_object(), "{opened}");
    table.run(Command::SelectChip { value: 50_000 });
    let placed = table.run(Command::Place {
        target: "suited_tie".into(),
        chips: 1,
    });
    assert_eq!(
        placed["state"]["book"],
        json!({"suited_tie": 50_000}),
        "{placed}"
    );
    let owing = table.wallet.available().0;

    let refused = table.run(Command::Commit { quote_id: None });
    let available = table.wallet.available().0;
    assert_eq!(available, owing + 200, "the other table's book was paid");
    assert!(
        refused["refused"]["reason"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Refused before the deal:"),
        "the Dragon Tiger wager is refused: {refused}"
    );
    let state = &refused["state"];
    assert_eq!(state["book"], json!({"suited_tie": 50_000}), "{refused}");
    assert_eq!(state["total_bet"], 50_000);
    assert_eq!(
        state["balance"],
        available - 50_000,
        "balance + total bet is the wallet's available: {refused}"
    );

    assert_room(&mut table, available - 50_000);
}

/// The Dragon target's quoted room is the lesser of its limit's room and `balance`, exactly.
fn assert_room(table: &mut Table, balance: i64) {
    let target = table.run(Command::QuoteTarget {
        target: "dragon".into(),
    });
    let quoted = &target["ok"]["target"];
    let room = quoted["live_maximum"].as_i64().unwrap_or_default();
    let limit_room =
        quoted["limit"].as_i64().unwrap_or_default() - quoted["stake"].as_i64().unwrap_or_default();
    assert_eq!(room, limit_room.min(balance), "{target}");
    let rule = if balance < limit_room {
        "balance"
    } else {
        "target_limit"
    };
    assert_eq!(quoted["live_rule"], rule, "{target}");
}

/// DT-21 review: the balance refresh holds on error as on refusal. Another table's owed book
/// is paid, then the Dragon Tiger hand meets `economy_error` (a competing session advanced
/// the shoe): the served balance carries the payment and the competing hand, the book stays.
#[test]
fn an_economy_error_after_another_tables_owed_book_pays_serves_the_recovered_balance() {
    let mut table = owed_elsewhere();
    let opened = table.run(Command::OpenTable { game: GAME.into() });
    assert!(opened["ok"].is_object(), "{opened}");
    let placed = table.run(Command::Place {
        target: "dragon".into(),
        chips: 1,
    });
    let stake = placed["state"]["total_bet"].as_i64().unwrap_or_default();
    assert!(stake > 0, "{placed}");
    let owing = table.wallet.available().0;
    // A second session plays hand one of the identity's shoe on the shared wallet.
    let shoe = DragonTable::new(table_seed(&SEED, DEVELOPMENT, GAME, 0));
    let prepared = shoe
        .prepare_continuation()
        .unwrap_or_else(|e| unreachable!("prepared: {e}"));
    let stakes = BTreeMap::from([(DragonBet::Dragon, 100)]);
    let played = table
        .wallet
        .play_recoverable_dragon(dragon::request(&stakes, prepared.quote_shoe()), prepared)
        .unwrap_or_else(|e| unreachable!("competing hand: {e}"));
    assert!(matches!(played, Play::Settled { .. }));
    let competed = table.wallet.available().0;

    let failed = table.run(Command::Commit { quote_id: None });
    assert_eq!(failed["refused"]["rule"], "economy_error", "{failed}");
    let available = table.wallet.available().0;
    assert_eq!(available, competed + 200, "the other table's book was paid");
    assert_ne!(available, owing, "money moved before the error");
    let state = &failed["state"];
    assert_eq!(state["book"], placed["state"]["book"], "{failed}");
    assert_eq!(
        state["balance"],
        available - stake,
        "balance + total bet is the wallet's available: {failed}"
    );
    assert_room(&mut table, available - stake);
}
