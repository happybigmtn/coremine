//! Duty of care at the Craps table (CR-29; Codex review codex-9f4accb9 #1).
//!
//! A Pass line is a contract: once its point is set it is locked on the felt, cannot be taken
//! down, and the table cannot be left while it rides. When a voluntary limit is reached while
//! one is locked (here a Field loss reaching the loss limit), refusing every roll would strand
//! the funded contract for good. So a roll that adds no exposure beyond what the ledger already
//! holds (no new book, no new odds, no increased stake) passes the gate and plays the contract
//! out; any new or increased stake is still refused with the same `limit_reached` and nothing
//! written.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::events::EconomicEvent,
    units::Cents,
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    care::LimitKind,
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const NOW: i64 = 1_792_000_000;
const GAME: &str = "craps";
const CHIP: i64 = 500;

struct Table {
    server: TableServer,
    journal: JournalHandle,
}

fn table(seed: u8) -> Table {
    let ledger = LocalLedger::development(ScriptedClock::at(UnixTime(NOW)), [seed; 32])
        .and_then(|ledger| ledger.with_house_donation(Cents(1_000_000_000)))
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(ScriptedClock::at(UnixTime(NOW))),
    );
    let opened = server
        .execute("test", Command::OpenTable { game: GAME.into() })
        .to_json();
    assert!(opened["ok"].is_object(), "{opened}");
    server.execute("test", Command::SelectChip { value: CHIP });
    Table { server, journal }
}

impl Table {
    fn run(&mut self, command: Command) -> Value {
        self.server.execute("test", command).to_json()
    }

    fn place(&mut self, target: &str) -> Value {
        self.run(Command::Place {
            target: target.into(),
            chips: 1,
        })
    }

    fn roll(&mut self) -> Value {
        self.run(Command::Commit { quote_id: None })
    }

    fn point(&self) -> Value {
        self.server
            .snapshot()
            .game
            .as_ref()
            .map_or(Value::Null, |game| game["point"].clone())
    }

    fn rows(&self) -> usize {
        self.journal.envelopes().len()
    }

    fn accepted_rows(&self) -> usize {
        self.journal
            .envelopes()
            .iter()
            .filter(|row| matches!(row.event, EconomicEvent::Accepted(_)))
            .count()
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

fn field_net(reply: &Value) -> Option<i64> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == "settled")
        .map(|e| e["net"].as_i64().unwrap_or_default())
        .reduce(|a, b| a + b)
}

/// Pass 5.00 rolled to point 6, then a Field 5.00 roll that loses while the point stands.
fn pass_on_six_then_field_loss(t: &mut Table) -> Option<Value> {
    t.place("craps.pass");
    let come_out = t.roll();
    if !come_out["ok"].is_object() || t.point() != json!(6) {
        return None;
    }
    t.run(Command::SetLimit {
        limit: LimitKind::Loss,
        value: Some(u64::try_from(CHIP).unwrap_or_default()),
    });
    t.place("craps.field");
    let field = t.roll();
    (field["ok"].is_object() && t.point() == json!(6) && field_net(&field)? <= -CHIP)
        .then_some(field)
}

/// A seed whose come-out sets point 6 and whose next roll loses the Field but not the Pass.
fn seed() -> u8 {
    (1..=255)
        .find(|seed| pass_on_six_then_field_loss(&mut table(*seed)).is_some())
        .unwrap_or_else(|| unreachable!("no point-6 Field loss in 255 seeds"))
}

/// Refused by the loss limit, with only the refusal published and no journal row written.
fn assert_refused_untouched(t: &mut Table, why: &str) {
    let rows = t.rows();
    let book = t.server.snapshot().book.clone();
    let balance = t.server.snapshot().balance;
    let refused = t.roll();
    assert_eq!(
        refused["refused"]["rule"], "limit_reached",
        "{why}: {refused}"
    );
    assert_eq!(kinds(&refused), ["refused"], "{why}: {refused}");
    assert_eq!(t.rows(), rows, "{why}: nothing journaled");
    assert_eq!(t.server.snapshot().book, book, "{why}: the layout stays");
    assert_eq!(t.server.snapshot().balance, balance, "{why}");
}

#[test]
fn a_locked_pass_rolls_out_under_a_reached_loss_limit_and_new_stake_is_refused() {
    let mut t = table(seed());
    pass_on_six_then_field_loss(&mut t).unwrap_or_else(|| unreachable!("the probed seed replays"));
    let limits = t.run(Command::Limits);
    assert!(
        limits["ok"]["limits"]["session"]["net"]
            .as_i64()
            .is_some_and(|net| net <= -CHIP),
        "the loss limit is reached: {limits}"
    );
    assert_eq!(
        t.server.snapshot().book,
        [("craps.pass".to_owned(), CHIP)].into_iter().collect(),
        "only the locked Pass rides"
    );

    // A new Field bet is new exposure: refused, nothing written.
    t.place("craps.field");
    assert_refused_untouched(&mut t, "a new Field bet");
    t.run(Command::Undo);
    // Odds on the locked Pass are a new book: refused, nothing written.
    let odds = t.place("craps.pass.odds");
    assert!(odds["ok"].is_object(), "odds may be placed: {odds}");
    assert_refused_untouched(&mut t, "odds on the locked Pass");
    t.run(Command::Undo);
    assert_eq!(
        t.server.snapshot().book,
        [("craps.pass".to_owned(), CHIP)].into_iter().collect()
    );

    // Only the locked Pass: each roll is admitted and draws, with no new acceptance, until
    // the contract resolves.
    let accepted = t.accepted_rows();
    let mut rolls = 0;
    while t.point() == json!(6) {
        let rolled = t.roll();
        assert!(rolled["ok"].is_object(), "the locked Pass rolls: {rolled}");
        assert!(
            kinds(&rolled).contains(&"outcome_determined".to_owned()),
            "{rolled}"
        );
        assert!(!kinds(&rolled).contains(&"accepted".to_owned()), "{rolled}");
        assert_eq!(t.accepted_rows(), accepted, "no new book");
        rolls += 1;
        assert!(rolls < 100, "the Pass never resolved");
    }
    assert_eq!(t.point(), Value::Null, "the contract resolved");
    assert!(
        t.server.snapshot().book.is_empty(),
        "the resolved Pass left the felt: {:?}",
        t.server.snapshot().book
    );

    // Nothing at stake any more. While the realized net stays at the loss limit (a
    // seven-out), a new bet is refused with nothing written; a Pass that won lifted the net
    // above it, so the limit no longer holds and a new bet plays.
    let net = t.run(Command::Limits)["ok"]["limits"]["session"]["net"]
        .as_i64()
        .unwrap_or_default();
    t.place("craps.pass");
    if net <= -CHIP {
        assert_refused_untouched(&mut t, "a new Pass once resolved");
    } else {
        let next = t.roll();
        assert!(next["ok"].is_object(), "above the limit again: {next}");
    }
}

/// A seed whose come-out sets point 6, whose next roll loses the Field (reaching the loss
/// limit) and whose locked Pass then sevens out. The review's seeds 4, 11 and 15 do not set
/// point 6 at this fixture's ledger; 117 is the first of 1..=255 that sevens out here.
const SEVEN_OUT_SEED: u8 = 117;

#[test]
fn after_a_seven_out_under_the_loss_limit_every_new_bet_is_refused_writing_nothing() {
    let mut t = table(SEVEN_OUT_SEED);
    pass_on_six_then_field_loss(&mut t)
        .unwrap_or_else(|| unreachable!("seed {SEVEN_OUT_SEED}: point 6, then a Field loss"));
    let mut rolls = 0;
    let mut last = Value::Null;
    while t.point() == json!(6) {
        last = t.roll();
        assert!(last["ok"].is_object(), "the locked Pass rolls: {last}");
        rolls += 1;
        assert!(rolls < 100, "the Pass never resolved");
    }
    let total = last["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e["kind"] == "outcome_determined")
        .map(|e| e["outcome"].clone())
        .unwrap_or_default();
    let net = t.run(Command::Limits)["ok"]["limits"]["session"]["net"]
        .as_i64()
        .unwrap_or_default();
    assert!(
        net <= -2 * CHIP,
        "the Pass sevened out ({total}): the Field and the Pass are lost, net {net}"
    );
    assert!(t.server.snapshot().book.is_empty(), "the felt is clear");

    // Nothing at stake: an empty commit, and each new bet, is refused with nothing written.
    assert_refused_untouched(&mut t, "an empty layout");
    for target in ["craps.pass", "craps.field", "craps.win.6"] {
        let placed = t.place(target);
        assert!(placed["ok"].is_object(), "{target} may be placed: {placed}");
        assert_refused_untouched(&mut t, target);
        t.run(Command::Undo);
        assert!(t.server.snapshot().book.is_empty(), "{target} taken back");
    }
}
