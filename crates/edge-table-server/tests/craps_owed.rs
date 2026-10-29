//! Craps' owed payouts (craps CR-19; Codex reviews e3e1f1c4 (2), 8584d308 (2) and 0e4f4851 (3)).
//!
//! When the economy cannot settle a drawn book (`Economy::settle` fails), the Rust seat keeps
//! its gross as a payable. Two things must then hold at the Table Server:
//!
//! 1. the owed payout holds the table: its obligation names it and `open_table` is refused
//!    until it settles (otherwise the module, and the payable with it, is dropped), and the
//!    player can retry it with nothing on the layout: the game state's `owed` lets the
//!    browser's ROLL send that commit, as MCP's does;
//! 2. the retry that pays it is published: one public `settled` naming its book and a
//!    `credited`, so the served balance equals the economy's and the canonical journal shows
//!    the retried settlement once.
//!
//! The fault is the economy's own clock, as in another slot's recovery test: once armed and once the
//! durable journal holds a new Craps acceptance, economic time falls back three days, so the
//! settlement that follows the roll's acceptance fails inside the same `Seat::roll`.
use craps_terminal::economy::{
    clock::{Clock, ScriptedClock, UnixTime},
    journal::events::{EconomicEvent, Envelope},
    owner::Economy,
    quote::{policy::PolicyVersion, types::GameId},
    units::{AtomicPerChip, Cents},
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    care::LimitKind,
    game::GameRegistry,
    protocol::{PublicEvent, Snapshot},
    server::{Command, Identity, TableServer},
    transcript::canonical_journal,
};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
};

const NOW: i64 = 1_792_000_000;
const GAME: &str = "craps";
const DONATION: i64 = 1_000_000_000;

/// Economic time that falls back three days once armed and once the durable journal holds a
/// Craps acceptance journaled after arming.
#[derive(Clone)]
struct AfterAccepted {
    path: PathBuf,
    armed: Arc<AtomicBool>,
    /// The journal's line count when armed.
    mark: Arc<AtomicUsize>,
}

impl AfterAccepted {
    fn lines(&self) -> Vec<String> {
        std::fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Clock for AfterAccepted {
    fn now(&self) -> UnixTime {
        let fallen = self.armed.load(Ordering::SeqCst)
            && self
                .lines()
                .iter()
                .skip(self.mark.load(Ordering::SeqCst).max(1))
                .filter_map(|line| serde_json::from_str::<Envelope>(line).ok())
                .any(|row| {
                    matches!(row.event, EconomicEvent::Accepted(accepted)
                        if accepted.table == GameId::Craps)
                });
        UnixTime(if fallen { NOW - 3 * 86_400 } else { NOW })
    }
}

fn journal_path(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let dir = folder.join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| unreachable!("journal dir: {e}"));
    dir.join("journal.jsonl")
}

struct Table {
    server: TableServer,
    journal: JournalHandle,
    clock: AfterAccepted,
    /// The Table Server's own clock (session time, reality checks).
    time: ScriptedClock,
}

fn table(name: &str, seed: u8) -> Table {
    let clock = AfterAccepted {
        path: journal_path(name),
        armed: Arc::new(AtomicBool::new(false)),
        mark: Arc::new(AtomicUsize::new(0)),
    };
    let economy = Economy::open_under(
        &clock.path,
        PolicyVersion::COREMINE,
        AtomicPerChip::CENTS,
        clock.clone(),
    )
    .unwrap_or_else(|e| unreachable!("durable economy: {e}"));
    let ledger = LocalLedger::on_economy(economy, [seed; 32])
        .with_house_donation(Cents(DONATION))
        .unwrap_or_else(|e| unreachable!("donation: {e}"));
    let journal = ledger.journal_handle();
    let time = ScriptedClock::at(UnixTime(NOW));
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(time.clone()),
    );
    Table {
        server,
        journal,
        clock,
        time,
    }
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

    fn arm(&self) {
        self.clock
            .mark
            .store(self.clock.lines().len(), Ordering::SeqCst);
        self.clock.armed.store(true, Ordering::SeqCst);
    }

    fn disarm(&self) {
        self.clock.armed.store(false, Ordering::SeqCst);
    }

    fn settled_rows(&self) -> Vec<u64> {
        self.journal
            .envelopes()
            .iter()
            .filter_map(|row| match &row.event {
                EconomicEvent::Settled(settled) => Some(settled.book.0),
                _ => None,
            })
            .collect()
    }

    fn accepted_rows(&self) -> Vec<u64> {
        self.journal
            .envelopes()
            .iter()
            .filter_map(|row| match &row.event {
                EconomicEvent::Accepted(accepted) => Some(accepted.book.0),
                _ => None,
            })
            .collect()
    }

    /// The player's available balance as the economy holds it.
    fn economy_available(&mut self) -> i64 {
        let reply = self.run(Command::Account);
        reply["ok"]["account"]["available"]
            .as_i64()
            .unwrap_or_else(|| unreachable!("account: {reply}"))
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

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == kind)
        .collect()
}

fn place(target: &str, chips: u32) -> Command {
    Command::Place {
        target: target.into(),
        chips,
    }
}

/// A seed whose first roll wins a Field bet, found by rolling it on a healthy table.
fn field_winning_seed(name: &str) -> u8 {
    (1..=64)
        .find(|seed| {
            let mut t = table(&format!("{name}-probe-{seed}"), *seed);
            t.run(Command::OpenTable { game: GAME.into() });
            t.run(Command::SelectChip { value: 500 });
            t.run(place("craps.field", 1));
            let rolled = t.run(Command::Commit { quote_id: None });
            events_of(&rolled, "settled")
                .first()
                .and_then(|s| s["gross"].as_i64())
                .is_some_and(|gross| gross > 500)
        })
        .unwrap_or_else(|| unreachable!("no Field win in 64 seeds"))
}

/// A table whose winning Field roll was drawn but could not be settled.
fn owed_field(name: &str) -> (Table, u64) {
    let seed = field_winning_seed(name);
    let mut t = table(name, seed);
    let opened = t.run(Command::OpenTable { game: GAME.into() });
    assert!(opened["ok"].is_object(), "{opened}");
    t.run(Command::SelectChip { value: 500 });
    t.run(place("craps.field", 1));
    t.arm();
    let rolled = t.run(Command::Commit { quote_id: None });
    assert!(rolled["ok"].is_object(), "the roll is drawn: {rolled}");
    assert!(events_of(&rolled, "settled").is_empty(), "{rolled}");
    let book = *t
        .accepted_rows()
        .last()
        .unwrap_or_else(|| unreachable!("the Field book was accepted"));
    assert!(!t.settled_rows().contains(&book), "its settlement failed");
    (t, book)
}

#[test]
fn an_owed_payout_holds_the_table_until_its_retry_settles() {
    let (mut t, _) = owed_field("craps-owed-holds");
    let state = t.run(Command::State);
    let obligation = state["state"]["game"]["obligation"]
        .as_str()
        .unwrap_or_default();
    assert!(
        obligation.starts_with("Payout owed on Field"),
        "the obligation names the owed payout: {}",
        state["state"]["game"]
    );
    // The browser reads `owed` to let ROLL commit an empty layout, and the copy names that
    // action (review round 1: the shell refused an empty book locally).
    assert!(
        obligation.ends_with("press Roll to collect it"),
        "the obligation names the action that retries it: {obligation}"
    );
    assert_eq!(
        state["state"]["game"]["owed"], true,
        "{}",
        state["state"]["game"]
    );
    let left = t.run(Command::OpenTable {
        game: "american-roulette".into(),
    });
    assert_eq!(left["refused"]["rule"], "obligation", "{left}");
    assert!(
        left["refused"]["reason"]
            .as_str()
            .is_some_and(|reason| reason.starts_with("Payout owed on Field")),
        "{left}"
    );

    // While the economy still cannot settle it, the retry is refused and the table holds.
    let retry = t.run(Command::Commit { quote_id: None });
    assert_eq!(retry["refused"]["rule"], "payable_owed", "{retry}");
    let still = t.run(Command::OpenTable {
        game: "american-roulette".into(),
    });
    assert_eq!(still["refused"]["rule"], "obligation", "{still}");

    // Once it can, a retry with nothing on the layout settles it and the table may be left.
    t.disarm();
    let settled = t.run(Command::Commit { quote_id: None });
    assert!(settled["ok"].is_object(), "{settled}");
    assert_eq!(
        t.server
            .snapshot()
            .game
            .as_ref()
            .map(|g| g["obligation"].clone()),
        Some(Value::Null)
    );
    assert_eq!(
        t.server.snapshot().game.as_ref().map(|g| g["owed"].clone()),
        Some(Value::Bool(false))
    );
    let left = t.run(Command::OpenTable {
        game: "american-roulette".into(),
    });
    assert!(left["ok"].is_object(), "{left}");
}

/// The canonical journal's `settled` events, each with its renumbered book.
fn canonical_settlements(t: &Table) -> Vec<Value> {
    canonical_journal(t.server.transcript())
        .iter()
        .flat_map(|entry| entry["events"].as_array().cloned().unwrap_or_default())
        .filter(|event| event["kind"] == "settled")
        .collect()
}

#[test]
fn a_retried_settlement_is_published_once_with_its_book_and_a_credit() {
    let (mut t, book) = owed_field("craps-owed-published");
    let accepted: Vec<Value> = t
        .server
        .transcript()
        .iter()
        .flat_map(|record| record.events.iter())
        .filter_map(|event| serde_json::to_value(event).ok())
        .filter(|event| event["kind"] == "accepted")
        .collect();
    let field = accepted
        .iter()
        .find(|event| event["book_id"] == book.to_string())
        .cloned()
        .unwrap_or_else(|| unreachable!("the Field book's acceptance: {accepted:?}"));
    let charged =
        field["stake"].as_i64().unwrap_or_default() + field["fees"].as_i64().unwrap_or_default();
    assert!(canonical_settlements(&t).is_empty(), "nothing settled yet");

    t.disarm();
    let retried = t.run(Command::Commit { quote_id: None });
    assert!(retried["ok"].is_object(), "{retried}");
    assert_eq!(
        t.settled_rows(),
        [book],
        "the economy settled the owed book once"
    );

    let settled = events_of(&retried, "settled");
    assert_eq!(settled.len(), 1, "{:?}", kinds(&retried));
    assert_eq!(settled[0]["book_id"], book.to_string(), "it names its book");
    let gross = settled[0]["gross"].as_i64().unwrap_or_default();
    assert!(gross > 500, "the Field win's gross: {}", settled[0]);
    assert_eq!(settled[0]["net"], gross - charged);
    let credited = events_of(&retried, "credited");
    assert_eq!(credited.len(), 1, "{:?}", kinds(&retried));
    let available = t.economy_available();
    assert_eq!(credited[0]["balance"], available);
    assert_eq!(
        t.server.snapshot().balance,
        available,
        "served equals the economy"
    );
    assert!(
        events_of(&retried, "outcome_determined").is_empty(),
        "no roll drawn"
    );

    // The canonical journal shows the retried settlement once, under the Field book's number.
    let canonical = canonical_settlements(&t);
    assert_eq!(canonical.len(), 1, "{canonical:?}");
    let replies: Vec<Value> = canonical_journal(t.server.transcript());
    let field_number = replies
        .iter()
        .flat_map(|entry| entry["events"].as_array().cloned().unwrap_or_default())
        .find(|event| event["kind"] == "accepted")
        .map(|event| event["book_id"].clone());
    assert_eq!(Some(canonical[0]["book_id"].clone()), field_number);

    // A later roll does not publish it again.
    t.run(place("craps.field", 1));
    let next = t.run(Command::Commit { quote_id: None });
    assert!(next["ok"].is_object(), "{next}");
    assert!(
        events_of(&next, "settled")
            .iter()
            .all(|event| event["book_id"] != book.to_string()),
        "{next}"
    );
    let available = t.economy_available();
    assert_eq!(t.server.snapshot().balance, available);
}

// CR-29 (codex-6909acd8 blocking 1 and non-blocking 1): duty of care refuses new exposure,
// never the collection of a payout the house already owes; and a recovery is not a round.

/// The voluntary limit each recovery test holds while the payout is owed.
#[derive(Clone, Copy, Debug)]
enum Held {
    SelfExclusion,
    SessionExpired,
    RealityCheckDue,
}

impl Held {
    /// Sets the limit, and lets the server's clock reach it.
    fn hold(self, t: &mut Table) {
        let (limit, value, wait) = match self {
            Self::SelfExclusion => (LimitKind::SelfExclusionDays, 1, 0),
            Self::SessionExpired => (LimitKind::SessionMinutes, 10, 10 * 60),
            Self::RealityCheckDue => (LimitKind::RealityCheckMinutes, 30, 30 * 60),
        };
        let set = t.run(Command::SetLimit {
            limit,
            value: Some(value),
        });
        assert!(set["ok"]["limits"].is_object(), "{self:?}: {set}");
        t.time.advance(wait);
    }

    fn rule(self) -> &'static str {
        match self {
            Self::RealityCheckDue => "reality_check",
            Self::SelfExclusion | Self::SessionExpired => "limit_reached",
        }
    }
}

/// A commit refused by duty of care, with nothing written: only the refusal is published (no
/// commitment, settlement or credit), no journal row, the owed payout (if any) still owed.
fn assert_refused_untouched(t: &mut Table, held: Held, why: &str) {
    let accepted = t.accepted_rows();
    let settled = t.settled_rows();
    let balance = t.server.snapshot().balance;
    let refused = t.run(Command::Commit { quote_id: None });
    assert_eq!(
        refused["refused"]["rule"],
        held.rule(),
        "{held:?} {why}: {refused}"
    );
    assert_eq!(kinds(&refused), ["refused"], "{held:?} {why}: {refused}");
    assert_eq!(
        t.accepted_rows(),
        accepted,
        "{held:?} {why}: no new acceptance"
    );
    assert_eq!(t.settled_rows(), settled, "{held:?} {why}: no settlement");
    assert_eq!(t.server.snapshot().balance, balance, "{held:?} {why}");
}

fn recovers_under(held: Held) {
    let (mut t, book) = owed_field(&format!("craps-owed-care-{held:?}"));
    t.disarm();
    held.hold(&mut t);

    // A new wager under the limit is new exposure: refused, nothing written, nothing paid.
    t.run(place("craps.field", 1));
    assert_refused_untouched(&mut t, held, "a new wager while owed");
    let cleared = t.run(Command::Clear);
    assert_eq!(cleared["state"]["book"], serde_json::json!({}), "{cleared}");

    // The empty-layout retry only collects: it is admitted under the limit.
    let accepted = t.accepted_rows();
    let retried = t.run(Command::Commit { quote_id: None });
    assert!(
        retried["ok"].is_object(),
        "{held:?}: recovery is admitted: {retried}"
    );
    assert_eq!(
        t.settled_rows(),
        [book],
        "{held:?}: paid once in the journal"
    );
    assert_eq!(
        t.accepted_rows(),
        accepted,
        "{held:?}: no new acceptance row"
    );
    assert!(
        events_of(&retried, "accepted").is_empty(),
        "{held:?}: {retried}"
    );
    assert!(
        events_of(&retried, "outcome_determined").is_empty(),
        "{held:?}: no draw"
    );
    let settled = events_of(&retried, "settled");
    assert_eq!(settled.len(), 1, "{held:?}: {:?}", kinds(&retried));
    assert_eq!(settled[0]["book_id"], book.to_string());
    assert_eq!(events_of(&retried, "credited").len(), 1, "{held:?}");
    let available = t.economy_available();
    assert_eq!(
        t.server.snapshot().balance,
        available,
        "{held:?}: served equals the economy"
    );
    assert_eq!(
        t.server.snapshot().game.as_ref().map(|g| g["owed"].clone()),
        Some(Value::Bool(false)),
        "{held:?}"
    );
    assert_eq!(
        t.server
            .snapshot()
            .game
            .as_ref()
            .map(|g| g["obligation"].clone()),
        Some(Value::Null),
        "{held:?}: the obligation is cleared (codex-f40f9af2 #1)"
    );

    // Paid once: a second empty commit is not recovery, and is refused like any other.
    assert_refused_untouched(&mut t, held, "an empty layout once paid");
    assert_eq!(t.settled_rows(), [book], "{held:?}: still paid once");

    // A new wager under the same limit is still refused, with nothing written.
    t.run(place("craps.field", 1));
    assert_refused_untouched(&mut t, held, "a new wager once paid");

    // Nothing is owed any more: the table may be left (codex-f40f9af2 #1).
    t.run(Command::Clear);
    let left = t.run(Command::OpenTable {
        game: "american-roulette".into(),
    });
    assert!(
        left["ok"].is_object(),
        "{held:?}: leaving is allowed: {left}"
    );
}

#[test]
fn an_owed_payout_is_collected_under_self_exclusion() {
    recovers_under(Held::SelfExclusion);
}

#[test]
fn an_owed_payout_is_collected_after_the_session_limit_expires() {
    recovers_under(Held::SessionExpired);
}

#[test]
fn an_owed_payout_is_collected_while_a_reality_check_waits() {
    recovers_under(Held::RealityCheckDue);
}

fn session(reply: &Value) -> Value {
    reply["math"]["session"].clone()
}

#[test]
fn a_recovered_payout_is_not_another_round() {
    let (mut t, _) = owed_field("craps-owed-rounds");
    let rolled = t.run(Command::State);
    let before = session(&rolled);
    assert_eq!(before["rounds"], 1, "the owed roll is one round: {before}");

    t.disarm();
    let retried = t.run(Command::Commit { quote_id: None });
    assert!(retried["ok"].is_object(), "{retried}");
    let after = session(&retried);
    assert_eq!(after["rounds"], 1, "the recovery is no round: {after}");
    assert_eq!(
        after["expected_cost"], before["expected_cost"],
        "no new cost"
    );
    assert!(
        after.get("rounds_per_hour").is_none(),
        "one round sets no pace: {after}"
    );

    // A normal roll still counts one.
    t.run(place("craps.field", 1));
    let next = t.run(Command::Commit { quote_id: None });
    assert!(next["ok"].is_object(), "{next}");
    assert_eq!(session(&next)["rounds"], 2, "{}", session(&next));
}
