//! DT-02 continuation and refusal journeys through the public Table Server interface.
use craps_terminal::{
    dragon_tiger::{
        economy,
        rules::{Bet, Table},
    },
    economy::{
        adapter::{NativeRecovery, Play, Wallet},
        clock::{Clock, UnixTime},
        journal::events::HaltReason,
        owner::{BookRequest, Commitment},
        quote::shoe::ShoeState,
        units::DrawKey,
    },
};
use edge_table_server::{
    backend::{
        local::{JournalHandle, LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    cards::CardFamily,
    game::GameRegistry,
    protocol::{PublicEvent, Snapshot},
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

const GAME: &str = "dragon-tiger";
const NOW: i64 = 1_792_000_000;
const SEED: [u8; 32] = [0x2d; 32];

/// Arm immediately before Commit: its presentation read and admission read succeed;
/// settlement sees a time before genesis, preserving a real accepted payable.
#[derive(Clone, Default)]
struct SettlementClock {
    armed: Arc<AtomicBool>,
    reads: Arc<AtomicUsize>,
    fail_after: Arc<AtomicUsize>,
}

impl SettlementClock {
    fn arm(&self) {
        // Three clock reads precede the settlement read this test fails: the merge from
        // feature/games-local added one to the shared commit path (it was two). Recount here
        // if a later merge changes how often the shared code reads the clock.
        self.arm_after(3);
    }

    fn arm_after(&self, reads: usize) {
        self.reads.store(0, Ordering::SeqCst);
        self.fail_after.store(reads, Ordering::SeqCst);
        self.armed.store(true, Ordering::SeqCst);
    }

    fn disarm(&self) {
        self.armed.store(false, Ordering::SeqCst);
    }
}

impl Clock for SettlementClock {
    fn now(&self) -> UnixTime {
        if self.armed.load(Ordering::SeqCst)
            && self.reads.fetch_add(1, Ordering::SeqCst) >= self.fail_after.load(Ordering::SeqCst)
        {
            UnixTime(NOW - 3 * 86_400)
        } else {
            UnixTime(NOW)
        }
    }
}

struct Harness {
    server: TableServer,
    journal: JournalHandle,
    clock: SettlementClock,
    wallet: Wallet,
}

impl Harness {
    fn new() -> Self {
        let clock = SettlementClock::default();
        let ledger = LocalLedger::development(clock.clone(), SEED)
            .unwrap_or_else(|error| unreachable!("development ledger: {error}"));
        let journal = ledger.journal_handle();
        let wallet = ledger
            .seat(DEVELOPMENT)
            .unwrap_or_else(|| unreachable!("development identity has a local seat"))
            .wallet()
            .clone();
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
        Self {
            server,
            journal,
            clock,
            wallet,
        }
    }

    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("recovery", command).to_json();
        let stream = self
            .server
            .execute("fold", Command::Events { since: Some(0) })
            .to_json();
        let events: Vec<PublicEvent> = serde_json::from_value(stream["events"].clone())
            .unwrap_or_else(|error| unreachable!("public stream: {error}"));
        assert_eq!(
            Snapshot::fold(&events),
            *self.server.snapshot(),
            "fold after {reply}"
        );
        reply
    }

    fn open(&mut self) -> Value {
        self.run(Command::OpenTable { game: GAME.into() })
    }

    fn place(&mut self, target: &str, chips: u32) -> Value {
        self.run(Command::Place {
            target: target.into(),
            chips,
        })
    }

    fn commit(&mut self) -> Value {
        self.run(Command::Commit { quote_id: None })
    }
}

#[test]
fn two_reopens_continue_the_shoe_and_rebet_the_last_receipts_book() {
    let mut table = Harness::new();
    table.open();
    table.place("dragon", 2);
    table.place("tie", 1);
    table.place("suited_tie", 1);
    let book = public_json(&table.server.snapshot().book);
    let first = table.commit();
    assert!(kinds(&first).contains(&"settled"), "{first}");
    let entries = table.journal.envelopes();

    let reopened = table.open();
    assert_eq!(
        kinds(&reopened),
        ["table_opened", "shoe", "game_state"],
        "{reopened}"
    );
    assert_eq!(reopened["state"]["shoe"]["remaining"], 414);
    assert_eq!(
        table.journal.envelopes(),
        entries,
        "finalized reopen writes nothing"
    );
    let rebet = table.run(Command::Rebet);
    assert_eq!(rebet["state"]["book"], book, "{rebet}");
    let second = table.commit();
    assert!(kinds(&second).contains(&"settled"), "{second}");
    let outcome = event(&second, "outcome_determined");
    assert_eq!(outcome["outcome"]["hand"], 2);
    assert_eq!(second["state"]["shoe"]["remaining"], 412);
    assert_eq!(second["state"]["balance"], table.wallet.available().0);

    let entries = table.journal.envelopes();
    let reopened_again = table.open();
    assert_eq!(
        kinds(&reopened_again),
        ["table_opened", "shoe", "game_state"]
    );
    assert_eq!(reopened_again["state"]["shoe"]["remaining"], 412);
    assert_eq!(table.journal.envelopes(), entries);
    let rebet_again = table.run(Command::Rebet);
    assert_eq!(rebet_again["state"]["book"], book, "{rebet_again}");
}

#[test]
fn an_opaque_unresolved_dragon_book_requires_recovery_and_cannot_write_again() {
    let mut table = Harness::new();
    let request = economy::request([(&Bet::Dragon, &100)], ShoeState::fresh(8));
    let quote = table
        .wallet
        .economy()
        .quotes()
        .quote(&request)
        .unwrap_or_else(|error| unreachable!("opaque fixture quote: {error}"));
    let committed = table
        .wallet
        .economy_mut()
        .commit(BookRequest {
            account: table.wallet.account(),
            request,
            quote,
            draw_key: DrawKey::new("dt:opaque")
                .unwrap_or_else(|error| unreachable!("opaque fixture draw key: {error}")),
            run: None,
        })
        .unwrap_or_else(|error| unreachable!("opaque fixture commitment: {error}"));
    let Commitment::Accepted(opaque) = committed else {
        unreachable!("opaque fixture must accept");
    };
    assert!(matches!(table.wallet.dragon_recovery()
        .unwrap_or_else(|error| unreachable!("opaque fixture recovery: {error}")),
        NativeRecovery::OpaqueUnresolved { book } if book == opaque));
    table.open();
    table.place("dragon", 2);
    let before = table.server.snapshot().clone();
    let entries = table.journal.envelopes();
    let refused = table.commit();
    assert_eq!(refused["refused"]["rule"], "recovery_required", "{refused}");
    assert_eq!(refused["state"]["book"], public_json(&before.book));
    assert_eq!(refused["state"]["shoe"], public_json(&before.shoe));
    assert_eq!(
        table.journal.envelopes(),
        entries,
        "opaque recovery cannot write a new hand"
    );
    assert!(!kinds(&refused).contains(&"accepted"));
}

#[test]
fn a_stale_staged_deal_reports_economy_error_then_restores_before_the_next_commit() {
    let mut table = Harness::new();
    table.open();
    table.place("dragon", 2);
    let native = Table::new(table_seed(&SEED, DEVELOPMENT, GAME, 0));
    let prepared = native
        .prepare_continuation()
        .unwrap_or_else(|error| unreachable!("stale fixture continuation: {error}"));
    let request = economy::request([(&Bet::Dragon, &100)], prepared.quote_shoe());
    assert!(
        matches!(
            table
                .wallet
                .play_recoverable_dragon(request, prepared)
                .unwrap_or_else(|error| unreachable!("stale fixture external hand: {error}")),
            Play::Settled { .. }
        ),
        "another holder advances this identity's real continuation"
    );
    let entries = table.journal.envelopes();
    let before = table.server.snapshot().clone();
    let stale = table.commit();
    assert_eq!(stale["refused"]["rule"], "economy_error", "{stale}");
    assert_eq!(stale["state"]["book"], public_json(&before.book));
    assert_eq!(stale["state"]["shoe"], public_json(&before.shoe));
    assert_eq!(
        table.journal.envelopes(),
        entries,
        "stale staging cannot append a hand"
    );
    let restored = table.commit();
    assert_eq!(restored["refused"]["rule"], "quote_changed", "{restored}");
    assert_eq!(restored["state"]["book"], public_json(&before.book));
    assert_eq!(table.journal.envelopes(), entries);
    // DT-21: the round refuses the stale quote and publishes the recovered shoe with it.
    let restored_kinds = kinds(&restored);
    assert_eq!(restored_kinds.first(), Some(&"committed"), "{restored}");
    assert_eq!(restored_kinds.last(), Some(&"refused"), "{restored}");
    assert!(!restored_kinds.contains(&"accepted"), "{restored}");
    assert_eq!(restored["state"]["shoe"]["remaining"], 414, "{restored}");
    let fresh = table.run(Command::Quote);
    let quote_id = fresh["ok"]["quote"]["quote_id"]
        .as_str()
        .unwrap_or_else(|| unreachable!("restored quote: {fresh}"))
        .to_owned();
    let recovered = table.run(Command::Commit {
        quote_id: Some(quote_id),
    });
    assert!(kinds(&recovered).contains(&"settled"), "{recovered}");
    let outcome = event(&recovered, "outcome_determined");
    assert_eq!(outcome["outcome"]["hand"], 2);
    assert_eq!(recovered["state"]["shoe"]["remaining"], 412);
    assert_eq!(recovered["state"]["balance"], table.wallet.available().0);
}

#[test]
fn an_economy_refusal_preserves_book_shoe_and_the_entire_journal() {
    let mut table = Harness::new();
    table.open();
    table.place("dragon", 2);
    table
        .wallet
        .economy_mut()
        .halt_admission(HaltReason::StopAdmission)
        .unwrap_or_else(|error| unreachable!("admission refusal fixture halt: {error}"));
    let before = table.server.snapshot().clone();
    let entries = table.journal.envelopes();
    let refused = table.commit();
    assert_eq!(kinds(&refused), ["committed", "refused"], "{refused}");
    assert_eq!(
        refused["events"][1]["rule"], "admission_halted",
        "{refused}"
    );
    let reason = refused["events"][1]["reason"].as_str().unwrap_or_default();
    assert!(reason.starts_with("Refused before the deal: "), "{refused}");
    assert!(reason.ends_with(" · chips stay on the table"), "{refused}");
    assert_eq!(refused["state"]["book"], public_json(&before.book));
    assert_eq!(refused["state"]["shoe"], public_json(&before.shoe));
    assert_eq!(
        table.journal.envelopes(),
        entries,
        "admission refusal must write nothing"
    );
}

#[test]
fn placement_beyond_the_economys_room_is_warned_and_only_refused_at_commit() {
    let mut table = Harness::new();
    table.open();
    table.run(Command::SelectChip { value: 50_000 });
    let target = table.run(Command::QuoteTarget {
        target: "suited_tie".into(),
    });
    assert!(
        target["ok"]["target"]["live_maximum"]
            .as_i64()
            .unwrap_or(i64::MAX)
            < 50_000,
        "fixture must exceed admission room: {target}"
    );
    assert!(
        target["ok"]["target"]["admissibility"]["refused"].is_object(),
        "{target}"
    );
    let entries = table.journal.envelopes();
    let placed = table.place("suited_tie", 1);
    assert!(
        placed["ok"].is_object(),
        "placement stays a table edit: {placed}"
    );
    assert_eq!(placed["state"]["book"], json!({"suited_tie": 50_000}));
    let quote = table.run(Command::Quote);
    assert!(
        quote["ok"]["quote"]["admissibility"]["refused"].is_object(),
        "{quote}"
    );
    let before = table.server.snapshot().clone();
    let refused = table.commit();
    assert_eq!(kinds(&refused), ["committed", "refused"], "{refused}");
    assert_eq!(refused["state"]["book"], public_json(&before.book));
    assert_eq!(refused["state"]["shoe"], public_json(&before.shoe));
    assert_eq!(
        table.journal.envelopes(),
        entries,
        "quote, placement and refusal write nothing"
    );
}

fn kinds(reply: &Value) -> Vec<&str> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default())
        .collect()
}

fn public_json(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value)
        .unwrap_or_else(|error| unreachable!("serialize public fixture: {error}"))
}

fn event<'a>(reply: &'a Value, kind: &str) -> &'a Value {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == kind)
        .unwrap_or_else(|| unreachable!("missing {kind} event in {reply}"))
}

/// How many of the economy journal's envelopes are of `kind`.
fn economy_count(table: &Harness, kind: &str) -> usize {
    table
        .journal
        .envelopes()
        .iter()
        .filter(|envelope| envelope.event.kind() == kind)
        .count()
}

/// Leaves an accepted, unsettled Dragon hand of this identity in the economy, as a session
/// that stopped before its settlement leaves it for the next one (ADR DT-0001's
/// `Accepted` recovery): the identity's first staged deal, Dragon 1.00, accepted and its
/// settlement failed by the clock. Returns its book and its gross, which is owed.
fn leave_an_accepted_unsettled_hand(table: &Harness) -> (String, i64) {
    let prepared = Table::new(table_seed(&SEED, DEVELOPMENT, GAME, 0))
        .prepare_continuation()
        .unwrap_or_else(|error| unreachable!("earlier session's continuation: {error}"));
    let request = economy::request([(&Bet::Dragon, &100)], prepared.quote_shoe());
    table.clock.arm_after(1);
    let played = table
        .wallet
        .play_recoverable_dragon(request, prepared)
        .unwrap_or_else(|error| unreachable!("earlier session's hand: {error}"));
    table.clock.disarm();
    let Play::Unsettled { payable, .. } = played else {
        unreachable!("the settlement must fail after acceptance")
    };
    (payable.book.0.to_string(), payable.gross.0)
}

#[test]
#[ignore = "waits on DT-02 seam request R1 (S3 owner): TableServer::open publishes the slot's opening_steps() financial tail (settled naming the recovered book, with its charge; credited) and the recovered balance"]
fn opening_after_an_unsettled_hand_emits_only_its_missing_financial_tail() {
    let mut table = Harness::new();
    let (book, gross) = leave_an_accepted_unsettled_hand(&table);
    let opened = table.open();
    let financial: Vec<_> = kinds(&opened)
        .into_iter()
        .filter(|kind| !matches!(*kind, "table_opened" | "shoe"))
        .collect();
    assert_eq!(financial, ["settled", "credited"], "{opened}");
    let settled = event(&opened, "settled");
    assert_eq!(settled["gross"], gross, "{opened}");
    assert_eq!(
        settled["net"],
        gross - 100,
        "the net counts the stake the earlier session charged: {opened}"
    );
    assert_eq!(
        settled["book_id"], book,
        "the tail names the book it settles, which no round of this session accepted: {opened}"
    );
    assert_eq!(
        opened["state"]["balance"],
        table.wallet.available().0,
        "the opening balance includes the recovered payment: {opened}"
    );
    assert_eq!(opened["state"]["shoe"]["remaining"], 414);
    assert_eq!(economy_count(&table, "accepted"), 1);
    assert_eq!(economy_count(&table, "settled"), 1);
    let replay = table.run(Command::Events { since: Some(0) });
    for kind in ["accepted", "dealt", "turned", "outcome_determined"] {
        assert!(
            !kinds(&replay).contains(&kind),
            "never replay {kind}: {replay}"
        );
    }
}

#[test]
fn an_unsettled_hand_does_not_claim_payment_or_reopen_betting() {
    let mut table = Harness::new();
    table.open();
    table.place("dragon", 2);
    table.clock.arm();
    let pending = table.commit();
    assert!(kinds(&pending).contains(&"accepted"), "{pending}");
    assert!(kinds(&pending).contains(&"outcome_determined"), "{pending}");
    assert!(!kinds(&pending).contains(&"settled"), "{pending}");
    assert!(
        !kinds(&pending).contains(&"credited"),
        "a payable is not a payment: {pending}"
    );
    assert_eq!(pending["state"]["phase"], "committed", "{pending}");
    assert_eq!(economy_count(&table, "settled"), 0);
    // The held hand keeps betting closed: a book composed now would be cleared from the felt
    // by the hand's own `credited` when it settles.
    let placed = table.place("dragon", 2);
    assert_eq!(placed["refused"]["rule"], "bets_closed", "{placed}");
    assert_eq!(placed["state"]["phase"], "committed", "{placed}");
    let hover = table.run(Command::QuoteTarget {
        target: "dragon".into(),
    });
    assert_eq!(
        hover["ok"]["target"]["admissibility"]["refused"]["rule"], "bets_closed",
        "the hover agrees that no chip can be added: {hover}"
    );
}

#[test]
fn an_unsettled_hand_settles_on_the_sessions_next_read_and_reopens_without_replaying_the_outcome() {
    let mut table = Harness::new();
    table.open();
    table.place("dragon", 2);
    table.clock.arm();
    let pending = table.commit();
    assert!(kinds(&pending).contains(&"outcome_determined"), "{pending}");
    assert!(!kinds(&pending).contains(&"settled"), "{pending}");
    let intent = pending["ok"]["intent"].clone();
    let gross = event(&pending, "outcome_determined")["outcome"]["total"]["gross"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("the outcome states its gross: {pending}"));
    table.clock.disarm();

    // The hand is still in flight (the core holds it, seam S2-recovery): the table cannot be
    // left until it settles, and trying writes nothing. (Sent without the harness's fold read:
    // since S6-followups-2 (MB-51) the session's own read settles a held round.)
    let entries = table.journal.envelopes();
    let left = table
        .server
        .execute("recovery", Command::OpenTable { game: GAME.into() })
        .to_json();
    assert_eq!(left["refused"]["rule"], "round_in_flight", "{left}");
    assert_eq!(table.journal.envelopes(), entries, "leaving writes nothing");

    // The session's next read settles that same hand under its own intent (MB-51): its
    // financial tail only.
    let caught = table.run(Command::Events { since: None });
    assert_eq!(event(&caught, "settled")["intent"], intent, "{caught}");
    assert_eq!(
        kinds(&caught)
            .into_iter()
            .filter(|kind| *kind != "game_state")
            .collect::<Vec<_>>(),
        ["settled", "credited"],
        "{caught}"
    );
    assert_eq!(event(&caught, "settled")["gross"], gross, "{caught}");
    assert_eq!(event(&caught, "settled")["net"], gross - 100, "{caught}");
    assert_eq!(caught["state"]["phase"], "open", "{caught}");
    assert_eq!(caught["state"]["balance"], table.wallet.available().0);
    assert_eq!(economy_count(&table, "accepted"), 1);
    assert_eq!(economy_count(&table, "settled"), 1);
    assert_eq!(economy_count(&table, "finalized"), 1);

    // Reopening continues the shoe after the hand and REBET repeats its book.
    let recovered = table.journal.envelopes();
    let reopened = table.open();
    assert_eq!(
        kinds(&reopened),
        ["table_opened", "shoe", "game_state"],
        "{reopened}"
    );
    assert_eq!(reopened["state"]["shoe"]["remaining"], 414, "{reopened}");
    assert_eq!(
        table.journal.envelopes(),
        recovered,
        "a finalized reopen writes nothing"
    );
    let rebet = table.run(Command::Rebet);
    assert_eq!(rebet["state"]["book"], json!({"dragon": 100}), "{rebet}");
    let replay = table.run(Command::Events { since: Some(0) });
    assert_eq!(
        kinds(&replay)
            .iter()
            .filter(|kind| **kind == "outcome_determined")
            .count(),
        1,
        "one outcome for the hand: {replay}"
    );
}

#[test]
fn opening_recovers_an_unsettled_hand_and_its_shoe_without_replaying_the_outcome() {
    let mut table = Harness::new();
    leave_an_accepted_unsettled_hand(&table);
    let opened = table.open();
    assert!(opened["ok"].is_object(), "{opened}");
    assert_eq!(opened["state"]["shoe"]["remaining"], 414, "{opened}");
    for kind in ["accepted", "dealt", "turned", "outcome_determined"] {
        assert!(
            !kinds(&opened).contains(&kind),
            "never replay {kind}: {opened}"
        );
    }
    assert_eq!(economy_count(&table, "accepted"), 1);
    assert_eq!(economy_count(&table, "settled"), 1);
    assert_eq!(economy_count(&table, "finalized"), 1);
    let recovered = table.journal.envelopes();
    // The current seam cannot publish an opening credit (R1); the next supported book edit
    // serves the module's recovered spendable balance without a second economy write.
    let rebet = table.run(Command::Rebet);
    assert_eq!(rebet["state"]["book"], json!({"dragon": 100}));
    assert_eq!(
        rebet["state"]["balance"]
            .as_i64()
            .unwrap_or_else(|| unreachable!("rebet must serve its balance: {rebet}"))
            + rebet["state"]["total_bet"]
                .as_i64()
                .unwrap_or_else(|| unreachable!("rebet must serve its total bet: {rebet}")),
        table.wallet.available().0
    );
    assert_eq!(table.journal.envelopes(), recovered);
    // The hand was revealed by the session that dealt it; this one never deals it again.
    let replay = table.run(Command::Events { since: Some(0) });
    for kind in ["accepted", "dealt", "turned", "outcome_determined"] {
        assert!(
            !kinds(&replay).contains(&kind),
            "never replay {kind}: {replay}"
        );
    }
}

#[test]
fn an_economy_error_before_first_acceptance_preserves_the_original_shoe_for_retry() {
    let mut table = Harness::new();
    table.open();
    table.place("dragon", 2);
    let expected = Table::new(table_seed(&SEED, DEVELOPMENT, GAME, 0))
        .prepare_continuation()
        .unwrap_or_else(|error| unreachable!("original fixture continuation: {error}"))
        .round();
    let entries = table.journal.envelopes();
    let shoe = public_json(&table.server.snapshot().shoe);
    table.clock.arm_after(1);
    let failed = table.commit();
    assert_eq!(failed["refused"]["rule"], "economy_error", "{failed}");
    assert!(!kinds(&failed).contains(&"accepted"), "{failed}");
    assert_eq!(failed["state"]["shoe"], shoe);
    assert_eq!(
        table.journal.envelopes(),
        entries,
        "failure precedes acceptance"
    );
    table.clock.disarm();

    let retried = table.commit();
    assert!(kinds(&retried).contains(&"settled"), "{retried}");
    let outcome = event(&retried, "outcome_determined");
    let family = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;
    assert_eq!(
        outcome["outcome"]["dragon"],
        public_json(&family.card(expected.dragon.rank, expected.dragon.suit)),
        "retry must not consume another origin seed: {retried}"
    );
    assert_eq!(
        outcome["outcome"]["tiger"],
        public_json(&family.card(expected.tiger.rank, expected.tiger.suit))
    );
    assert_eq!(outcome["outcome"]["hand"], 1);
}

/// DT-04 (review round 2): settling an owed hand pays it and reopens betting, so its tail
/// republishes the compose disclosures; the served snapshot never keeps the refusals of the
/// held balance. The whole 1,000.00 is staked on the Tiger, which wins this seed's first hand.
#[test]
fn settling_an_owed_hand_republishes_the_compose_disclosures_of_the_balance_it_pays() {
    let mut table = Harness::new();
    table.open();
    table.run(Command::SelectChip { value: 50_000 });
    table.place("tiger", 2);
    table.clock.arm();
    let pending = table.commit();
    table.clock.disarm();
    assert_eq!(
        event(&pending, "outcome_determined")["outcome"]["winner"],
        "tiger"
    );
    let held = &pending["state"]["game"]["compose"];
    assert_eq!(
        held["refused"]["dragon"]["rule"], "insufficient_balance",
        "nothing is spendable while the hand is owed: {pending}"
    );
    let caught = table.commit();
    assert_eq!(kinds(&caught).last(), Some(&"game_state"), "{caught}");
    let state = &event(&caught, "game_state")["state"];
    assert_eq!(state["compose"]["refused"], json!({}), "{caught}");
    assert_eq!(
        state["compose"]["legs"]["suited_tie"]["code"], "remaining_shoe_law_open",
        "{caught}"
    );
    assert_eq!(
        caught["state"]["game"], *state,
        "the snapshot serves the republished disclosures: {caught}"
    );
}

/// DT-04 (review round 2): a withdrawal moves the spendable balance outside any edit, so the
/// bet menu's refusals are republished in the movement's own reply, and again when a deposit
/// lifts them.
#[test]
fn a_withdrawal_and_a_deposit_republish_the_refusals_they_change() {
    let mut table = Harness::new();
    table.open();
    table.run(Command::SelectChip { value: 50_000 });
    let selected = table.run(Command::State);
    assert_eq!(
        selected["state"]["game"]["compose"]["refused"],
        json!({}),
        "{selected}"
    );
    let available = table.wallet.available().0;
    let withdrawn = table.run(Command::Withdraw {
        amount: available - 10_000,
    });
    let kinds_after = kinds(&withdrawn);
    assert_eq!(
        kinds_after.last(),
        Some(&"game_state"),
        "republished in the movement's reply: {withdrawn}"
    );
    let refused = &withdrawn["state"]["game"]["compose"]["refused"];
    for target in ["dragon", "tiger", "tie", "suited_tie"] {
        assert_eq!(
            refused[target]["rule"], "insufficient_balance",
            "{target}: {withdrawn}"
        );
    }
    let deposited = table.run(Command::Deposit {
        amount: available - 10_000,
    });
    assert_eq!(
        deposited["state"]["game"]["compose"]["refused"],
        json!({}),
        "{deposited}"
    );
    // Nothing changed by a read: no republish.
    let read = table.run(Command::Account);
    assert!(!kinds(&read).contains(&"game_state"), "{read}");
}
