//! BJ-21: Blackjack's native decision authority (`src/blackjack/rules*.rs`,
//! `src/economy/owner/blackjack.rs`, the economy lane's) as the Table Server reaches it. Codex
//! reviews c9892844 #1, 441c6358 #2/#3 and 304de235 found three native defects that would
//! break full play or the local ledger if a session could reach them:
//!
//! 1. a deal after undo refused as a changed private cursor (`Table::undo` keeps the phase);
//! 2. an invalid decision emitted to the owner, where its rejection is an `OwnerJournal` fault
//!    that halts admission for every table, and the bankroll the owner's replay freezes at the
//!    deal, which refuses a decision current funds would pay for;
//! 3. a decision debited against raw cash, so a Run's reservation can be spent.
//!
//! Each journey drives the Table Server's command grammar (the seam's style, as
//! `blackjack_decisions.rs`) and checks that the slot refuses before the owner is called: the
//! snapshot, the journal (every envelope), the account and the native table are unchanged, and
//! admission is live afterwards (the hand plays on and the next deal is accepted). The native
//! fixes themselves are drafted for the economy lane in
//! `.scratch/games-local/change-requests/CR-BJ7-blackjack-owner-decision-authority.md`.
//!
//! One account under two sessions (the Run, the deposit) is built the way the ledger allows
//! it: the development ledger serves its genesis account to the development identity, and its
//! first `seat_for` seats that identity on the same account.
use craps_terminal::{
    blackjack::rules::{Bet, Decision, Phase as TablePhase, Table},
    economy::clock::{ScriptedClock, UnixTime},
};
use edge_table_server::{
    backend::{
        local::{JournalHandle, LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    decide::{DecideArgs, RequestId},
    game::GameRegistry,
    projection::{Projector, ProjectorConfig},
    protocol::Phase,
    seat::{table_seed, TableSeat},
    server::{Command, Identity, ProjectArgs, TableServer},
};
use serde_json::Value;
use std::{cell::Cell, rc::Rc};

const GAME: &str = "blackjack";
const GENESIS: i64 = 1_792_000_000;
/// The presentation clock's start, Unix milliseconds.
const T0: u64 = 1_792_000_000_000;
/// The book every journey deals: one Main of 2.00 on spot 1 (the S4 fixture's book).
const CHIP: i64 = 100;
const CHIPS: u32 = 2;
const STAKE: i64 = CHIP * CHIPS as i64;
const MAIN: &str = "hand-1.main";

// The twin: the first table's private shoe, rebuilt from the seed (as blackjack_decisions.rs).

fn twin(seed: &[u8; 32]) -> Table {
    let mut table = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    table.balance = 1_000_000_000;
    table
        .place(0, Bet::Main, STAKE)
        .and_then(|()| table.deal())
        .and_then(|()| table.reveal_opening())
        .unwrap_or_else(|e| unreachable!("the twin deals: {e}"));
    table
}

fn seed_where(wanted: impl Fn(&mut Table) -> bool) -> [u8; 32] {
    for low in 0..=u8::MAX {
        for high in 0..=u8::MAX {
            let mut seed = [0x5a; 32];
            seed[0] = low;
            seed[1] = high;
            if wanted(&mut twin(&seed)) {
                return seed;
            }
        }
    }
    unreachable!("no seed in 65536 deals the wanted hand")
}

fn ace_up(table: &mut Table) -> bool {
    table.dealer[0].rank == 1
}

fn on_turn_no_ace(table: &mut Table) -> bool {
    !ace_up(table) && table.phase == TablePhase::Player
}

/// A pair (not aces, so each split hand is played) on its turn with no ace up.
fn pair(table: &mut Table) -> bool {
    on_turn_no_ace(table)
        && table.seats[0].hands[0].cards[0].rank != 1
        && table.can_decide(Decision::Split).is_ok()
}

// The sessions.

struct Session {
    server: TableServer,
    journal: JournalHandle,
    observer: Option<TableSeat>,
    requests: u32,
}

/// Every session's identity is the development identity.
fn identity() -> Identity {
    Identity {
        id: DEVELOPMENT,
        name: "dev".into(),
        label: "agent".into(),
    }
}

/// A Blackjack session and, on the same account, an American Roulette session that can hold
/// a Run (or move money) while a hand waits.
struct Shared {
    blackjack: Session,
    roulette: TableServer,
    /// The roulette table's presentation clock, kept with the session it drives.
    _now: Rc<Cell<u64>>,
}

impl Session {
    fn open(seed: [u8; 32]) -> Self {
        let clock = ScriptedClock::at(UnixTime(GENESIS));
        let mut ledger = LocalLedger::development(clock.clone(), seed)
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let seated = ledger
            .seat_for(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("seat: {e}"));
        let journal = ledger.journal_handle();
        let observer = seated.seat(DEVELOPMENT);
        let server = TableServer::new(
            Box::new(seated),
            GameRegistry::standard(),
            identity(),
            Box::new(clock),
        );
        Self::seated(server, journal, observer)
    }

    fn seated(server: TableServer, journal: JournalHandle, observer: Option<TableSeat>) -> Self {
        let mut session = Self {
            server,
            journal,
            observer,
            requests: 0,
        };
        let opened = session.run(Command::OpenTable { game: GAME.into() });
        assert!(opened["ok"].is_object(), "{opened}");
        session
    }

    fn run(&mut self, command: Command) -> Value {
        self.server.execute("test", command).to_json()
    }

    /// A seat on the session's ledger, to read the owner's record without deciding.
    fn observer(&mut self) -> TableSeat {
        self.observer
            .take()
            .unwrap_or_else(|| unreachable!("one observer per session"))
    }

    fn place(&mut self) -> Value {
        self.run(Command::SelectChip { value: CHIP });
        self.run(Command::Place {
            target: MAIN.into(),
            chips: CHIPS,
        })
    }

    /// Places the book and commits it.
    fn deal(&mut self) -> Value {
        let placed = self.place();
        assert!(placed["ok"].is_object(), "{placed}");
        self.run(Command::Commit { quote_id: None })
    }

    fn revision(&self) -> u32 {
        self.server.snapshot().offers_revision.unwrap_or_default()
    }

    fn offer(&self, action: &str) -> Option<Value> {
        self.server
            .snapshot()
            .offers
            .iter()
            .find(|offer| offer.action == action)
            .map(|offer| serde_json::to_value(offer).unwrap_or_default())
    }

    fn next_request(&mut self) -> RequestId {
        self.requests += 1;
        RequestId::parse(&format!("req-{}", self.requests)).unwrap_or_else(|e| unreachable!("{e}"))
    }

    fn decide(&mut self, action: &str) -> Value {
        let target = self
            .offer(action)
            .and_then(|offer| offer["target"].as_str().map(str::to_owned));
        let request = self.next_request();
        self.decide_with(action, target.as_deref(), self.revision(), request)
    }

    fn decide_with(
        &mut self,
        action: &str,
        target: Option<&str>,
        revision: u32,
        request: RequestId,
    ) -> Value {
        self.run(Command::Decide(DecideArgs {
            action: action.into(),
            target: target.map(Into::into),
            intent: self.server.snapshot().intent.unwrap_or_default(),
            revision,
            request,
        }))
    }

    /// Stands (and declines insurance) until the round settles.
    fn stand_out(&mut self) {
        for _ in 0..8 {
            if self.server.snapshot().phase != Phase::Deciding {
                return;
            }
            let action = if self.offer("no_insurance").is_some() {
                "no_insurance"
            } else {
                "stand"
            };
            let reply = self.decide(action);
            assert!(reply["ok"].is_object(), "{reply}");
        }
        unreachable!("the round settles within eight decisions")
    }

    fn account(&mut self) -> Value {
        let account = self.run(Command::Account);
        account["ok"]["account"].clone()
    }

    fn available(&mut self) -> i64 {
        self.account()["available"]
            .as_i64()
            .unwrap_or_else(|| unreachable!("no account"))
    }

    /// Withdraws down to `left` spendable.
    fn leave(&mut self, left: i64) {
        let free = self.available();
        let withdrawn = self.run(Command::Withdraw {
            amount: free - left,
        });
        assert!(withdrawn["ok"].is_object(), "{withdrawn}");
        assert_eq!(self.available(), left);
    }

    /// What a refusal must leave as it was.
    fn witness(&mut self) -> Witness {
        Witness {
            snapshot: serde_json::to_value(self.server.snapshot()).unwrap_or_default(),
            journal: self.journal.envelopes(),
            account: self.account(),
        }
    }

    /// `decide_with` refused by `rule` with nothing changed: no event, the same snapshot,
    /// every journal envelope and the account as they were.
    fn refused(&mut self, rule: &str, action: &str, target: Option<&str>, revision: u32) {
        let before = self.witness();
        let request = self.next_request();
        let reply = self.decide_with(action, target, revision, request);
        assert_eq!(
            reply["refused"]["rule"], rule,
            "{action} {target:?}: {reply}"
        );
        assert!(kinds(&reply).is_empty(), "{reply}");
        assert_eq!(
            self.witness(),
            before,
            "{action} {target:?} changed something"
        );
    }

    /// Admission is live: the next book deals (an `accepted` with its `committed`) and settles.
    fn deals_again(&mut self) {
        assert_ne!(self.server.snapshot().phase, Phase::Deciding);
        let dealt = self.deal();
        assert_eq!(
            kinds_of(&dealt, "accepted"),
            1,
            "admission is live: {dealt}"
        );
        self.stand_out();
        assert_eq!(self.server.snapshot().phase, Phase::Open);
    }
}

#[derive(Debug, PartialEq)]
struct Witness {
    snapshot: Value,
    journal: Vec<craps_terminal::economy::journal::events::Envelope>,
    account: Value,
}

impl Shared {
    fn open(seed: [u8; 32]) -> Self {
        let clock = ScriptedClock::at(UnixTime(GENESIS));
        let mut ledger = LocalLedger::development(clock.clone(), seed)
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let seated = ledger
            .seat_for(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("seat: {e}"));
        let journal = ledger.journal_handle();
        let observer = seated.seat(DEVELOPMENT);
        let blackjack = Session::seated(
            TableServer::new(
                Box::new(seated),
                GameRegistry::standard(),
                identity(),
                Box::new(clock.clone()),
            ),
            journal,
            observer,
        );
        let projector = Projector::spawn(ledger.quote_service(), ProjectorConfig::default())
            .unwrap_or_else(|e| unreachable!("projector: {e}"));
        let now = Rc::new(Cell::new(T0));
        let at = Rc::clone(&now);
        let mut roulette = TableServer::new(
            Box::new(ledger),
            GameRegistry::standard(),
            identity(),
            Box::new(clock),
        )
        .with_projection(projector, 600_000)
        .with_presentation_clock(Box::new(move || at.get()));
        let opened = roulette
            .execute(
                "test",
                Command::OpenTable {
                    game: "american-roulette".into(),
                },
            )
            .to_json();
        assert!(opened["ok"].is_object(), "{opened}");
        Self {
            blackjack,
            roulette,
            _now: now,
        }
    }

    fn roulette(&mut self, command: Command) -> Value {
        self.roulette.execute("test", command).to_json()
    }

    /// Commits a ×`runs` Run of 1.00 on red at the roulette table; its reservation.
    fn hold_run(&mut self, runs: u32) -> i64 {
        self.roulette(Command::SelectChip { value: 100 });
        let placed = self.roulette(Command::Place {
            target: "red".into(),
            chips: 1,
        });
        assert!(placed["ok"].is_object(), "{placed}");
        let projected = self.roulette(Command::Project(ProjectArgs { runs, book: None }));
        let projection_id = projected["ok"]["projection_id"]
            .as_str()
            .unwrap_or_else(|| unreachable!("no projection: {projected}"))
            .to_owned();
        let started = self.roulette(Command::Run {
            runs,
            projection_id,
        });
        assert!(started["ok"].is_object(), "{started}");
        let state = serde_json::to_value(self.roulette.snapshot()).unwrap_or_default();
        state["run"]["reserved"]
            .as_i64()
            .unwrap_or_else(|| unreachable!("a Run holds a reservation: {state}"))
    }
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn kinds_of(reply: &Value, kind: &str) -> usize {
    kinds(reply).iter().filter(|k| *k == kind).count()
}

// Journey 1: a deal after undo (codex c9892844 #1, 304de235 #2).

#[test]
fn a_deal_after_a_settled_hand_and_an_undone_placement_is_accepted_and_settles() {
    let mut session = Session::open(seed_where(on_turn_no_ace));
    let first = session.deal();
    assert_eq!(kinds_of(&first, "accepted"), 1, "{first}");
    session.stand_out();
    assert_eq!(session.server.snapshot().phase, Phase::Open);

    // Complete hand → place Main → undo → place Main → deal.
    assert!(session.place()["ok"].is_object());
    let undone = session.run(Command::Undo);
    assert!(undone["ok"].is_object(), "{undone}");
    let before = session.available();
    let dealt = session.deal();
    assert_eq!(kinds_of(&dealt, "accepted"), 1, "the second deal: {dealt}");
    assert_eq!(kinds_of(&dealt, "committed"), 1, "{dealt}");
    session.stand_out();
    assert_eq!(session.server.snapshot().phase, Phase::Open);
    assert!(
        session.available() >= before - STAKE,
        "the second hand settled on one stake"
    );

    // The same with the whole edit history: rebet → undo → rebet → double → undo → deal.
    for command in [Command::Rebet, Command::Undo, Command::Rebet] {
        let reply = session.run(command);
        assert!(reply["ok"].is_object(), "{reply}");
    }
    assert!(session.run(Command::Double)["ok"].is_object());
    assert!(session.run(Command::Undo)["ok"].is_object());
    let third = session.run(Command::Commit { quote_id: None });
    assert_eq!(kinds_of(&third, "accepted"), 1, "the third deal: {third}");
    session.stand_out();
    session.deals_again();
}

// Journey 2: no owner fault from a reachable decide (codex 441c6358 #2, c9892844 #2).

#[test]
fn a_double_split_or_insurance_beyond_the_balance_is_refused_before_the_owner_and_play_goes_on() {
    // Double: the stake and half of it left, so the double's stake is out of reach.
    let mut session = Session::open(seed_where(on_turn_no_ace));
    session.leave(STAKE + STAKE / 2);
    session.deal();
    let target = session
        .offer("double")
        .and_then(|o| o["target"].as_str().map(str::to_owned));
    session.refused(
        "insufficient_balance",
        "double",
        target.as_deref(),
        session.revision(),
    );
    session.stand_out();
    session.run(Command::Deposit { amount: 10 * STAKE });
    session.deals_again();

    // Split.
    let mut session = Session::open(seed_where(pair));
    session.leave(STAKE + STAKE / 2);
    session.deal();
    let target = session
        .offer("split")
        .and_then(|o| o["target"].as_str().map(str::to_owned));
    assert!(target.is_some(), "split is shown on a pair");
    session.refused(
        "insufficient_balance",
        "split",
        target.as_deref(),
        session.revision(),
    );
    session.stand_out();
    session.run(Command::Deposit { amount: 10 * STAKE });
    session.deals_again();

    // Insurance (half the Main): a quarter of the Main left after the deal.
    let mut session = Session::open(seed_where(ace_up));
    session.leave(STAKE + STAKE / 4);
    session.deal();
    assert!(
        session.offer("insurance").is_some(),
        "insurance is shown on an ace"
    );
    session.refused(
        "insufficient_balance",
        "insurance",
        None,
        session.revision(),
    );
    session.stand_out();
    session.run(Command::Deposit { amount: 10 * STAKE });
    session.deals_again();
}

#[test]
fn every_stake_adding_offer_fits_the_books_priced_room() {
    // The owner prices a Blackjack book's room at the table's worst case (three splits to four
    // hands, a double on each and insurance: 7·Main + ⌊Main/2⌋), so no sequence of offered
    // decisions can exceed it; the slot still checks it first. Split, then double each hand.
    let mut session = Session::open(seed_where(pair));
    session.deal();
    let mut taken = 0;
    for _ in 0..12 {
        if session.server.snapshot().phase != Phase::Deciding {
            break;
        }
        for offer in session.server.snapshot().offers.clone() {
            if let (Some(stake), Some(room)) = (offer.stake, offer.room) {
                assert!(stake <= room, "{offer:?} exceeds the room");
            }
        }
        let action = ["split", "double", "stand"]
            .into_iter()
            .find(|action| {
                session
                    .offer(action)
                    .is_some_and(|offer| offer["unavailable"].is_null())
            })
            .unwrap_or("stand");
        let reply = session.decide(action);
        assert!(reply["ok"].is_object(), "{action}: {reply}");
        taken += 1;
    }
    assert!(taken >= 2);
    session.deals_again();
}

#[test]
fn a_decision_on_a_finished_hand_or_a_finished_round_is_refused_and_admission_stays_live() {
    let mut session = Session::open(seed_where(pair));
    session.deal();
    assert!(session.decide("split")["ok"].is_object());
    // hand-1/1 stands: it is finished while hand-1/2 plays.
    let stood = session.decide("stand");
    assert!(stood["ok"].is_object(), "{stood}");
    assert_eq!(session.server.snapshot().phase, Phase::Deciding);
    let on_turn = session
        .offer("stand")
        .and_then(|o| o["target"].as_str().map(str::to_owned));
    assert_eq!(
        on_turn.as_deref(),
        Some("hand-1/2"),
        "the split hand plays next"
    );
    for action in ["hit", "stand", "double", "split"] {
        session.refused("not_offered", action, Some("hand-1/1"), session.revision());
    }
    session.stand_out();

    // The round is settled: every decision on its hands is refused.
    let last = session.revision();
    for (action, target) in [
        ("stand", "hand-1/2"),
        ("hit", "hand-1/1"),
        ("double", "hand-1/2"),
    ] {
        session.refused("no_round", action, Some(target), last);
    }
    session.refused("no_round", "insurance", None, last);
    session.deals_again();
}

#[test]
fn a_stale_or_replayed_request_is_refused_without_reaching_the_owner_and_admission_stays_live() {
    let mut session = Session::open(seed_where(on_turn_no_ace));
    session.deal();
    let target = session
        .offer("stand")
        .and_then(|o| o["target"].as_str().map(str::to_owned));
    let first = session.next_request();
    let revision = session.revision();
    // A stale revision.
    session.refused("stale_revision", "stand", target.as_deref(), revision + 1);
    // The request decided once; replayed with other arguments it conflicts.
    let stood = session.decide_with("stand", target.as_deref(), revision, first.clone());
    assert!(stood["ok"].is_object(), "{stood}");
    assert_eq!(
        session.server.snapshot().phase,
        Phase::Open,
        "the hand settled"
    );
    let before = session.witness();
    let replayed = session.decide_with("stand", target.as_deref(), revision, first.clone());
    assert!(
        kinds(&replayed).is_empty(),
        "a replay emits nothing: {replayed}"
    );
    assert_eq!(session.witness(), before, "a replay changes nothing");
    let conflict = session.decide_with("hit", target.as_deref(), revision, first.clone());
    assert_eq!(
        conflict["refused"]["rule"], "request_conflict",
        "{conflict}"
    );
    assert_eq!(session.witness(), before);

    // In the next round the old request and the old revision are refused before the owner.
    let dealt = session.deal();
    assert_eq!(kinds_of(&dealt, "accepted"), 1, "{dealt}");
    let before = session.witness();
    let reused = session.decide_with("stand", target.as_deref(), revision, first);
    assert!(reused["refused"].is_object(), "{reused}");
    assert!(kinds(&reused).is_empty(), "{reused}");
    assert_eq!(session.witness(), before);
    session.stand_out();
    session.deals_again();
}

#[test]
fn a_request_refused_no_round_before_the_deal_never_becomes_a_paid_decision_after_it() {
    // Codex review of 0f3d57ca #3: `decide(double, hand-1/1, revision 0, r1)` before any deal
    // is refused `no_round`; resent once the dealt hand offers that double, it must not be
    // applied: cards, wallet and journal unchanged.
    let mut session = Session::open(seed_where(on_turn_no_ace));
    let early = session.next_request();
    let target = Some("hand-1/1");
    for _ in 0..2 {
        let before = session.witness();
        let reply = session.decide_with("double", target, 0, early.clone());
        assert_eq!(reply["refused"]["rule"], "no_round", "{reply}");
        assert_eq!(session.witness(), before);
    }
    let dealt = session.deal();
    assert_eq!(kinds_of(&dealt, "accepted"), 1, "{dealt}");
    let offer = session
        .offer("double")
        .unwrap_or_else(|| unreachable!("double is shown"));
    assert_eq!(offer["target"].as_str(), target, "the same target: {offer}");
    assert!(offer["unavailable"].is_null(), "double is funded: {offer}");
    assert_eq!(session.revision(), 0);
    let before = session.witness();
    let resent = session.decide_with("double", target, 0, early);
    assert_eq!(resent["refused"]["rule"], "request_conflict", "{resent}");
    assert!(kinds(&resent).is_empty(), "{resent}");
    assert_eq!(session.witness(), before, "the resent request paid nothing");
    session.stand_out();
    session.deals_again();
}

/// A lawful path to Classic's worst case (insurance, three splits, a double on each of the
/// four hands): the moves, when the dealt table offers it.
fn maximum_exposure_path(table: &mut Table) -> Option<Vec<&'static str>> {
    if !ace_up(table) || table.phase != TablePhase::Insurance {
        return None;
    }
    table.decide(Decision::Insure).ok()?;
    let mut actions = vec!["insurance"];
    while table.phase == TablePhase::Player {
        let (word, decision) = if table.can_decide(Decision::Split).is_ok() {
            ("split", Decision::Split)
        } else {
            ("double", Decision::Double)
        };
        table.decide(decision).ok()?;
        actions.push(word);
        if actions.len() > 8 {
            return None;
        }
    }
    (table.seats[0].hands.len() == 4
        && table.seats[0]
            .hands
            .iter()
            .all(|hand| hand.stake == 2 * STAKE))
    .then_some(actions)
}

#[test]
fn the_lawful_maximum_exposure_fills_the_priced_room_exactly_and_nothing_goes_past_it() {
    // Codex review of 7920e20e: the slot's `contingent_room` refusal is unreachable under
    // Classic, because the owner prices a book's room at the table's worst case
    // (7·Main + ⌊Main/2⌋) and the native rules offer nothing past it. So the legal maximum is
    // played instead (folded in from the Codex standby's `21-codex`): every decision's
    // stake fits the room left, the full path spends the room exactly, a fifth hand is not
    // offered, and afterwards nothing more reaches the owner.
    let seed = seed_where(|table| maximum_exposure_path(table).is_some());
    let actions =
        maximum_exposure_path(&mut twin(&seed)).unwrap_or_else(|| unreachable!("the maximum path"));
    let mut session = Session::open(seed);
    let observer = session.observer();
    session.deal();
    let book = |observer: &TableSeat| {
        let economy = observer.wallet().economy();
        let (book, record) = economy
            .state()
            .books
            .iter()
            .next_back()
            .unwrap_or_else(|| unreachable!("the accepted book"));
        (*book, record.max_contingent_stake.0, record.added_stake.0)
    };
    let (id, maximum, _) = book(&observer);
    assert_eq!(maximum, 7 * STAKE + STAKE / 2, "Classic's priced room");
    let mut splits = 0;
    for action in actions {
        if splits == 3 && action == "double" {
            let target = session
                .offer("double")
                .and_then(|o| o["target"].as_str().map(str::to_owned));
            session.refused(
                "not_offered",
                "split",
                target.as_deref(),
                session.revision(),
            );
        }
        let (_, _, added) = book(&observer);
        let room = observer.wallet().contingent_room(id).0;
        assert_eq!(room, maximum - added, "the room left");
        let offer = session
            .offer(action)
            .unwrap_or_else(|| unreachable!("{action} is shown"));
        assert!(
            offer["stake"].as_i64().unwrap_or_default() <= room,
            "{offer} fits {room}"
        );
        let reply = session.decide(action);
        assert!(reply["ok"].is_object(), "{action}: {reply}");
        splits += u32::from(action == "split");
    }
    assert_eq!(splits, 3);
    assert_eq!(session.server.snapshot().phase, Phase::Open, "settled");
    assert_eq!(book(&observer).2, maximum, "the room is spent exactly");
    for (action, target) in [
        ("double", Some("hand-1/4")),
        ("split", Some("hand-1/4")),
        ("insurance", None),
    ] {
        session.refused("no_round", action, target, session.revision());
    }
    session.deals_again();
}

/// An ace up whose hand, once insurance is declined, can still double.
fn ace_then_double(table: &mut Table) -> bool {
    ace_up(table)
        && table.decide(Decision::DeclineInsurance).is_ok()
        && table.phase == TablePhase::Player
        && table.can_decide(Decision::Double).is_ok()
}

/// A pair whose first split hand can double.
fn pair_then_double(table: &mut Table) -> bool {
    pair(table)
        && table.decide(Decision::Split).is_ok()
        && table.phase == TablePhase::Player
        && table.can_decide(Decision::Double).is_ok()
}

#[test]
fn a_double_funded_only_after_the_deal_is_refused_before_the_owner_and_admission_stays_live() {
    // The owner replays every decision against the bankroll frozen at the deal (codex
    // c9892844 #2, 304de235 #1). One account in two sessions reaches it: money deposited at
    // the roulette table while the hand waits is spendable when the next offers are made, but
    // the owner's replay refuses a double it funds, and that rejection is an OwnerJournal
    // fault that halts admission. The slot must refuse it first.
    //
    // After insurance is declined: the deal leaves half a stake, the deposit lands while the
    // insurance question is open, and the hand's offers are made after it.
    let mut shared = Shared::open(seed_where(ace_then_double));
    shared.blackjack.leave(STAKE + STAKE / 2);
    let dealt = shared.blackjack.deal();
    assert_eq!(kinds_of(&dealt, "accepted"), 1, "{dealt}");
    let deposited = shared.roulette(Command::Deposit { amount: 2 * STAKE });
    assert!(deposited["ok"].is_object(), "{deposited}");
    let session = &mut shared.blackjack;
    assert!(
        session.available() >= STAKE,
        "the account can pay for a double now"
    );
    let declined = session.decide("no_insurance");
    assert!(declined["ok"].is_object(), "{declined}");
    funded_after_the_deal_is_refused(session);

    // After a split: the deal leaves one stake, the split spends it, the deposit lands before
    // the split and the first split hand's offers are made after it.
    let mut shared = Shared::open(seed_where(pair_then_double));
    shared.blackjack.leave(2 * STAKE);
    let dealt = shared.blackjack.deal();
    assert_eq!(kinds_of(&dealt, "accepted"), 1, "{dealt}");
    let deposited = shared.roulette(Command::Deposit { amount: 2 * STAKE });
    assert!(deposited["ok"].is_object(), "{deposited}");
    let session = &mut shared.blackjack;
    let split = session.decide("split");
    assert!(split["ok"].is_object(), "{split}");
    assert!(
        session.available() >= STAKE,
        "the account can pay for a double now"
    );
    funded_after_the_deal_is_refused(session);
}

/// The hand's double, which only money that arrived after the deal would fund, is shown
/// unavailable (or refused by the slot) with nothing changed, and play and admission go on.
fn funded_after_the_deal_is_refused(session: &mut Session) {
    let offer = session
        .offer("double")
        .unwrap_or_else(|| unreachable!("double is shown"));
    let target = offer["target"].as_str().map(str::to_owned);
    session.refused(
        "insufficient_balance",
        "double",
        target.as_deref(),
        session.revision(),
    );
    assert!(
        offer["unavailable"].is_string(),
        "shown with the owner's funding, not the account's: {offer}"
    );
    session.stand_out();
    session.deals_again();
}

// Journey 3: Run reservations (codex 441c6358 #3).

/// The reservation a ×10 Run of 1.00 on red holds on a fresh ledger.
fn run_reservation(seed: [u8; 32]) -> i64 {
    Shared::open(seed).hold_run(10)
}

#[test]
fn a_double_or_split_never_spends_cash_a_run_on_another_table_reserved() {
    for (seed, action) in [
        (seed_where(on_turn_no_ace), "double"),
        (seed_where(pair), "split"),
    ] {
        let reserved = run_reservation(seed);
        assert!(
            reserved >= STAKE,
            "the reservation would pay for the {action}"
        );
        let mut shared = Shared::open(seed);
        // After the deal exactly the Run's reservation is spendable, so the decision is on
        // offer; the Run committed then holds all of it. The account's cash still covers the
        // decision with the reservation in it, which is all the owner's debit checks.
        shared.blackjack.leave(STAKE + reserved);
        let dealt = shared.blackjack.deal();
        assert_eq!(kinds_of(&dealt, "accepted"), 1, "{dealt}");
        let session = &mut shared.blackjack;
        let offer = session
            .offer(action)
            .unwrap_or_else(|| unreachable!("{action} is shown"));
        assert!(
            offer["unavailable"].is_null(),
            "{action} is funded at the deal: {offer}"
        );
        assert_eq!(shared.hold_run(10), reserved);
        let session = &mut shared.blackjack;
        assert_eq!(session.available(), 0, "the Run holds every spendable cent");
        let target = offer["target"].as_str().map(str::to_owned);
        session.refused(
            "insufficient_balance",
            action,
            target.as_deref(),
            session.revision(),
        );
        let run = serde_json::to_value(shared.roulette.snapshot()).unwrap_or_default();
        assert_eq!(run["run"]["reserved"], reserved, "the reservation is whole");
        let stopped = shared.roulette(Command::StopRun);
        assert!(stopped["ok"].is_object(), "{stopped}");
        // Released, the same decision is paid exactly once (folded in from `21-codex`).
        let session = &mut shared.blackjack;
        let funded = session.decide(action);
        assert!(funded["ok"].is_object(), "{funded}");
        let added: Vec<&Value> = funded["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|event| event["kind"] == "stake_added")
            .collect();
        assert_eq!(added.len(), 1, "added once: {funded}");
        assert_eq!(added[0]["amount"], STAKE);
        assert_eq!(added[0]["stake_kind"], action);
        session.stand_out();
        session.deals_again();
    }
}
