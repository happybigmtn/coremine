//! DT-02: receipt recovery and admission refusals through the public command seam.
//! Direct wallet calls below only arrange pre-existing ledger rights or a competing
//! continuation; every behavior under test is exercised through `TableServer`.
use craps_terminal::{
    dragon_tiger::{
        economy,
        rules::{Bet, Table},
    },
    economy::{
        adapter::{NativeRecovery, Play, Wallet},
        clock::{Clock, UnixTime},
        journal::events::EconomicEvent,
        units::Cents,
    },
};
use edge_table_server::{
    backend::{
        local::{JournalHandle, LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    cards::CardFamily,
    game::{GameRegistry, OpenContext},
    protocol::{PublicEvent, Snapshot, Unit},
    seat::{table_seed, TableSeat},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
};

const GAME: &str = "dragon-tiger";
const NOW: i64 = 1_792_000_000;
const SEED: [u8; 32] = [0x2d; 32];

/// A fallback after a configurable number of reads, to interrupt financial settlement.
#[derive(Clone)]
struct Trip {
    armed: Arc<AtomicBool>,
    reads: Arc<AtomicUsize>,
    after: Arc<AtomicUsize>,
}
impl Trip {
    fn new() -> Self {
        Self {
            armed: Arc::new(AtomicBool::new(false)),
            reads: Arc::new(AtomicUsize::new(0)),
            after: Arc::new(AtomicUsize::new(0)),
        }
    }
    fn arm(&self, after: usize) {
        self.reads.store(0, Ordering::SeqCst);
        self.after.store(after, Ordering::SeqCst);
        self.armed.store(true, Ordering::SeqCst);
    }
    fn disarm(&self) {
        self.armed.store(false, Ordering::SeqCst);
    }
}
impl Clock for Trip {
    fn now(&self) -> UnixTime {
        if self.armed.load(Ordering::SeqCst)
            && self.reads.fetch_add(1, Ordering::SeqCst) >= self.after.load(Ordering::SeqCst)
        {
            UnixTime(NOW - 3 * 86_400)
        } else {
            UnixTime(NOW)
        }
    }
}

struct Fixture {
    server: TableServer,
    journal: JournalHandle,
    wallet: Wallet,
    clock: Trip,
    spare_seat: Option<TableSeat>,
}
fn fixture() -> Fixture {
    let clock = Trip::new();
    let ledger = LocalLedger::development(clock.clone(), SEED)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let wallet = ledger
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("local seat"))
        .wallet()
        .clone();
    let spare_seat = ledger.seat(DEVELOPMENT);
    let journal = ledger.journal_handle();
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
    Fixture {
        server,
        journal,
        wallet,
        clock,
        spare_seat,
    }
}
fn run(t: &mut Fixture, command: Command) -> Value {
    let reply = t.server.execute("recovery", command).to_json();
    let all = t
        .server
        .execute("fold", Command::Events { since: Some(0) })
        .to_json();
    let events: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
        .unwrap_or_else(|e| unreachable!("events: {e}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        serde_json::to_value(t.server.snapshot()).unwrap_or_default(),
        "fold equals served after {reply}"
    );
    reply
}
fn open(t: &mut Fixture) -> Value {
    run(t, Command::OpenTable { game: GAME.into() })
}
fn place(t: &mut Fixture) -> Value {
    run(
        t,
        Command::Place {
            target: "dragon".into(),
            chips: 2,
        },
    )
}
fn commit(t: &mut Fixture) -> Value {
    run(t, Command::Commit { quote_id: None })
}
fn kinds(reply: &Value) -> Vec<&str> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default())
        .collect()
}
fn event<'a>(reply: &'a Value, kind: &str) -> &'a Value {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e["kind"] == kind)
        .unwrap_or_else(|| unreachable!("missing {kind}: {reply}"))
}
fn counts(t: &Fixture, kind: &str) -> usize {
    t.journal
        .envelopes()
        .iter()
        .filter(|e| e.event.kind() == kind)
        .count()
}

#[test]
fn reopening_twice_continues_the_identity_shoe_and_restores_rebet() {
    let mut t = fixture();
    open(&mut t);
    place(&mut t);
    let first = commit(&mut t);
    assert!(first["ok"].is_object(), "{first}");
    let first_shoe = first["state"]["shoe"].clone();
    let before = t.journal.envelopes();
    // Opening another table closes this session's module before opening a new one.
    run(
        &mut t,
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    let reopened = open(&mut t);
    assert_eq!(reopened["state"]["shoe"], first_shoe);
    assert_eq!(
        t.journal.envelopes(),
        before,
        "reading a finalized receipt journals nothing"
    );
    let rebet = run(&mut t, Command::Rebet);
    assert_eq!(rebet["state"]["book"], json!({"dragon": 100}), "{rebet}");
    let second = commit(&mut t);
    assert!(second["ok"].is_object(), "{second}");
    assert_eq!(event(&second, "outcome_determined")["outcome"]["hand"], 2);
    assert_eq!(second["state"]["shoe"]["remaining"], 412);
    run(
        &mut t,
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    let again = open(&mut t);
    assert_eq!(again["state"]["shoe"], second["state"]["shoe"]);
    assert_eq!(
        run(&mut t, Command::Rebet)["state"]["book"],
        json!({"dragon": 100})
    );
    let third = commit(&mut t);
    assert!(third["ok"].is_object(), "{third}");
    assert_eq!(event(&third, "outcome_determined")["outcome"]["hand"], 3);
    assert_eq!(counts(&t, "accepted"), 3);
    assert_eq!(counts(&t, "settled"), 3);
}

/// Locate the clock boundary from observable acceptance/settlement, so the fault
/// remains at the same economic seam if unrelated account reads are added.
fn unsettled() -> (Fixture, Value) {
    for reads in 0..24 {
        let mut t = fixture();
        open(&mut t);
        place(&mut t);
        t.clock.arm(reads);
        let drawn = commit(&mut t);
        if counts(&t, "accepted") == 1
            && counts(&t, "settled") == 0
            && kinds(&drawn).contains(&"outcome_determined")
        {
            return (t, drawn);
        }
    }
    unreachable!("no clock boundary produced an accepted, publicly dealt, unsettled hand")
}

#[test]
fn an_unsettled_hand_does_not_claim_financial_completion() {
    let (_t, drawn) = unsettled();
    assert!(kinds(&drawn).contains(&"accepted"), "{drawn}");
    assert!(kinds(&drawn).contains(&"outcome_determined"), "{drawn}");
    assert!(!kinds(&drawn).contains(&"settled"), "{drawn}");
    assert!(
        !kinds(&drawn).contains(&"credited"),
        "an owed return is not credited: {drawn}"
    );
}

/// Seam request R2, met by seam S2-recovery: the core holds a hand the economy accepted and
/// could not settle, and its next commit is the module's `catch_up`.
#[test]
fn pending_payment_refuses_the_next_commit_until_resume_succeeds() {
    let (mut t, drawn) = unsettled();
    let intent = drawn["ok"]["intent"].clone();
    let original_gross = event(&drawn, "outcome_determined")["outcome"]["total"]["gross"]
        .as_i64()
        .unwrap_or(-1);
    let before_balance = t.wallet.available().0;
    // The held hand keeps betting closed until it settles.
    let placed = place(&mut t);
    assert_eq!(placed["refused"]["rule"], "bets_closed", "{placed}");
    let before = t.journal.envelopes();
    let refused = commit(&mut t);
    assert_eq!(refused["refused"]["rule"], "payable_owed", "{refused}");
    assert_eq!(refused["state"]["phase"], "committed", "{refused}");
    assert_eq!(refused["state"]["intent"], intent, "{refused}");
    assert_eq!(t.journal.envelopes(), before);
    t.clock.disarm();
    // The next commit settles the owed hand under its own intent, and only that.
    let caught = commit(&mut t);
    assert_eq!(caught["ok"]["intent"], intent, "{caught}");
    assert_eq!(
        kinds(&caught),
        ["settled", "credited", "game_state"],
        "{caught}"
    );
    assert_eq!(event(&caught, "settled")["net"], original_gross - 100);
    assert_eq!(caught["state"]["balance"], before_balance + original_gross);
    assert_eq!(
        (
            counts(&t, "accepted"),
            counts(&t, "settled"),
            counts(&t, "finalized")
        ),
        (1, 1, 1)
    );
    // Betting reopens; the next hand is a new book and a new intent.
    let placed = place(&mut t);
    assert!(placed["ok"].is_object(), "{placed}");
    let next = commit(&mut t);
    assert!(next["ok"].is_object(), "{next}");
    assert_ne!(next["ok"]["intent"], intent, "{next}");
    let gross = event(&next, "outcome_determined")["outcome"]["total"]["gross"]
        .as_i64()
        .unwrap_or(-1);
    assert_eq!(
        next["state"]["balance"],
        before_balance + original_gross - 100 + gross
    );
    assert_eq!(
        (
            counts(&t, "accepted"),
            counts(&t, "settled"),
            counts(&t, "finalized")
        ),
        (2, 2, 2)
    );
    let journal = t.journal.envelopes();
    let tail: Vec<&str> = journal[before.len()..]
        .iter()
        .map(|e| e.event.kind())
        .collect();
    let settled = tail
        .iter()
        .position(|kind| *kind == "settled")
        .unwrap_or(usize::MAX);
    let accepted = tail
        .iter()
        .position(|kind| *kind == "accepted")
        .unwrap_or(0);
    assert!(
        settled < accepted,
        "old hand settled before new acceptance: {tail:?}"
    );
}

/// The unseen composition the competing hand of [`advance_wallet`] leaves, from the rule
/// crate's own table dealt the same hand.
fn competing_unseen() -> Value {
    let mut table = Table::new(table_seed(&SEED, DEVELOPMENT, GAME, 0));
    let prepared = table
        .prepare_continuation()
        .unwrap_or_else(|e| unreachable!("prepared: {e}"));
    table
        .install_continuation(&prepared)
        .unwrap_or_else(|e| unreachable!("installed: {e}"));
    serde_json::to_value(CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS.unseen(&table.next_coup_shoe()))
        .unwrap_or_default()
}

/// A competing session advances the economy while this module retains its old shoe.
fn advance_wallet(t: &Fixture) {
    // A second session advances the shared wallet while this module holds hand one.
    let table = Table::new(table_seed(&SEED, DEVELOPMENT, GAME, 0));
    let prepared = table
        .prepare_continuation()
        .unwrap_or_else(|e| unreachable!("prepared: {e}"));
    let stakes = BTreeMap::from([(Bet::Dragon, 100)]);
    let played = t
        .wallet
        .play_recoverable_dragon(economy::request(&stakes, prepared.quote_shoe()), prepared)
        .unwrap_or_else(|e| unreachable!("competing hand: {e}"));
    assert!(matches!(played, Play::Settled { .. }));
}

#[test]
fn a_stale_staged_deal_reports_economy_error_then_restores_the_accepted_chain() {
    let mut t = fixture();
    open(&mut t);
    advance_wallet(&t);
    place(&mut t);
    let before = t.journal.envelopes();
    let failed = commit(&mut t);
    assert_eq!(failed["refused"]["rule"], "economy_error", "{failed}");
    assert_eq!(failed["state"]["book"], json!({"dragon": 100}));
    assert_eq!(
        t.journal.envelopes(),
        before,
        "stale capability never accepted"
    );
    let mut recovered = commit(&mut t);
    if recovered["refused"]["rule"] == "quote_changed" {
        assert_eq!(
            t.journal.envelopes(),
            before,
            "restoring the shoe accepts nothing"
        );
        let quote = run(&mut t, Command::Quote);
        let quote_id = quote["ok"]["quote"]["quote_id"]
            .as_str()
            .unwrap_or_else(|| unreachable!("fresh quote: {quote}"));
        recovered = run(
            &mut t,
            Command::Commit {
                quote_id: Some(quote_id.into()),
            },
        );
    }
    assert!(recovered["ok"].is_object(), "{recovered}");
    assert_eq!(
        event(&recovered, "outcome_determined")["outcome"]["hand"],
        2
    );
    assert_eq!(recovered["state"]["shoe"]["remaining"], 412);
}

#[test]
fn an_opaque_unresolved_right_refuses_commit_without_touching_its_stake() {
    let mut t = fixture();
    let clock = t.clock.clone();
    let request = economy::request(
        &BTreeMap::from([(Bet::Dragon, 100)]),
        craps_terminal::economy::quote::shoe::ShoeState::fresh(8),
    );
    let played = t
        .wallet
        .play(request, &economy::rules(), || {
            clock.arm(0);
            ((), Cents(0))
        })
        .unwrap_or_else(|e| unreachable!("legacy right: {e}"));
    assert!(matches!(played, Play::Unsettled { .. }));
    t.clock.disarm();
    assert!(matches!(
        t.wallet.dragon_recovery(),
        Ok(NativeRecovery::OpaqueUnresolved { .. })
    ));
    open(&mut t);
    place(&mut t);
    let before = t.journal.envelopes();
    let refused = commit(&mut t);
    assert_eq!(refused["refused"]["rule"], "recovery_required", "{refused}");
    assert_eq!(refused["state"]["book"], json!({"dragon": 100}));
    assert!(!kinds(&refused).contains(&"dealt"));
    assert_eq!(t.journal.envelopes(), before);
}

#[test]
fn admission_warning_allows_placement_but_refuses_before_dealing_and_writes_nothing() {
    let mut t = fixture();
    let opened = open(&mut t);
    let shoe = opened["state"]["shoe"].clone();
    run(&mut t, Command::SelectChip { value: 50_000 });
    let warning = run(
        &mut t,
        Command::QuoteTarget {
            target: "suited_tie".into(),
        },
    );
    assert!(
        warning["ok"]["target"]["admissibility"]["refused"].is_object(),
        "{warning}"
    );
    let placed = run(
        &mut t,
        Command::Place {
            target: "suited_tie".into(),
            chips: 1,
        },
    );
    assert!(
        placed["ok"].is_object(),
        "table placement is permitted: {placed}"
    );
    assert_eq!(placed["state"]["book"], json!({"suited_tie": 50_000}));
    let quoted = run(&mut t, Command::Quote);
    assert!(
        quoted["ok"]["quote"]["admissibility"]["refused"].is_object(),
        "{quoted}"
    );
    let before = t.journal.envelopes();
    let refused = commit(&mut t);
    assert!(kinds(&refused).contains(&"refused"), "{refused}");
    assert!(
        refused["refused"]["reason"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Refused before the deal:"),
        "{refused}"
    );
    assert_eq!(refused["state"]["book"], json!({"suited_tie": 50_000}));
    assert_eq!(refused["state"]["shoe"], shoe);
    assert_eq!(t.journal.envelopes(), before);
    assert!(!before
        .iter()
        .any(|e| matches!(e.event, EconomicEvent::Accepted(_))));
}

#[test]
fn an_incompatible_unit_never_resumes_or_settles_a_recovery_right_on_open() {
    let (mut t, _drawn) = unsettled();
    t.clock.disarm();
    let before = t.journal.envelopes();
    let available = t.wallet.available().0;
    let mut module = GameRegistry::standard()
        .open(GAME)
        .unwrap_or_else(|e| unreachable!("game module: {e:?}"));
    module.open(OpenContext {
        spendable: available,
        backend: "local".into(),
        unit: Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 1_000,
        },
        seat: t.spare_seat.take(),
    });
    assert_eq!(t.journal.envelopes(), before,
        "a table whose native unit is incompatible must not settle a pending right before rejecting the unit");
    assert_eq!(t.wallet.available().0, available);
    assert_eq!((counts(&t, "accepted"), counts(&t, "settled")), (1, 0));
}

#[test]
fn recovery_never_accepts_a_quote_bound_to_the_stale_shoe() {
    let mut t = fixture();
    open(&mut t);
    place(&mut t);
    let quote = run(&mut t, Command::Quote);
    let old_id = quote["ok"]["quote"]["quote_id"]
        .as_str()
        .unwrap_or_else(|| unreachable!("original quote: {quote}"))
        .to_owned();
    advance_wallet(&t);
    let before = t.journal.envelopes();
    let failed = run(
        &mut t,
        Command::Commit {
            quote_id: Some(old_id.clone()),
        },
    );
    assert_eq!(failed["refused"]["rule"], "economy_error", "{failed}");
    assert_eq!(t.journal.envelopes(), before);
    let retry = run(
        &mut t,
        Command::Commit {
            quote_id: Some(old_id.clone()),
        },
    );
    assert_eq!(
        retry["refused"]["rule"], "quote_changed",
        "recovery must require renewed consent to the remaining-shoe price: {retry}"
    );
    assert_eq!(retry["state"]["book"], json!({"dragon": 100}));
    assert!(!kinds(&retry).contains(&"accepted"));
    assert_eq!(t.journal.envelopes(), before);
    // DT-21: the refusal publishes the recovered shoe and the balance the competing hand
    // left, before another hand is accepted (the fold check runs inside `run`).
    let shoe = &retry["state"]["shoe"];
    assert_eq!(
        (&shoe["remaining"], &shoe["dealt"], &shoe["shoe"]),
        (&json!(414), &json!(2), &json!(1)),
        "the competing hand's two cards are out of the public shoe: {retry}"
    );
    assert_eq!(shoe["unseen"], competing_unseen(), "{retry}");
    assert_eq!(
        retry["state"]["balance"],
        t.wallet.available().0 - 100,
        "the journal-derived available balance less the reserved book: {retry}"
    );
    let fresh = run(&mut t, Command::Quote);
    let new_id = fresh["ok"]["quote"]["quote_id"]
        .as_str()
        .unwrap_or_else(|| unreachable!("recovered quote: {fresh}"))
        .to_owned();
    assert_ne!(
        old_id, new_id,
        "the restored shoe prices a different remaining composition"
    );
    let played = run(
        &mut t,
        Command::Commit {
            quote_id: Some(new_id),
        },
    );
    assert!(played["ok"].is_object(), "{played}");
    assert_eq!(event(&played, "outcome_determined")["outcome"]["hand"], 2);
    assert_eq!(counts(&t, "accepted"), 2);
}

/// DT-21: the recovery that refuses a retry `quote_changed` keeps the book's undo history:
/// each placement made before the competing hand can still be taken back.
#[test]
fn a_refused_recovery_retry_keeps_every_placement_undoable() {
    let mut t = fixture();
    open(&mut t);
    place(&mut t);
    let placed = place(&mut t);
    assert_eq!(placed["state"]["book"], json!({"dragon": 200}), "{placed}");
    advance_wallet(&t);
    let failed = commit(&mut t);
    assert_eq!(failed["refused"]["rule"], "economy_error", "{failed}");
    let retry = commit(&mut t);
    assert_eq!(retry["refused"]["rule"], "quote_changed", "{retry}");
    let available = t.wallet.available().0;
    let once = run(&mut t, Command::Undo);
    assert!(
        once["ok"].is_object(),
        "the second placement undoes: {once}"
    );
    assert_eq!(once["state"]["book"], json!({"dragon": 100}));
    assert_eq!(once["state"]["balance"], available - 100);
    let twice = run(&mut t, Command::Undo);
    assert!(
        twice["ok"].is_object(),
        "the first placement undoes: {twice}"
    );
    assert_eq!(twice["state"]["book"], json!({}));
    assert_eq!(twice["state"]["balance"], available);
    let none = run(&mut t, Command::Undo);
    assert_eq!(none["refused"]["rule"], "nothing_to_undo", "{none}");
}

/// DT-21 review: an empty-book commit during recovery neither recovers the shoe unpublished
/// nor leaves a requote behind. After the book is undone to nothing, the empty commit is
/// refused `empty_book`, and the next quoted hand is refused `quote_changed` only once, with
/// the recovered shoe, then a freshly quoted hand deals.
#[test]
fn an_empty_commit_during_recovery_neither_hides_the_shoe_nor_refuses_a_requoted_hand() {
    let mut t = fixture();
    open(&mut t);
    let cost = |t: &mut Fixture| {
        let quoted = run(
            t,
            Command::QuoteTarget {
                target: "dragon".into(),
            },
        );
        quoted["ok"]["target"]["cost"]["expected_cost"].clone()
    };
    let stale = cost(&mut t);
    place(&mut t);
    advance_wallet(&t);
    let failed = commit(&mut t);
    assert_eq!(failed["refused"]["rule"], "economy_error", "{failed}");
    let undone = run(&mut t, Command::Undo);
    assert_eq!(undone["state"]["book"], json!({}), "{undone}");
    let empty = commit(&mut t);
    assert_eq!(empty["refused"]["rule"], "empty_book", "{empty}");
    // The snapshot still shows hand one's shoe, and so do the quotes: no shoe was recovered
    // behind the published one.
    assert_eq!(empty["state"]["shoe"]["dealt"], json!(0), "{empty}");
    assert_eq!(cost(&mut t), stale, "quotes stay on the published shoe");
    place(&mut t);
    let retry = commit(&mut t);
    assert_eq!(retry["refused"]["rule"], "quote_changed", "{retry}");
    assert_eq!(retry["state"]["shoe"]["dealt"], json!(2), "{retry}");
    let fresh = run(&mut t, Command::Quote);
    let id = fresh["ok"]["quote"]["quote_id"]
        .as_str()
        .unwrap_or_else(|| unreachable!("quote id: {fresh}"))
        .to_owned();
    let played = run(&mut t, Command::Commit { quote_id: Some(id) });
    assert!(kinds(&played).contains(&"accepted"), "{played}");
    assert_eq!(event(&played, "outcome_determined")["outcome"]["hand"], 2);
}
