//! DT-02: the identity's continuing Dragon shoe, recovery and pre-deal refusals.
#![expect(clippy::expect_used)]

use craps_terminal::{
    dragon_tiger::{
        economy,
        rules::{Bet, Table},
    },
    economy::{
        adapter::{NativeRecovery, NativeRecoveryStage, Play, Wallet},
        clock::{Clock, ScriptedClock, UnixTime},
        journal::events::EconomicEvent,
        owner::{Commitment, Economy},
        quote::types::TableState,
        units::BookId,
    },
};
use edge_table_server::{
    backend::{
        local::{JournalHandle, LocalLedger, DEVELOPMENT},
        AccountOp, LedgerBackend,
    },
    game::{GameCommand, GameModule, GameRegistry, OpenContext},
    games::dragon_tiger::{self, module::MeridianDragonTiger as DragonTiger},
    protocol::{PublicBook, Refusal},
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

const NOW: i64 = 1_792_000_000;
const SEED: [u8; 32] = [73; 32];

fn ledger() -> LocalLedger {
    LocalLedger::development(ScriptedClock::at(UnixTime(NOW)), SEED).expect("local ledger")
}

fn wallet(ledger: &LocalLedger) -> Wallet {
    ledger
        .seat(DEVELOPMENT)
        .expect("development seat")
        .wallet()
        .clone()
}

fn opened(ledger: &LocalLedger) -> DragonTiger {
    let mut game = DragonTiger::new();
    let seat = ledger.seat(DEVELOPMENT).expect("development seat");
    game.open(OpenContext {
        spendable: seat.available(),
        backend: "local".into(),
        unit: ledger.currency(),
        seat: Some(seat),
    });
    game.command(&GameCommand::SelectChip { value: 100 })
        .expect("selected one-unit chip explicitly");
    game
}

fn place(game: &mut DragonTiger, target: &str, chips: u32) {
    game.command(&GameCommand::Place {
        target: target.into(),
        chips,
    })
    .expect("placed");
}

fn shoe(game: &mut DragonTiger) -> Value {
    game.opening()
        .into_iter()
        .find_map(|step| match step {
            Step::Shoe { view, .. } => Some(serde_json::to_value(view).expect("public shoe")),
            _ => None,
        })
        .expect("opening shoe")
}

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("recovery-test", command).to_json()
}

#[test]
fn no_recovery_opens_a_fresh_shoe_without_writing_the_economy() {
    let ledger = ledger();
    let wallet = wallet(&ledger);
    assert!(matches!(
        wallet.dragon_recovery().expect("recovery"),
        NativeRecovery::None
    ));
    let before = ledger.journal();
    let mut game = opened(&ledger);
    let view = shoe(&mut game);
    assert_eq!(view["shoe"], 1);
    assert_eq!(view["remaining"], 416);
    assert_eq!(view["dealt"], 0);
    assert_eq!(view["burned"], 0);
    assert_eq!(ledger.journal(), before);
}

#[test]
fn a_unit_other_than_one_hundred_atomic_units_per_chip_cannot_play_or_write() {
    let ledger = ledger();
    let seat = ledger.seat(DEVELOPMENT).expect("development seat");
    let mut unit = ledger.currency();
    unit.atomic_per_unit = 1_000;
    let mut game = DragonTiger::new();
    game.open(OpenContext {
        spendable: seat.available(),
        backend: "local".into(),
        unit,
        seat: Some(seat),
    });
    let before = ledger.journal();
    place(&mut game, "dragon", 1);
    let refusal = match game.commit() {
        Err(refusal) => refusal,
        Ok(_) => game.play().expect_err("wrong denomination prevents play"),
    };
    assert_eq!(refusal.rule, "recovery_required");
    assert_eq!(ledger.journal(), before);
}

#[test]
#[ignore = "waits on DT-02 seam request R3 (S3 owner): TableInfo names the game's default chip; TableOpened selects the first rail chip today"]
fn the_server_reports_the_rule_models_one_unit_default_chip_on_open() {
    let mut games = GameRegistry::new();
    dragon_tiger::register(&mut games);
    let mut server = TableServer::new(
        Box::new(ledger()),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(ScriptedClock::at(UnixTime(NOW))),
    );
    let opened = run(
        &mut server,
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
    );
    assert_eq!(opened["state"]["chip"], 100, "{opened}");
}

#[test]
fn open_table_twice_restores_the_identity_shoe_and_the_last_book_for_rebet() {
    let ledger = ledger();
    let wallet = wallet(&ledger);
    let mut games = GameRegistry::new();
    dragon_tiger::register(&mut games);
    let mut server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(ScriptedClock::at(UnixTime(NOW))),
    );
    let open = run(
        &mut server,
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
    );
    assert!(open["ok"].is_object(), "{open}");
    run(&mut server, Command::SelectChip { value: 100 });
    run(
        &mut server,
        Command::Place {
            target: "dragon".into(),
            chips: 3,
        },
    );
    run(
        &mut server,
        Command::Place {
            target: "tie".into(),
            chips: 1,
        },
    );
    let expected = json!({"dragon": 300, "tie": 100});
    for hand in 1..=3 {
        let committed = run(&mut server, Command::Commit { quote_id: None });
        assert!(committed["ok"].is_object(), "hand {hand}: {committed}");
        let outcome = committed["events"]
            .as_array()
            .expect("events")
            .iter()
            .find(|event| event["kind"] == "outcome_determined")
            .expect("one outcome");
        assert_eq!(outcome["outcome"]["hand"], hand);
        let before = wallet.economy().log().to_vec();
        let reopened = run(
            &mut server,
            Command::OpenTable {
                game: "dragon-tiger".into(),
            },
        );
        assert!(reopened["ok"].is_object(), "{reopened}");
        assert_eq!(reopened["state"]["shoe"]["dealt"], hand * 2);
        assert_eq!(reopened["state"]["shoe"]["remaining"], 416 - hand * 2);
        assert_eq!(wallet.economy().log(), before);
        let rebet = run(&mut server, Command::Rebet);
        assert!(rebet["ok"].is_object(), "{rebet}");
        assert_eq!(rebet["state"]["book"], expected);
    }
}

/// One successful clock read admits the staged deal; the next read refuses settlement.
#[derive(Clone)]
struct FailAfter(Arc<AtomicI64>);

impl Clock for FailAfter {
    fn now(&self) -> UnixTime {
        let remaining = self.0.load(Ordering::SeqCst);
        if remaining == 0 {
            UnixTime(NOW - 3 * 86_400)
        } else {
            if remaining > 0 {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
            UnixTime(NOW)
        }
    }
}

#[test]
fn forced_unsettled_restores_the_accepted_after_state_and_never_reveals_twice() {
    let clock = FailAfter(Arc::new(AtomicI64::new(-1)));
    let ledger = LocalLedger::development(clock.clone(), SEED).expect("ledger");
    let wallet = wallet(&ledger);
    let mut game = opened(&ledger);
    place(&mut game, "dragon", 1);
    game.commit().expect("commit");
    clock.0.store(1, Ordering::SeqCst);
    let steps = game
        .play()
        .expect("accepted deal even when settlement fails");
    assert_eq!(
        steps
            .iter()
            .filter(|step| matches!(step, Step::Outcome { .. }))
            .count(),
        1
    );
    assert!(!steps
        .iter()
        .any(|step| matches!(step, Step::Settled { .. })));
    assert!(matches!(
        wallet.dragon_recovery().expect("pending recovery"),
        NativeRecovery::Recoverable {
            stage: NativeRecoveryStage::Accepted,
            ..
        }
    ));
    // The owed hand's round stays committed (seam S2-recovery): bets stay closed and the
    // next deal is refused until the hand settles.
    let closed = game
        .command(&GameCommand::Place {
            target: "dragon".into(),
            chips: 1,
        })
        .expect_err("bets stay closed on an owed hand");
    assert_eq!(closed.rule, "bets_closed");
    let refusal = game
        .play()
        .expect_err("payment must settle before next draw");
    assert_eq!(refusal.rule, "payable_owed");
    game.release();
    let mut still_pending = opened(&ledger);
    assert!(
        still_pending.opening().is_empty(),
        "failed recovery must not advertise a fresh fabricated shoe"
    );
    clock.0.store(-1, Ordering::SeqCst);
    let before = ledger.journal().len();
    let mut recovered = opened(&ledger);
    let opening = recovered.opening();
    assert!(!opening.iter().any(|step| matches!(
        step,
        Step::Accepted { .. } | Step::Outcome { .. } | Step::Dealt { .. } | Step::Turned { .. }
    )));
    // G1: the core currently admits only Shoe/GameState opening steps. The monetary tail
    // is recovered in the economy; publication of opening Settled/Credited is pending.
    let tail: Vec<_> = ledger.journal()[before..]
        .iter()
        .map(|row| row.event.kind())
        .collect();
    assert_eq!(tail, ["settled", "finalized"]);
    assert!(matches!(
        wallet.dragon_recovery().expect("finalized recovery"),
        NativeRecovery::Recoverable {
            stage: NativeRecoveryStage::Finalized,
            ..
        }
    ));
    assert_eq!(shoe(&mut recovered)["dealt"], 2);
    assert_eq!(
        recovered.previous_book(),
        PublicBook::from([("dragon".into(), 100)])
    );
}

/// A session opening the table after an earlier one dealt a hand backing both sides and
/// stopped before it settled (a same-session reopen is refused `round_in_flight` while the
/// hand's round is held): the opening reply, the identity's wallet and economy journal, its
/// balance before the opening, the hand's gross and its book.
struct RecoveredOpen {
    reopened: Value,
    wallet: Wallet,
    journal: JournalHandle,
    before: i64,
    gross: i64,
    book: BookId,
}

fn recovered_open() -> RecoveredOpen {
    let clock = FailAfter(Arc::new(AtomicI64::new(-1)));
    let ledger = LocalLedger::development(clock.clone(), SEED).expect("ledger");
    let wallet = wallet(&ledger);
    let journal = ledger.journal_handle();
    let (earlier, gross) = owed_hand(&ledger, &clock);
    drop(earlier);
    clock.0.store(-1, Ordering::SeqCst);
    let NativeRecovery::Recoverable { book, .. } = wallet.dragon_recovery().expect("recovery")
    else {
        unreachable!("the earlier session's hand is recoverable")
    };
    let before = wallet.available().0;
    let mut games = GameRegistry::new();
    dragon_tiger::register(&mut games);
    let mut server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let reopened = run(
        &mut server,
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
    );
    RecoveredOpen {
        reopened,
        wallet,
        journal,
        before,
        gross,
        book,
    }
}

/// What a recovered open does today, while its financial tail waits on DT-02 seam request
/// R1: the ledger account read that precedes the module's open runs the economy's own
/// recovery of accepted native books, so the hand is paid once, before `table_opened`, whose
/// balance includes the payment; the opening continues the shoe and replays nothing.
#[test]
fn a_recovered_open_serves_the_paid_balance_and_the_continued_shoe_without_replaying_the_hand() {
    let RecoveredOpen {
        reopened,
        wallet,
        journal,
        before,
        gross,
        book,
    } = recovered_open();
    let events = reopened["events"].as_array().expect("opening events");
    assert!(!events.iter().any(|event| matches!(
        event["kind"].as_str(),
        Some("accepted" | "dealt" | "turned" | "outcome_determined")
    )));
    assert!(gross > 0, "backing both sides always returns some gross");
    assert!(wallet.available().0 > before, "the owed gross is paid");
    assert_eq!(events[0]["kind"], "table_opened", "{reopened}");
    assert_eq!(
        events[0]["balance"],
        wallet.available().0,
        "the opening balance is the balance after the payment: {reopened}"
    );
    assert_eq!(reopened["state"]["balance"], wallet.available().0);
    assert_eq!(reopened["state"]["shoe"]["dealt"], 2, "{reopened}");
    let tail: Vec<_> = journal
        .envelopes()
        .iter()
        .filter(|envelope| match &envelope.event {
            EconomicEvent::Settled(settled) => settled.book == book,
            EconomicEvent::Finalized(finalized) => finalized.book == book,
            _ => false,
        })
        .map(|envelope| envelope.event.kind())
        .collect();
    assert_eq!(tail, ["settled", "finalized"], "the hand is settled once");
}

#[test]
#[ignore = "waits on DT-02 seam request R1 (S3 owner): TableServer::open publishes the slot's opening_steps() financial tail (settled naming the recovered book, with its charge; credited) and the recovered balance"]
fn a_recovered_open_publishes_only_the_financial_tail_and_the_recovered_balance() {
    let RecoveredOpen {
        reopened,
        wallet,
        before,
        gross,
        book,
        ..
    } = recovered_open();
    let events = reopened["events"].as_array().expect("opening events");
    assert!(!events.iter().any(|event| matches!(
        event["kind"].as_str(),
        Some("accepted" | "dealt" | "turned" | "outcome_determined")
    )));
    assert!(
        wallet.available().0 > before,
        "backing both sides always returns some gross"
    );
    assert_eq!(
        reopened["state"]["balance"],
        wallet.available().0,
        "the opening balance must include the original payable's credit: {reopened}"
    );
    let financial: Vec<_> = events
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .filter(|kind| matches!(*kind, "settled" | "credited"))
        .collect();
    assert_eq!(financial, ["settled", "credited"], "{reopened}");
    let settled = events
        .iter()
        .find(|event| event["kind"] == "settled")
        .expect("one settled");
    assert_eq!(settled["gross"], gross, "{reopened}");
    assert_eq!(
        settled["net"],
        gross - 200,
        "the net counts the stakes the earlier session charged: {reopened}"
    );
    assert_eq!(
        settled["book_id"],
        book.0.to_string(),
        "the tail names the book it settles, which no round of this session accepted"
    );
}

#[test]
fn an_opaque_accepted_book_blocks_commit_without_another_deal_or_write() {
    let ledger = ledger();
    let wallet = wallet(&ledger);
    let request = economy::request(
        &BTreeMap::from([(Bet::Dragon, 100)]),
        Table::new(1).next_coup_shoe(),
    );
    assert!(matches!(
        wallet
            .commit(request, &economy::rules())
            .expect("opaque accepted"),
        Commitment::Accepted(_)
    ));
    assert!(matches!(
        wallet.dragon_recovery().expect("opaque recovery"),
        NativeRecovery::OpaqueUnresolved { .. }
    ));
    let before = ledger.journal();
    let mut game = opened(&ledger);
    assert!(
        game.opening().is_empty(),
        "an opaque right has no verified public shoe to advertise"
    );
    place(&mut game, "dragon", 1);
    let refusal = match game.commit() {
        Err(refusal) => refusal,
        Ok(_) => game.play().expect_err("opaque recovery blocks play"),
    };
    assert_eq!(refusal.rule, "recovery_required");
    assert_eq!(ledger.journal(), before);
}

#[test]
fn a_durable_settled_prefix_finishes_only_finalization_and_restores_the_shoe() {
    let ledger = ledger();
    let wallet = wallet(&ledger);
    let prepared = Table::new(902).prepare_continuation().expect("prepared");
    let request = economy::request(&BTreeMap::from([(Bet::Dragon, 100)]), prepared.quote_shoe());
    assert!(matches!(
        wallet
            .play_recoverable_dragon(request, prepared)
            .expect("settled"),
        Play::Settled { .. }
    ));
    let history = ledger.journal();
    let end = history
        .iter()
        .position(|row| row.event.kind() == "settled")
        .expect("settlement")
        + 1;
    let directory =
        std::env::temp_dir().join(format!("dragon-tiger-settled-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("test directory");
    let path = directory.join("owner.jsonl");
    std::fs::write(
        &path,
        craps_terminal::economy::journal::store::to_jsonl(&history[..end])
            .expect("settled journal prefix"),
    )
    .expect("prefix file");
    let owner =
        Economy::open(&path, ScriptedClock::at(UnixTime(NOW))).expect("durable settled reopen");
    *wallet.economy_mut() = owner;
    assert!(matches!(
        wallet.dragon_recovery().expect("settled recovery"),
        NativeRecovery::Recoverable {
            stage: NativeRecoveryStage::Settled,
            ..
        }
    ));
    let before = wallet.economy().history().expect("history").len();
    let mut game = opened(&ledger);
    assert_eq!(shoe(&mut game)["dealt"], 2);
    assert_eq!(
        game.previous_book(),
        PublicBook::from([("dragon".into(), 100)])
    );
    let owner = wallet.economy();
    let tail: Vec<_> = owner.history().expect("history")[before..]
        .iter()
        .map(|row| row.event.kind())
        .collect();
    assert_eq!(
        tail,
        ["finalized"],
        "already-settled gross is never credited twice"
    );
    drop(owner);
    drop(game);
    drop(wallet);
    drop(ledger);
    std::fs::remove_dir_all(directory).expect("remove test owner");
}

#[test]
fn stale_prepared_deal_errors_then_restores_the_latest_economy_continuation() {
    let ledger = ledger();
    let wallet = wallet(&ledger);
    let mut game = opened(&ledger);
    place(&mut game, "dragon", 1);
    // A second holder accepted the origin's first deal while the module still has its
    // original shoe. Direct seats are unbound, hence the empty game chance domain here.
    let table = Table::new(table_seed(&SEED, DEVELOPMENT, "", 0));
    let prepared = table
        .prepare_continuation()
        .expect("prepared external deal");
    let request = economy::request(&BTreeMap::from([(Bet::Dragon, 100)]), prepared.quote_shoe());
    assert!(matches!(
        wallet
            .play_recoverable_dragon(request, prepared)
            .expect("external deal"),
        Play::Settled { .. }
    ));
    let before = ledger.journal();
    game.commit().expect("stale commit staged");
    let refusal = refusal_of(game.play());
    assert_eq!(refusal.rule, "economy_error");
    assert_eq!(ledger.journal(), before, "stale acceptance writes nothing");
    game.release();
    // DT-21: the round refuses the stale quote, publishing the recovered shoe first.
    game.commit().expect("the recovery is staged for the round");
    let refused = game.play().expect("the refusal is the round's");
    assert!(
        matches!(
            refused.as_slice(),
            [Step::Shoe { view, .. }, .., Step::Refused(refusal)]
                if refusal.rule == "quote_changed" && view.remaining == 414
        ),
        "restored shoe requires a fresh quote: {refused:?}"
    );
    game.release();
    let recovered_request = game.quote_request().expect("requote recovered shoe");
    wallet
        .preview(&recovered_request, &economy::rules())
        .expect("recovered shoe quote");
    game.commit().expect("retry after requoting restored shoe");
    let steps = game.play().expect("recovered continuation can deal");
    let outcome = steps
        .iter()
        .find_map(|step| match step {
            Step::Outcome { outcome, .. } => Some(outcome),
            _ => None,
        })
        .expect("recovered outcome");
    assert_eq!(outcome["hand"], 2);
}

#[test]
fn admission_refusal_keeps_the_book_and_shoe_and_writes_nothing() {
    let ledger = ledger();
    let mut game = opened(&ledger);
    game.command(&GameCommand::SelectChip { value: 50_000 })
        .expect("large chip");
    place(&mut game, "suited_tie", 1);
    let book = game
        .commit()
        .expect("placement is allowed before economic admission");
    let before = ledger.journal();
    let view = shoe(&mut game);
    let steps = game.play().expect("admission refusal as a value");
    let refusal = steps
        .iter()
        .find_map(|step| match step {
            Step::Refused(refusal) => Some(refusal),
            _ => None,
        })
        .expect("large suited-tie book exceeds live admission room");
    assert!(
        refusal.reason.starts_with("Refused before the deal:"),
        "{refusal:?}"
    );
    assert!(refusal.reason.ends_with("chips stay on the table"));
    assert_eq!(ledger.journal(), before);
    assert_eq!(shoe(&mut game), view);
    game.release();
    assert_eq!(game.commit().expect("book preserved"), book);
    assert!(matches!(
        game.quote_request().expect("same running shoe").table,
        TableState::Shoe { .. }
    ));
}

#[test]
fn public_quotes_warn_before_admission_refusal_keeps_the_book_and_shoe() {
    let ledger = ledger();
    let journal = ledger.journal_handle();
    let mut games = GameRegistry::new();
    dragon_tiger::register(&mut games);
    let mut server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(ScriptedClock::at(UnixTime(NOW))),
    );
    run(
        &mut server,
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
    );
    run(&mut server, Command::SelectChip { value: 50_000 });
    let before = journal.envelopes();
    let tooltip = run(
        &mut server,
        Command::QuoteTarget {
            target: "suited_tie".into(),
        },
    );
    let target = &tooltip["ok"]["target"];
    assert!(
        target["admissibility"]["refused"].is_object(),
        "warn about the added large chip before placement: {tooltip}"
    );
    assert!(
        target["live_maximum"].as_i64().expect("live room") < 50_000,
        "{tooltip}"
    );
    let placed = run(
        &mut server,
        Command::Place {
            target: "suited_tie".into(),
            chips: 1,
        },
    );
    assert!(
        placed["ok"].is_object(),
        "the warning does not refuse placement: {placed}"
    );
    let book = placed["state"]["book"].clone();
    let shoe = placed["state"]["shoe"].clone();
    assert_eq!(book, json!({"suited_tie": 50_000}));
    let quote = run(&mut server, Command::Quote);
    let warning = &quote["ok"]["quote"]["admissibility"]["refused"];
    assert!(
        warning.is_object(),
        "the book quote serves the warning: {quote}"
    );
    let refused = run(&mut server, Command::Commit { quote_id: None });
    assert_eq!(refused["refused"]["rule"], warning["rule"], "{refused}");
    let reason = refused["refused"]["reason"]
        .as_str()
        .expect("refusal reason");
    assert!(
        reason.starts_with("Refused before the deal: ")
            && reason.ends_with(" · chips stay on the table"),
        "{refused}"
    );
    assert_eq!(refused["state"]["book"], book);
    assert_eq!(refused["state"]["shoe"], shoe);
    assert_eq!(
        journal.envelopes(),
        before,
        "quotes, placement and economic refusal write no economy event"
    );
}

#[test]
fn running_suited_tie_quotes_stay_unpriced_with_zero_edge_and_live_admission() {
    let ledger = ledger();
    let journal = ledger.journal_handle();
    let mut games = GameRegistry::new();
    dragon_tiger::register(&mut games);
    let mut server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(ScriptedClock::at(UnixTime(NOW))),
    );
    run(
        &mut server,
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
    );
    run(&mut server, Command::SelectChip { value: 100 });
    run(
        &mut server,
        Command::Place {
            target: "dragon".into(),
            chips: 1,
        },
    );
    let dealt = run(&mut server, Command::Commit { quote_id: None });
    assert!(dealt["ok"].is_object(), "{dealt}");
    assert_eq!(dealt["state"]["shoe"]["remaining"], 414);
    let before_running_quotes = journal.envelopes();
    let tooltip = run(
        &mut server,
        Command::QuoteTarget {
            target: "suited_tie".into(),
        },
    );
    let target = &tooltip["ok"]["target"];
    assert_eq!(target["cost"]["expected_cost"], "unpriced", "{tooltip}");
    assert_eq!(target["cost"]["credit"], "0", "{tooltip}");
    assert_eq!(target["admissibility"], json!({"ok": true}), "{tooltip}");
    let placed = run(
        &mut server,
        Command::Place {
            target: "suited_tie".into(),
            chips: 1,
        },
    );
    assert!(
        placed["ok"].is_object(),
        "running-shoe Suited Tie stays composable: {placed}"
    );
    let quote = run(&mut server, Command::Quote);
    assert_eq!(quote["ok"]["quote"]["expected_cost"], "unpriced", "{quote}");
    assert_eq!(quote["ok"]["quote"]["credit"], "0", "{quote}");
    assert_eq!(
        quote["ok"]["quote"]["admissibility"],
        json!({"ok": true}),
        "{quote}"
    );
    // The book's quote names the economy's codes (S4 follow-up, CR-BJ6 §3): no exact C
    // because only the fresh-shoe law exists, and why it earns no EDGE. The per-leg text
    // ("Suited Tie · not priced on a running shoe", "ties earn no EDGE") is the shell's to
    // render from them (G7/G8, DT-04).
    assert_eq!(
        quote["ok"]["quote"]["unpriced"], "remaining_shoe_law_open",
        "{quote}"
    );
    assert_ne!(
        quote["ok"]["quote"]["eligibility"]["status"], "earns",
        "{quote}"
    );
    assert!(
        quote["ok"]["quote"]["eligibility"]["reason"].is_string(),
        "{quote}"
    );
    assert_eq!(journal.envelopes(), before_running_quotes);
}

#[test]
fn tooltip_after_undo_uses_the_current_wallet_balance_instead_of_the_saved_table_balance() {
    let mut ledger = ledger();
    let mut game = opened(&ledger);
    game.command(&GameCommand::SelectChip { value: 500 })
        .expect("selected five-unit chip");
    place(&mut game, "dragon", 1);
    let withdrawn = ledger
        .account(DEVELOPMENT, AccountOp::Withdraw { amount: 99_900 })
        .expect("wallet withdrawal")
        .expect("withdrawal admitted");
    assert_eq!(withdrawn.available, 100);
    game.command(&GameCommand::Undo).expect("undo placement");
    let target = game.target_quote("dragon").expect("target quote");
    assert_eq!(target.stake, 0);
    assert_eq!(target.chip, 500);
    assert_eq!(target.room, 100);
    assert_eq!(
        target
            .added
            .expect_err("the current wallet cannot cover a five-unit chip")
            .rule,
        "insufficient_balance"
    );
}

/// A real `Unsettled` hand backing both sides: the game, its steps and the owed gross.
fn owed_hand(ledger: &LocalLedger, clock: &FailAfter) -> (DragonTiger, i64) {
    let mut game = opened(ledger);
    place(&mut game, "dragon", 1);
    place(&mut game, "tiger", 1);
    game.commit().expect("commit");
    clock.0.store(1, Ordering::SeqCst);
    let steps = game
        .play()
        .expect("accepted deal even when settlement fails");
    assert!(!steps
        .iter()
        .any(|step| matches!(step, Step::Settled { .. } | Step::Credited { .. })));
    let gross = steps
        .iter()
        .find_map(|step| match step {
            Step::Outcome { outcome, .. } => outcome["total"]["gross"].as_i64(),
            _ => None,
        })
        .expect("one public outcome with its gross");
    assert!(gross > 0, "backing both sides always returns some gross");
    (game, gross)
}

/// The held round's next commit (seam S2-recovery): `catch_up` settles the owed hand.
#[test]
fn an_owed_hand_caught_up_returns_its_financial_tail_and_disclosures() {
    let clock = FailAfter(Arc::new(AtomicI64::new(-1)));
    let ledger = LocalLedger::development(clock.clone(), SEED).expect("ledger");
    let wallet = wallet(&ledger);
    let (mut game, gross) = owed_hand(&ledger, &clock);
    let before = ledger.journal();
    let refusal = game
        .catch_up()
        .expect("the owed hand is held")
        .expect_err("settlement still fails");
    assert_eq!(refusal.rule, "payable_owed");
    assert_eq!(ledger.journal(), before, "a failed retry writes nothing");

    clock.0.store(-1, Ordering::SeqCst);
    let tail = game
        .catch_up()
        .expect("the owed hand is held")
        .expect("the economy settles the owed hand");
    let [Step::Settled {
        book_id,
        gross: settled,
        paid_now,
        queued,
        offset_ms: None,
    }, Step::Credited {
        available,
        offset_ms: None,
    }, Step::GameState { state, .. }] = tail.as_slice()
    else {
        unreachable!("settled, credited and the compose disclosures: {tail:?}")
    };
    assert!(state.get("compose").is_some(), "{state}");
    assert_eq!(*book_id, None, "the held round's own book");
    assert_eq!(*settled, gross);
    assert_eq!(paid_now + queued, gross);
    assert_eq!(*available, wallet.available().0);
    let kinds: Vec<_> = ledger.journal()[before.len()..]
        .iter()
        .map(|row| row.event.kind())
        .collect();
    assert_eq!(kinds, ["settled", "finalized"]);
    assert!(game.catch_up().is_none(), "a paid hand is settled once");
    place(&mut game, "dragon", 1);
}

#[test]
fn an_owed_hand_keeps_bets_closed_while_commit_and_deal_refuse_and_nothing_is_journaled() {
    let clock = FailAfter(Arc::new(AtomicI64::new(-1)));
    let ledger = LocalLedger::development(clock.clone(), SEED).expect("ledger");
    let wallet = wallet(&ledger);
    let (mut game, _gross) = owed_hand(&ledger, &clock);
    let before = ledger.journal();
    let available = wallet.available().0;
    for edit in [
        GameCommand::Place {
            target: "dragon".into(),
            chips: 1,
        },
        GameCommand::Rebet,
        GameCommand::SelectChip { value: 500 },
    ] {
        assert_eq!(
            game.command(&edit)
                .expect_err("the held round keeps bets closed")
                .rule,
            "bets_closed",
            "{edit:?}"
        );
    }
    let hover = game
        .target_quote("dragon")
        .expect("the hover reads the target");
    assert_eq!(
        hover.added.expect_err("no chip can be added").rule,
        "bets_closed"
    );
    assert_eq!(
        game.commit().expect_err("owed holds commit").rule,
        "payable_owed"
    );
    assert_eq!(
        game.play().expect_err("owed holds deal").rule,
        "payable_owed"
    );
    assert_eq!(ledger.journal(), before, "refusing writes nothing");
    assert_eq!(wallet.available().0, available, "no money moves");
}

#[test]
fn a_hand_committed_while_one_is_owed_is_refused_without_paying_the_owed_one() {
    let clock = FailAfter(Arc::new(AtomicI64::new(-1)));
    let ledger = LocalLedger::development(clock.clone(), SEED).expect("ledger");
    let (mut game, gross) = owed_hand(&ledger, &clock);
    clock.0.store(-1, Ordering::SeqCst);
    let before = ledger.journal();
    // The owed tail belongs to the round that dealt it (its `catch_up`), never to the next
    // hand's.
    assert_eq!(
        game.commit()
            .expect_err("an owed hand holds the commit")
            .rule,
        "payable_owed"
    );
    assert_eq!(
        game.play().expect_err("an owed hand holds the deal").rule,
        "payable_owed"
    );
    assert_eq!(ledger.journal(), before, "neither pays the owed hand");
    let tail = game
        .catch_up()
        .expect("the owed hand is held")
        .expect("the owed hand settles on its own");
    assert!(
        matches!(tail.as_slice(), [Step::Settled { gross: settled, .. }, Step::Credited { .. }, Step::GameState { .. }] if *settled == gross),
        "{tail:?}"
    );
}

#[test]
fn a_recovered_open_carries_the_book_gross_rows_and_balance_of_its_tail() {
    let clock = FailAfter(Arc::new(AtomicI64::new(-1)));
    let ledger = LocalLedger::development(clock.clone(), SEED).expect("ledger");
    let wallet = wallet(&ledger);
    let (game, gross) = owed_hand(&ledger, &clock);
    drop(game);
    clock.0.store(-1, Ordering::SeqCst);
    let mut recovered = opened(&ledger);
    let resumed = recovered
        .resumed()
        .expect("open settled the owed hand")
        .clone();
    assert_eq!(
        resumed.stakes,
        BTreeMap::from([(Bet::Dragon, 100), (Bet::Tiger, 100)])
    );
    assert_eq!(resumed.charge, 200);
    assert_eq!(resumed.gross, gross);
    assert_eq!(resumed.returns.values().sum::<i64>(), gross);
    assert_eq!(resumed.available, wallet.available().0);
    let steps = recovered.opening_steps();
    let named = Some(resumed.book.0.to_string());
    assert!(
        matches!(
            steps.as_slice(),
            [Step::Settled { book_id, gross: settled, .. }, Step::Credited { available, offset_ms: None }, Step::Shoe { .. }]
                if *settled == gross && *available == wallet.available().0 && *book_id == named
        ),
        "the tail names the recovered book, which no round of this table accepted: {steps:?}"
    );
    assert!(
        matches!(
            recovered.opening().as_slice(),
            [Step::Shoe { .. }, Step::GameState { .. }]
        ),
        "the shared opening takes only the shoe and the compose disclosures until seam request R1"
    );
    assert!(
        recovered.catch_up().is_none(),
        "a hand settled at open holds no round"
    );
    assert_eq!(
        recovered.previous_book(),
        PublicBook::from([("dragon".into(), 100), ("tiger".into(), 100)]),
        "REBET after a recovered reopen restores the recovered hand's book"
    );
}

#[test]
fn hand_numbers_outside_one_to_two_hundred_and_eight_are_invalid_outcomes() {
    use edge_table_server::games::dragon_tiger::round::hand_number;
    assert_eq!(hand_number(2).expect("first hand"), 1);
    assert_eq!(hand_number(416).expect("last hand of a shoe"), 208);
    for dealt in [0, 1, 418, usize::MAX] {
        assert_eq!(
            hand_number(dealt).expect_err("no such hand").rule,
            "invalid_outcome",
            "{dealt} cards dealt"
        );
    }
}

#[test]
fn an_accepted_hand_left_by_an_economy_error_is_never_paid_by_a_commit_that_cannot_publish_it() {
    let clock = FailAfter(Arc::new(AtomicI64::new(-1)));
    let ledger = LocalLedger::development(clock.clone(), SEED).expect("ledger");
    let wallet = wallet(&ledger);
    let mut game = opened(&ledger);
    place(&mut game, "dragon", 1);
    // The economy holds this module's exact staged deal accepted and unsettled, while the
    // module's own play saw only an economy error: the state an error after acceptance leaves.
    let table = Table::new(table_seed(&SEED, DEVELOPMENT, "", 0));
    let prepared = table
        .prepare_continuation()
        .expect("the module's staged deal");
    let request = economy::request(&BTreeMap::from([(Bet::Dragon, 100)]), prepared.quote_shoe());
    clock.0.store(1, Ordering::SeqCst);
    assert!(matches!(
        wallet
            .play_recoverable_dragon(request, prepared)
            .expect("accepted, settlement fails"),
        Play::Unsettled { .. }
    ));
    clock.0.store(-1, Ordering::SeqCst);
    game.commit().expect("commit staged");
    assert_eq!(refusal_of(game.play()).rule, "economy_error");
    game.release();

    let before = ledger.journal();
    let refusal = game
        .commit()
        .expect_err("a commit cannot publish the accepted hand's tail");
    assert_eq!(refusal.rule, "recovery_required");
    assert_eq!(
        ledger.journal(),
        before,
        "no money moves where its settled and credited cannot be published"
    );
    assert!(game.resumed().is_none());

    let reopened = opened(&ledger);
    let gross = reopened
        .resumed()
        .expect("reopening settles the hand")
        .gross;
    let steps = reopened.opening_steps();
    assert!(
        matches!(
            steps.as_slice(),
            [Step::Settled { gross: settled, .. }, Step::Credited { available, offset_ms: None }, Step::Shoe { .. }]
                if *settled == gross && *available == wallet.available().0
        ),
        "the reopened table carries the hand's settled and credited: {steps:?}"
    );
    let kinds: Vec<_> = ledger.journal()[before.len()..]
        .iter()
        .map(|row| row.event.kind())
        .collect();
    assert_eq!(kinds, ["settled", "finalized"]);
}

/// The seat's cross-game payable rule (seam spec "The table seat"; `TableSeat::settle_owed`):
/// another table's owed book is settled before a Dragon Tiger hand is dealt, and while it
/// cannot be, the hand is refused `payable_owed` with nothing journaled.
#[test]
fn another_tables_owed_book_is_settled_before_a_hand_else_payable_owed() {
    use craps_terminal::{
        american_roulette::{economy as roulette, rules::Bet as Spot},
        economy::units::Cents,
    };
    let settled = |journal: &[craps_terminal::economy::journal::events::Envelope]| {
        journal
            .iter()
            .filter(|envelope| matches!(envelope.event, EconomicEvent::Settled(_)))
            .count()
    };
    let clock = FailAfter(Arc::new(AtomicI64::new(-1)));
    let ledger = LocalLedger::development(clock.clone(), SEED).expect("ledger");
    let seat = ledger.seat(DEVELOPMENT).expect("development seat");
    let stakes = BTreeMap::from([(Spot::Red, 100)]);
    let (book, _) = seat
        .commit(roulette::request(&stakes), &roulette::rules())
        .expect("no refusal")
        .expect("the other table's book is accepted");
    clock.0.store(0, Ordering::SeqCst);
    let owed = seat.settle(book, Cents(200), None);
    assert!(
        matches!(owed.as_slice(), [Step::Credited { .. }]),
        "owed: {owed:?}"
    );

    let mut game = opened(&ledger);
    place(&mut game, "dragon", 1);
    game.commit().expect("the book is held for the deal");
    let before = ledger.journal();
    assert_eq!(
        game.play().expect_err("another table's book is owed").rule,
        "payable_owed"
    );
    assert_eq!(
        ledger.journal(),
        before,
        "nothing is journaled while it is owed"
    );

    clock.0.store(-1, Ordering::SeqCst);
    let steps = game
        .play()
        .expect("the owed book settles first, then the hand is dealt");
    assert!(
        steps
            .iter()
            .any(|step| matches!(step, Step::Outcome { .. })),
        "{steps:?}"
    );
    assert_eq!(
        settled(&ledger.journal()),
        settled(&before) + 2,
        "the other table's book and this hand both settle"
    );
    seat.settle_owed().expect("nothing is owed any more");
}

/// The refusal of a deal, whether returned or carried as the round's last step after the
/// balance a moved wallet leaves (DT-21).
fn refusal_of(played: Result<Vec<Step>, Refusal>) -> Refusal {
    match played {
        Err(refusal) => refusal,
        Ok(steps) => match steps.last() {
            Some(Step::Refused(refusal)) => {
                Refusal::new(&refusal.rule, refusal.reason.clone(), refusal.live_limit)
            }
            _ => unreachable!("the deal was not refused: {steps:?}"),
        },
    }
}
