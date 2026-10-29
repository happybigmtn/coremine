//! Craps at the Table Server's core (seam S5, Craps' walking skeleton): the game's module in
//! its slot, rolling dice from table chance through the table seat on the local ledger. Every
//! step checks that the snapshot folded from the stream equals the served one.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::{PublicEvent, Snapshot},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const GAME: &str = "craps";

struct Table {
    server: TableServer,
    journal: JournalHandle,
}

fn table(seed: u8) -> Table {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    Table { server, journal }
}

impl Table {
    /// Runs `command` and checks the fold of the whole stream against the served snapshot.
    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("test", command).to_json();
        let all = self
            .server
            .execute("fold", Command::Events { since: Some(0) })
            .to_json();
        let events: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
            .unwrap_or_else(|e| unreachable!("events: {e}"));
        assert_eq!(
            serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
            reply["state"],
            "fold differs from served after {reply}"
        );
        reply
    }

    fn open(&mut self) -> Value {
        self.run(Command::OpenTable { game: GAME.into() })
    }
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| e["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn craps_is_listed_open_and_opens_with_its_chips_and_roster() {
    let mut t = table(3);
    let tables = t.run(Command::ListTables);
    let craps = tables["ok"]["tables"]
        .as_array()
        .and_then(|all| all.iter().find(|l| l["game"] == GAME))
        .cloned()
        .unwrap_or_default();
    assert_eq!(craps["available"], true, "{craps}");
    assert_eq!(
        craps["runs"]["reason"],
        "Runs unavailable · decision or contract policy"
    );
    let opened = t.open();
    assert_eq!(kinds(&opened), ["table_opened", "game_state"], "{opened}");
    let info = &opened["state"]["table"];
    assert_eq!(
        info["chips"],
        json!([50, 100, 200, 500, 2500, 10000, 50000])
    );
    assert_eq!(info["limits"]["stake_quantum"], 50);
    assert_eq!(info["roster"]["artifact"], "craps-roster.json");
    assert_eq!(info["roster"]["targets"], 28);
    assert_eq!(opened["state"]["balance"], t.journal_available());
}

impl Table {
    /// The player's available balance in the economy journal's own projection.
    fn journal_available(&self) -> i64 {
        use craps_terminal::economy::{
            journal::{events::EconomicEvent, ledger::Genesis, Journal},
            quote::policy::Profile,
            units::AtomicPerChip,
        };
        let envelopes = self.journal.envelopes();
        let genesis = Genesis::recorded(&envelopes, Profile::Testnet, AtomicPerChip::CENTS)
            .unwrap_or_else(|| unreachable!("no known genesis"));
        let journal = Journal::replay(genesis, &envelopes);
        let account = envelopes
            .iter()
            .find_map(|e| match &e.event {
                EconomicEvent::Deposited(transfer) => Some(transfer.account),
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("no account opened"));
        journal.state().accounts[&account].available.0
    }
}

fn place(target: &str, chips: u32) -> Command {
    Command::Place {
        target: target.into(),
        chips,
    }
}

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == kind)
        .collect()
}

impl Table {
    /// Rolls (commits the layout) and checks the credit against the economy journal.
    fn roll(&mut self) -> Value {
        let reply = self.run(Command::Commit { quote_id: None });
        assert!(reply["ok"].is_object(), "{reply}");
        let credited = events_of(&reply, "credited");
        assert_eq!(credited.len(), 1, "{reply}");
        assert_eq!(credited[0]["balance"], self.journal_available(), "{reply}");
        reply
    }

    /// Rolls until a Pass Line on the layout has a point (re-placing it after a come-out
    /// natural or craps resolves it), returning the point.
    fn roll_to_a_point(&mut self) -> u64 {
        for _ in 0..50 {
            if !self.server.snapshot().book.contains_key("craps.pass") {
                let placed = self.run(place("craps.pass", 1));
                assert!(placed["ok"].is_object(), "{placed}");
            }
            let rolled = self.roll();
            if let Some(point) = rolled["state"]["game"]["point"].as_u64() {
                return point;
            }
        }
        unreachable!("no point in fifty rolls")
    }
}

#[test]
fn a_pass_line_rides_through_its_point_locked_with_its_odds() {
    let mut t = table(5);
    t.open();
    t.run(Command::SelectChip { value: 500 });
    let point = t.roll_to_a_point();
    let state = t.server.snapshot().clone();
    assert_eq!(state.book.get("craps.pass"), Some(&500), "{state:?}");
    assert!(state.locked.contains("craps.pass"), "{state:?}");
    let available = t.journal_available();
    assert_eq!(state.balance, available, "only a locked contract rides");

    // The contract cannot come down; clear keeps it; the table cannot be left.
    let refused = t.run(Command::Remove {
        target: "craps.pass".into(),
    });
    assert_eq!(refused["refused"]["rule"], "contract_locked", "{refused}");
    let leave = t.run(Command::OpenTable {
        game: "american-roulette".into(),
    });
    assert_eq!(leave["refused"]["rule"], "obligation", "{leave}");
    assert_eq!(
        leave["refused"]["reason"],
        format!("Pass Line working on {point} — roll until it resolves")
    );
    assert_eq!(leave["state"]["table"]["game"], GAME);

    // Odds behind it, then a place bet on 6 placed, pressed and taken down.
    let odds = t.run(place("craps.pass.odds", 1));
    assert!(odds["ok"].is_object(), "{odds}");
    assert_eq!(odds["state"]["book"]["craps.pass.odds"], 500);
    assert_eq!(odds["state"]["balance"], available - 500);
    let six = if point == 6 {
        "craps.win.8"
    } else {
        "craps.win.6"
    };
    t.run(Command::SelectChip { value: 100 });
    let placed = t.run(place(six, 6));
    assert_eq!(placed["state"]["book"][six], 600, "{placed}");
    let pressed = t.run(place(six, 6));
    assert_eq!(pressed["state"]["book"][six], 1_200, "{pressed}");
    let down = t.run(Command::Remove { target: six.into() });
    assert!(down["state"]["book"].get(six).is_none(), "{down}");
    assert_eq!(down["state"]["balance"], available - 500);
    // Clear keeps the locked contract; odds not yet admitted are a reservation and go.
    let cleared = t.run(Command::Clear);
    assert_eq!(
        cleared["state"]["book"],
        json!({"craps.pass": 500}),
        "{cleared}"
    );
    assert_eq!(cleared["state"]["locked"], json!(["craps.pass"]));
    assert_eq!(cleared["state"]["balance"], available);

    ride_to_resolution(&mut t);
    let leave = t.run(Command::OpenTable {
        game: "american-roulette".into(),
    });
    assert!(leave["ok"].is_object(), "allowed once it resolves: {leave}");
}

#[test]
fn a_roll_admitting_three_books_emits_three_accepted_and_names_each_settlement() {
    // The first come-out of each seed until one resolves every contract (a natural or
    // craps): the field's one-roll book and the Pass and Don't Pass contracts' books.
    for seed in 1..=60 {
        let mut t = table(seed);
        t.open();
        t.run(Command::SelectChip { value: 500 });
        for target in ["craps.pass", "craps.dont-pass", "craps.field"] {
            let placed = t.run(place(target, 1));
            assert!(placed["ok"].is_object(), "{placed}");
        }
        let rolled = t.roll();
        let accepted = events_of(&rolled, "accepted");
        assert_eq!(accepted.len(), 3, "{rolled}");
        let settled = events_of(&rolled, "settled");
        if !rolled["state"]["game"]["point"].is_null() {
            // A point: only the field settled, and it is named, as the intent has three
            // books; both contracts ride locked.
            assert_eq!(settled.len(), 1, "{rolled}");
            assert_eq!(settled[0]["book_id"], accepted[0]["book_id"]);
            assert_eq!(
                rolled["state"]["locked"],
                json!(["craps.dont-pass", "craps.pass"])
            );
            continue;
        }
        let mut named: Vec<&Value> = settled.iter().map(|s| &s["book_id"]).collect();
        let mut admitted: Vec<&Value> = accepted.iter().map(|a| &a["book_id"]).collect();
        named.sort_by_key(ToString::to_string);
        admitted.sort_by_key(ToString::to_string);
        assert_eq!(named, admitted, "a settled per book: {rolled}");
        let nets: i64 = settled.iter().filter_map(|s| s["net"].as_i64()).sum();
        assert_eq!(rolled["state"]["last_net"], nets);
        for s in &settled {
            let book = accepted
                .iter()
                .find(|a| a["book_id"] == s["book_id"])
                .unwrap_or_else(|| unreachable!("{s}"));
            assert_eq!(
                s["net"].as_i64(),
                Some(s["gross"].as_i64().unwrap_or(0) - book["stake"].as_i64().unwrap_or(0)),
                "each net against its own book: {rolled}"
            );
        }
        return;
    }
    unreachable!("no come-out resolved in sixty seeds");
}

#[test]
fn a_deposit_with_a_point_on_keeps_the_locked_stake_out_of_the_balance() {
    let mut t = table(5);
    t.open();
    t.run(Command::SelectChip { value: 500 });
    t.roll_to_a_point();
    t.run(Command::SelectChip { value: 100 });
    t.run(place("craps.win.6", 6));
    let before = t.journal_available();
    let deposited = t.run(Command::Deposit { amount: 2_000 });
    assert!(deposited["ok"].is_object(), "{deposited}");
    let after = t.journal_available();
    assert_eq!(after, before + 2_000);
    // The riding place bet is a reservation; the locked Pass already left the balance.
    assert_eq!(deposited["state"]["balance"], after - 600, "{deposited}");
    assert_eq!(deposited["state"]["locked"], json!(["craps.pass"]));
    // The table agrees: the next edit's balance is the same view.
    let more = t.run(place("craps.win.6", 6));
    assert_eq!(more["state"]["balance"], after - 1_200, "{more}");
    let withdrawn = t.run(Command::Withdraw {
        amount: after - 1_200,
    });
    assert!(
        withdrawn["ok"].is_object(),
        "free is the balance less the reservations: {withdrawn}"
    );
}

#[test]
fn double_and_clear_skip_the_locked_contract() {
    let mut t = table(5);
    t.open();
    t.run(Command::SelectChip { value: 500 });
    t.roll_to_a_point();
    t.run(Command::SelectChip { value: 100 });
    t.run(place("craps.field", 1));
    let doubled = t.run(Command::Double);
    assert_eq!(
        doubled["state"]["book"],
        json!({"craps.pass": 500, "craps.field": 200}),
        "{doubled}"
    );
    let cleared = t.run(Command::Clear);
    assert_eq!(
        cleared["state"]["book"],
        json!({"craps.pass": 500}),
        "{cleared}"
    );
    // With only the contract left, clear still keeps it (the rule crate's clear_keeping).
    let twice = t.run(Command::Clear);
    assert_eq!(
        twice["state"]["book"],
        json!({"craps.pass": 500}),
        "{twice}"
    );
    assert_eq!(twice["state"]["locked"], json!(["craps.pass"]));
}

/// With a Pass Line locked on its point: odds again (admitted by the next roll as their own
/// book and locked), and a one-roll field bet every roll until the point resolves; the
/// resolving roll settles the field, the odds and the Pass, each under its own book.
fn ride_to_resolution(t: &mut Table) {
    // Odds again; the next roll admits them as their own book and locks them.
    t.run(Command::SelectChip { value: 500 });
    t.run(place("craps.pass.odds", 1));
    let mut contract_books: Vec<Value> = Vec::new();
    let mut resolved = None;
    for _ in 0..60 {
        // A one-roll bet every roll: it settles on the roll it rides.
        t.run(Command::SelectChip { value: 100 });
        let field = t.run(place("craps.field", 1));
        assert!(field["ok"].is_object(), "{field}");
        let rolled = t.roll();
        let accepted = events_of(&rolled, "accepted");
        let settled = events_of(&rolled, "settled");
        let field_book = accepted[0]["book_id"].clone();
        if contract_books.is_empty() {
            // The first roll admits the field's one-roll book and the odds' book.
            assert_eq!(accepted.len(), 2, "{rolled}");
            contract_books.push(accepted[1]["book_id"].clone());
        } else {
            assert_eq!(accepted.len(), 1, "{rolled}");
        }
        // `settled.book_id` is absent exactly when the intent has one book.
        let single =
            accepted.len() == 1 && settled.len() == 1 && settled[0].get("book_id").is_none();
        assert!(
            single || settled.iter().any(|s| s["book_id"] == field_book),
            "the field settles on its roll: {rolled}"
        );
        if !single {
            assert!(settled.iter().all(|s| s["book_id"].is_string()), "{rolled}");
        }
        let nets: i64 = settled.iter().filter_map(|s| s["net"].as_i64()).sum();
        assert_eq!(rolled["state"]["last_net"], nets, "{rolled}");
        let carried = events_of(&rolled, "book_changed");
        if rolled["state"]["game"]["point"].is_null() {
            resolved = Some(
                settled
                    .iter()
                    .map(|s| s["book_id"].clone())
                    .collect::<Vec<_>>(),
            );
            assert!(carried.is_empty(), "nothing rides: {rolled}");
            assert_eq!(rolled["state"]["book"], json!({}));
            assert!(rolled["state"].get("locked").is_none());
            break;
        }
        assert_eq!(carried.len(), 1, "{rolled}");
        assert_eq!(carried[0]["command"], "carry");
        assert_eq!(
            carried[0]["locked"],
            json!(["craps.pass", "craps.pass.odds"]),
            "{rolled}"
        );
        assert_eq!(rolled["state"]["balance"], t.journal_available());
    }
    let resolved = resolved.unwrap_or_else(|| unreachable!("the point never resolved"));
    // The field, the odds and the Pass from the come-out: three books, each named.
    assert_eq!(resolved.len(), 3, "{resolved:?}");
    for book in &contract_books {
        assert!(resolved.contains(book), "{resolved:?}");
    }
}

#[test]
fn a_roll_whose_every_book_is_refused_draws_nothing_and_reopens_bets() {
    let mut t = table(5);
    t.open();
    // 500.00 on a 30:1 proposition: more than the house's capacity admits at genesis.
    t.run(Command::SelectChip { value: 50_000 });
    let placed = t.run(place("craps.two", 1));
    assert_eq!(placed["state"]["book"]["craps.two"], 50_000, "{placed}");
    let before = t.journal_available();
    let refused = t.run(Command::Commit { quote_id: None });
    assert!(refused["refused"].is_object(), "{refused}");
    assert_eq!(
        kinds(&refused),
        ["committed", "book_changed", "game_state", "refused"],
        "{refused}"
    );
    let rule = refused["refused"]["rule"].as_str().unwrap_or_default();
    assert!(rule.starts_with('A'), "an admission rule: {refused}");
    assert_eq!(refused["events"][1]["command"], "carry");
    assert!(events_of(&refused, "outcome_determined").is_empty());
    assert_eq!(refused["state"]["phase"], "open");
    // A fresh bet stays on the layout as a reservation; nothing moved.
    assert_eq!(refused["state"]["book"], json!({"craps.two": 50_000}));
    assert_eq!(t.journal_available(), before);
    let again = t.run(place("craps.two", 1));
    assert!(
        again["refused"].is_object() || again["ok"].is_object(),
        "bets are open: {again}"
    );
    assert_ne!(again["refused"]["rule"], "bets_closed", "{again}");
}

#[test]
fn stopped_riding_hard_eight_refreshes_game_state_without_drawing() {
    let mut t = table(5);
    t.open();
    let mut rolled = Value::Null;
    for _ in 0..50 {
        t.run(place("craps.hardway.8", 1));
        rolled = t.roll();
        if rolled["state"]["book"]["craps.hardway.8"] == 50 {
            break;
        }
    }
    assert_eq!(rolled["state"]["book"]["craps.hardway.8"], 50, "{rolled}");
    let history = rolled["state"]["game"]["history"].clone();
    let last_roll = rolled["state"]["game"]["last_roll"].clone();
    let rolls = rolled["state"]["game"]["rolls"].clone();
    // Replenish the small setup losses so the exact 1000.00 press is affordable.
    t.run(Command::Deposit { amount: 100 });
    let available = t.journal_available();
    t.run(Command::SelectChip { value: 50_000 });
    t.run(place("craps.hardway.8", 1));
    t.run(Command::SelectChip { value: 500 });
    t.run(place("craps.hardway.8", 99));
    t.run(Command::SelectChip { value: 50 });
    let pressed = t.run(place("craps.hardway.8", 9));
    assert_eq!(
        pressed["state"]["book"]["craps.hardway.8"], 100_000,
        "{pressed}"
    );
    let stopped = t.run(Command::Commit { quote_id: None });
    assert_eq!(stopped["refused"]["rule"], "A1", "{stopped}");
    assert_eq!(stopped["state"]["book"], json!({}), "{stopped}");
    assert_eq!(
        stopped["state"]["balance"], available,
        "principal is returned"
    );
    assert_eq!(stopped["state"]["total_bet"], 0);
    assert_eq!(stopped["state"]["phase"], "open");
    assert_eq!(stopped["state"]["game"]["history"], history);
    assert_eq!(stopped["state"]["game"]["last_roll"], last_roll);
    assert_eq!(stopped["state"]["game"]["rolls"], rolls);
    let numbers = stopped["state"]["game"]["numbers"]
        .as_object()
        .unwrap_or_else(|| unreachable!("numbers: {stopped}"));
    assert!(
        numbers.values().all(|net| net == 0),
        "stale exposure: {numbers:?}"
    );
    assert_eq!(events_of(&stopped, "game_state").len(), 1, "{stopped}");
    assert!(events_of(&stopped, "outcome_determined").is_empty());
}
