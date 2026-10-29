//! BJ-08: Blackjack's Normal cadence on the server (spec "Cadence (server)"; grill Q149-Q160;
//! F12, F14), played in process through [`TableServer::execute`] on the seated local ledger.
//!
//! - The cadence table `TableInfo.cadence` carries: every reference beat with its band, kind and
//!   tolerance from `games/blackjack/validation/rea-20261021/cadence-bands.json`, EDGE's own
//!   beats labelled `edge`, Turbo pending (BJ-11), no Ultra.
//! - The order of the beats in every stage kind, and every code-constant and code-formula beat
//!   measured from the served `reveal_at` stamps inside its band widened by its tolerance.
//!   Derived end-to-end chains are reported, not asserted (F12).
//! - The shared fixture `web/src/games/blackjack/fixtures/server-stages.json`: the served
//!   stages of chosen rounds, which `server-stages.test.ts` plans with BJ-07's round plan and
//!   holds to the same times. Rewrite it with `BLESS_BLACKJACK_STAGES=1`.
//! - The canonical journal drops the stamps; replay is unchanged; no command waits for pace.
//!
//! Every round is chosen, not hoped for: a twin of the table's private shoe (the public
//! table-chance derivation, generation 0, and the rule crate's own `Table`) finds the seed
//! whose first deal is the situation a test needs.
use craps_terminal::{
    blackjack::rules::{score, Bet, Decision, Phase as TablePhase, Table},
    economy::clock::{ScriptedClock, UnixTime},
};
use edge_table_server::protocol::Rate;
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    decide::{DecideArgs, RequestId},
    game::GameRegistry,
    games::blackjack::cadence,
    protocol::Phase,
    seat::table_seed,
    server::{Command, Identity, TableServer},
    transcript::{self, canonical_journal},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const GAME: &str = "blackjack";
const GENESIS: i64 = 1_792_000_000;
/// The presentation clock the fixture's sessions run on: every anchor is this instant.
const ANCHOR: u64 = 1_700_000_000_000;
const BANDS: &str =
    include_str!("../../../games/blackjack/validation/rea-20261021/cadence-bands.json");
const FIXTURE_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../web/src/games/blackjack/fixtures/server-stages.json"
);

fn bands() -> Value {
    serde_json::from_str(BANDS).unwrap_or_else(|e| unreachable!("cadence-bands.json: {e}"))
}

/// The reference's Normal band of `beat`, as [low, high], and its tolerance.
fn band(beat: &str) -> ((u64, u64), u64) {
    band_at(beat, "normal_ms")
}

/// The reference's band of `beat` in its `column` (`normal_ms`, or `fast_ms`: Turbo is the
/// reference's Fast rule), as [low, high], and its tolerance.
fn band_at(beat: &str, column: &str) -> ((u64, u64), u64) {
    let all = bands();
    let entry = all["beats"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|b| b["beat"] == beat)
        .unwrap_or_else(|| unreachable!("no beat {beat}"))
        .clone();
    let values: Vec<u64> = match &entry[column] {
        Value::Array(list) => list.iter().filter_map(Value::as_u64).collect(),
        other => other.as_u64().into_iter().collect(),
    };
    let lo = values.iter().copied().min().unwrap_or_default();
    let hi = values.iter().copied().max().unwrap_or_default();
    let kind = entry["kind"].as_str().unwrap_or_default();
    let tolerance = all["tolerance_ms"][kind].as_u64().unwrap_or_default();
    ((lo, hi), tolerance)
}

/// `ms`, measured for `beat`, inside the reference's Normal band widened by its tolerance.
fn within(beat: &str, ms: u64, context: &str) {
    within_at(beat, ms, "normal_ms", context);
}

/// `ms`, measured for `beat`, inside the reference's band in `column` widened by its tolerance.
fn within_at(beat: &str, ms: u64, column: &str, context: &str) {
    let ((lo, hi), tolerance) = band_at(beat, column);
    assert!(
        ms + tolerance >= lo && ms <= hi + tolerance,
        "{beat}: {ms} ms outside [{lo}, {hi}] ± {tolerance} ({context})"
    );
}

// ---------------------------------------------------------------------------------------------
// The twin and the session.

type Book = &'static [(usize, Bet, i64)];

/// One spot, 2.00 on its Main.
const ONE: Book = &[(0, Bet::Main, 200)];
/// Five spots, 0.50 on each Main.
const FIVE: Book = &[
    (0, Bet::Main, 50),
    (1, Bet::Main, 50),
    (2, Bet::Main, 50),
    (3, Bet::Main, 50),
    (4, Bet::Main, 50),
];
/// Spot 3's Main with both side bets.
const SIDES: Book = &[
    (2, Bet::Main, 100),
    (2, Bet::PerfectPairs, 50),
    (2, Bet::TwentyOneThree, 50),
];

/// The twin of the first table at `seed`, `book` dealt.
fn twin(seed: &[u8; 32], book: Book) -> Table {
    let mut table = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    table.balance = 1_000_000_000;
    for &(seat, bet, amount) in book {
        table
            .place(seat, bet, amount)
            .unwrap_or_else(|e| unreachable!("the twin stakes: {e}"));
    }
    table
        .deal()
        .and_then(|()| table.reveal_opening())
        .unwrap_or_else(|e| unreachable!("the twin deals: {e}"));
    table
}

/// The first seed (bytes 0 and 1 varied) whose twin's first deal of `book` satisfies `wanted`.
fn seed_where(book: Book, wanted: impl Fn(&mut Table) -> bool) -> [u8; 32] {
    for low in 0..=u8::MAX {
        for high in 0..=u8::MAX {
            let mut seed = [0x3c; 32];
            seed[0] = low;
            seed[1] = high;
            if wanted(&mut twin(&seed, book)) {
                return seed;
            }
        }
    }
    unreachable!("no seed in 65536 deals the wanted hand")
}

fn ace_up(table: &Table) -> bool {
    table.dealer[0].rank == 1
}

fn ten(rank: u8) -> bool {
    rank == 1 || rank >= 10
}

fn on_turn(table: &Table) -> bool {
    !ace_up(table) && table.phase == TablePhase::Player
}

/// Plays `policy` on the twin until the players' turn is over; the dealer's draws, or `None`
/// if the policy was refused.
fn dealer_draws(table: &mut Table, policy: &dyn Fn(&Table) -> Decision) -> Option<usize> {
    while matches!(table.phase, TablePhase::Insurance | TablePhase::Player) {
        table.decide(policy(table)).ok()?;
    }
    if table.phase == TablePhase::Dealer {
        table.complete_dealer().ok()?;
    }
    Some(table.dealer.len().saturating_sub(2))
}

/// One served stage: what it was (`deal`, `insurance` or `decision`), the decision taken, and
/// the reply's events.
struct Served {
    kind: &'static str,
    action: Option<String>,
    target: Option<String>,
    anchor: u64,
    events: Vec<Value>,
}

struct Session {
    server: TableServer,
    requests: u32,
}

impl Session {
    /// A seated session on `seed`, Blackjack open, its presentation clock fixed at [`ANCHOR`].
    fn open(seed: [u8; 32]) -> Self {
        let clock = ScriptedClock::at(UnixTime(GENESIS));
        let mut ledger = LocalLedger::development(clock.clone(), seed)
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let seated = ledger
            .seat_for(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("seat: {e}"));
        let server = TableServer::new(
            Box::new(seated),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            Box::new(clock),
        )
        .with_presentation_clock(Box::new(|| ANCHOR));
        let mut session = Self {
            server,
            requests: 0,
        };
        let opened = session.run(Command::OpenTable { game: GAME.into() });
        assert!(opened["ok"].is_object(), "{opened}");
        session
    }

    /// [`Self::open`] with the session's Playback Rate set to `rate` before any round.
    fn at(seed: [u8; 32], rate: &str) -> Self {
        let mut session = Self::open(seed);
        if rate != "normal" {
            let set = session.run(Command::SetRate {
                rate: serde_json::from_value(json!(rate)).unwrap_or_else(|e| unreachable!("{e}")),
            });
            assert_eq!(set["ok"]["rate"], rate, "{set}");
        }
        session
    }

    fn run(&mut self, command: Command) -> Value {
        self.server.execute("test", command).to_json()
    }

    fn table(&self) -> Value {
        serde_json::to_value(self.server.snapshot()).unwrap_or_default()["table"].clone()
    }

    /// Places `book` and commits it: the deal stage.
    fn deal(&mut self, book: &[(usize, Bet, i64)]) -> Served {
        self.run(Command::Clear);
        for &(seat, bet, amount) in book {
            self.run(Command::SelectChip { value: amount });
            let target = format!("hand-{}.{}", seat + 1, bet_word(bet));
            let placed = self.run(Command::Place { target, chips: 1 });
            assert!(placed["ok"].is_object(), "{placed}");
        }
        let reply = self.run(Command::Commit { quote_id: None });
        assert!(reply["ok"].is_object(), "{reply}");
        Served {
            kind: "deal",
            action: None,
            target: None,
            anchor: at_of(&reply, "committed"),
            events: events(&reply),
        }
    }

    fn offer(&self, action: &str) -> Option<Value> {
        self.server
            .snapshot()
            .offers
            .iter()
            .find(|offer| offer.action == action && offer.unavailable.is_none())
            .map(|offer| serde_json::to_value(offer).unwrap_or_default())
    }

    fn decide(&mut self, action: &str) -> Served {
        let target = self
            .offer(action)
            .and_then(|offer| offer["target"].as_str().map(str::to_owned));
        self.requests += 1;
        let request = RequestId::parse(&format!("req-{}", self.requests))
            .unwrap_or_else(|e| unreachable!("{e}"));
        let revision = self.server.snapshot().offers_revision.unwrap_or_default();
        let reply = self.run(Command::Decide(DecideArgs {
            action: action.into(),
            target: target.clone(),
            intent: self.server.snapshot().intent.unwrap_or_default(),
            revision,
            request,
        }));
        assert!(reply["ok"].is_object(), "{action}: {reply}");
        let insurance = action == "insurance" || action == "no_insurance";
        Served {
            kind: if insurance { "insurance" } else { "decision" },
            action: Some(action.into()),
            target,
            anchor: at_of(&reply, "decided"),
            events: events(&reply),
        }
    }

    fn deciding(&self) -> bool {
        self.server.snapshot().phase == Phase::Deciding
    }

    /// Plays one round of `book` with `policy` (the offered actions to the action taken).
    fn round(&mut self, book: Book, policy: &dyn Fn(&[String]) -> String) -> Vec<Served> {
        let mut stages = vec![self.deal(book)];
        for _ in 0..16 {
            if !self.deciding() {
                break;
            }
            let offered: Vec<String> = self
                .server
                .snapshot()
                .offers
                .iter()
                .filter(|offer| offer.unavailable.is_none())
                .map(|offer| offer.action.clone())
                .collect();
            let action = policy(&offered);
            stages.push(self.decide(&action));
        }
        assert!(!self.deciding(), "the round settles");
        stages
    }
}

fn bet_word(bet: Bet) -> &'static str {
    match bet {
        Bet::Main => "main",
        Bet::PerfectPairs => "perfect-pairs",
        Bet::TwentyOneThree => "21-plus-3",
    }
}

fn events(reply: &Value) -> Vec<Value> {
    reply["events"].as_array().cloned().unwrap_or_default()
}

fn at_of(reply: &Value, kind: &str) -> u64 {
    events(reply)
        .iter()
        .find(|event| event["kind"] == kind)
        .and_then(|event| event["at"].as_u64())
        .unwrap_or_else(|| unreachable!("{kind}.at: {reply}"))
}

/// A policy that answers insurance `insure` and otherwise plays `first` once (if offered),
/// then stands.
fn policy(insure: bool, first: &'static str) -> impl Fn(&[String]) -> String {
    let used = std::cell::Cell::new(false);
    move |offered: &[String]| {
        let has = |action: &str| offered.iter().any(|a| a == action);
        if has("insurance") || has("no_insurance") {
            return if insure { "insurance" } else { "no_insurance" }.into();
        }
        if !used.get() && has(first) {
            used.set(true);
            return first.into();
        }
        "stand".into()
    }
}

/// The stages of the scenario named `name`, played at Normal on the seed its twin chose.
fn scenario(name: &str) -> (Book, Vec<Served>) {
    scenario_at(name, "normal")
}

/// The scenario named `name` played at Playback Rate `rate` (`normal` or `turbo`).
fn scenario_at(name: &str, rate: &str) -> (Book, Vec<Served>) {
    let stand = |_: &Table| Decision::Stand;
    match name {
        // One spot: a hit, then stand; the dealer draws at least once.
        "hit-then-dealer-draws" => {
            let seed = seed_where(ONE, |t| {
                let hit_once = std::cell::Cell::new(false);
                on_turn(t)
                    && score(&t.seats[0].hands[0].cards).0 <= 11
                    && dealer_draws(t, &|_| {
                        if hit_once.replace(true) {
                            Decision::Stand
                        } else {
                            Decision::Hit
                        }
                    })
                    .is_some_and(|draws| draws >= 1)
            });
            let mut session = Session::at(seed, rate);
            (ONE, session.round(ONE, &policy(false, "hit")))
        }
        // Five spots, each stands; the dealer draws twice or more.
        "five-spots" => {
            let seed = seed_where(FIVE, |t| {
                on_turn(t)
                    && t.seats.iter().all(|s| score(&s.hands[0].cards).0 < 21)
                    && dealer_draws(t, &stand).is_some_and(|draws| draws >= 2)
            });
            let mut session = Session::at(seed, rate);
            (FIVE, session.round(FIVE, &policy(false, "stand")))
        }
        // An ace up: insurance taken, no dealer blackjack, then stand.
        "insurance-taken" => {
            let seed = seed_where(ONE, |t| {
                ace_up(t) && score(&t.seats[0].hands[0].cards).0 < 21 && score(&t.dealer).0 != 21
            });
            let mut session = Session::at(seed, rate);
            (ONE, session.round(ONE, &policy(true, "stand")))
        }
        // An ace up: insurance declined, and the dealer has blackjack.
        "insurance-declined-dealer-blackjack" => {
            let seed = seed_where(ONE, |t| {
                ace_up(t) && score(&t.seats[0].hands[0].cards).0 < 21 && score(&t.dealer).0 == 21
            });
            let mut session = Session::at(seed, rate);
            (ONE, session.round(ONE, &policy(false, "stand")))
        }
        // A pair split, each hand stands.
        "split" => {
            let seed = seed_where(ONE, |t| {
                on_turn(t)
                    && t.can_decide(Decision::Split).is_ok()
                    && t.seats[0].hands[0].cards[0].rank != 1
            });
            let mut session = Session::at(seed, rate);
            (ONE, session.round(ONE, &policy(false, "split")))
        }
        // A double, its card turned across the hand; the dealer's turn follows.
        "double" => {
            let seed = seed_where(ONE, |t| {
                on_turn(t)
                    && t.can_decide(Decision::Double).is_ok()
                    && t.can_decide(Decision::Split).is_err()
            });
            let mut session = Session::at(seed, rate);
            (ONE, session.round(ONE, &policy(false, "double")))
        }
        // A ten up and the dealer's blackjack: the round settles in the deal; side bets show.
        "ten-up-blackjack-with-sides" => {
            let seed = seed_where(SIDES, |t| {
                ten(t.dealer[0].rank) && t.dealer[0].rank != 1 && score(&t.dealer).0 == 21
            });
            let mut session = Session::at(seed, rate);
            (SIDES, session.round(SIDES, &policy(false, "stand")))
        }
        // Side bets on a hand that stands.
        "sides-then-stand" => {
            let seed = seed_where(SIDES, |t| {
                on_turn(t) && score(&t.seats[2].hands[0].cards).0 < 21
            });
            let mut session = Session::at(seed, rate);
            (SIDES, session.round(SIDES, &policy(false, "stand")))
        }
        // Five spots stand round after round until a reshuffle lands inside a round.
        "reshuffle" => {
            let mut session = Session::at([0x3c; 32], rate);
            for _ in 0..80 {
                let stages = session.round(FIVE, &policy(false, "stand"));
                let fresh = stages.iter().any(|stage| {
                    stage
                        .events
                        .iter()
                        .any(|e| e["kind"] == "shoe" && e["view"]["shoe"] == 2)
                });
                if fresh {
                    return (FIVE, stages);
                }
            }
            unreachable!("no reshuffle in 80 five-spot rounds")
        }
        other => unreachable!("no scenario {other}"),
    }
}

const SCENARIOS: [&str; 9] = [
    "hit-then-dealer-draws",
    "five-spots",
    "insurance-taken",
    "insurance-declined-dealer-blackjack",
    "split",
    "double",
    "ten-up-blackjack-with-sides",
    "sides-then-stand",
    "reshuffle",
];

// ---------------------------------------------------------------------------------------------
// Reading a stage.

/// The stage's steps in order, as (kind, offset from the anchor if stamped, the event).
fn steps(stage: &Served) -> Vec<(String, Option<u64>, &Value)> {
    stage
        .events
        .iter()
        .map(|event| {
            (
                event["kind"].as_str().unwrap_or_default().to_owned(),
                event["reveal_at"].as_u64().map(|at| at - stage.anchor),
                event,
            )
        })
        .collect()
}

/// A step's place in ADR 0002's order within a stage: added stakes, the players' cards, their
/// game state, the offer; or the hole card, the dealer's cards, the game state, the outcome,
/// the settlement and the credit. The settled game state (BJ-03, G2) rides with the outcome.
fn rank(kind: &str, turned: bool, outcome: bool) -> Option<u8> {
    if outcome && kind == "game_state" {
        return Some(7);
    }
    Some(match (kind, turned) {
        ("stake_added", _) => 0,
        ("dealt" | "shoe", false) => 1,
        ("game_state", false) => 2,
        ("offered", _) => 3,
        ("turned", _) => 4,
        ("dealt" | "shoe", true) => 5,
        ("game_state", true) => 6,
        ("outcome_determined", _) => 7,
        ("settled", _) => 8,
        ("credited", _) => 9,
        _ => return None,
    })
}

fn assert_order(name: &str, stage: &Served) {
    let mut turned = false;
    let mut outcome = false;
    let mut last_rank = 0;
    let mut last_at = 0;
    let mut kinds = Vec::new();
    for (kind, at, _) in steps(stage) {
        turned |= kind == "turned";
        let Some(r) = rank(&kind, turned, outcome) else {
            continue;
        };
        outcome |= kind == "outcome_determined";
        kinds.push(kind.clone());
        assert!(
            r >= last_rank,
            "{name}/{}: {kind} out of order: {kinds:?}",
            stage.kind
        );
        last_rank = r;
        if let Some(at) = at {
            assert!(
                at >= last_at,
                "{name}/{}: {kind} at {at} before {last_at}: {kinds:?}",
                stage.kind
            );
            last_at = at;
        }
    }
    let offered = kinds.iter().any(|k| k == "offered");
    let settled = kinds.iter().any(|k| k == "settled");
    assert!(
        offered != settled,
        "{name}: an offer or a settlement ends the stage: {kinds:?}"
    );
    if settled {
        assert!(
            kinds.iter().any(|k| k == "turned"),
            "{name}: the hole card turns"
        );
        assert!(kinds.iter().any(|k| k == "outcome_determined"), "{name}");
    }
    // Every stamped kind is stamped, never before the anchor.
    for (kind, at, _) in steps(stage) {
        let stamped = matches!(
            kind.as_str(),
            "dealt" | "turned" | "shoe" | "game_state" | "outcome_determined"
        );
        assert_eq!(at.is_some(), stamped, "{name}: {kind} stamped: {at:?}");
    }
}

/// The flight beat of a card dealt to `spot` at `index`.
fn flight_beat(spot: &str, index: u64) -> String {
    if spot == "dealer" {
        match index {
            0 => "card_flight_dealer_up".into(),
            1 => "card_flight_dealer_hole".into(),
            _ => "dealer_draw_each".into(),
        }
    } else {
        let n: u64 = spot[5..6].parse().unwrap_or(1);
        format!("card_flight_seat{}", n - 1)
    }
}

/// Every beat a stage's stamps measure, as (beat, ms): each card's flight up to the next step
/// it is awaited by, and the pauses and camera moves before the hole card's turn and the
/// outcome.
fn measured(stage: &Served, moved: Option<&str>) -> Vec<(String, u64)> {
    let all = steps(stage);
    let mut out = Vec::new();
    let mut moved_done = false;
    for (i, (kind, at, event)) in all.iter().enumerate() {
        let Some(at) = *at else { continue };
        let next = all[i + 1..]
            .iter()
            .find(|(k, a, _)| a.is_some() && !(k == "shoe" && a == &Some(at)))
            .map(|(k, a, _)| (k.as_str(), a.unwrap_or_default()));
        if kind == "dealt" {
            let spot = event["spot"].as_str().unwrap_or_default();
            let index = event["index"].as_u64().unwrap_or_default();
            let Some((next_kind, next_at)) = next else {
                continue;
            };
            if !matches!(next_kind, "dealt" | "game_state" | "shoe") {
                continue;
            }
            let gap = next_at - at;
            if moved == Some(spot) && !moved_done {
                moved_done = true;
                out.push(("split_move".into(), gap));
                continue;
            }
            let beat = flight_beat(spot, index);
            if beat == "dealer_draw_each" {
                out.push((beat, gap));
            } else if next_kind != "shoe" {
                out.push(("shoe_nudge_per_card".into(), cadence::SHOE_NUDGE_MS));
                out.push((beat, gap - cadence::SHOE_NUDGE_MS));
            }
        }
        if kind == "turned" {
            if let Some(("dealt", next_at)) = next {
                out.push(("hole_and_pause".into(), next_at - at));
            }
        }
    }
    out
}

fn check_measured(name: &str, beats: &[(String, u64)]) {
    check_measured_at(name, beats, Rate::Normal);
}

/// Every measured beat inside the reference's band at `rate` (Turbo's: `fast_ms`).
fn check_measured_at(name: &str, beats: &[(String, u64)], rate: Rate) {
    let pace = cadence::pace(rate);
    let column = if rate == Rate::Turbo {
        "fast_ms"
    } else {
        "normal_ms"
    };
    let within = |beat: &str, ms: u64| within_at(beat, ms, column, name);
    for (beat, ms) in beats {
        match beat.as_str() {
            "split_move" => {
                within("split_lift_card", pace.split_lift);
                within("split_place_card", pace.split_place);
                within("split_hand_slide", pace.split_slide);
                assert_eq!(
                    *ms,
                    pace.split_lift + pace.split_place + pace.split_slide,
                    "{name}: the split's lift, place and slide"
                );
            }
            "hole_and_pause" => {
                within("hole_card_flip", pace.hole_turn);
                within("post_flip_pause", pace.post_turn_pause);
                assert_eq!(
                    *ms,
                    pace.hole_turn + pace.post_turn_pause,
                    "{name}: the hole card's turn and the pause after it"
                );
            }
            other => within(other, *ms),
        }
    }
}

fn find<'a>(stage: &'a Served, kind: &str) -> Option<(u64, &'a Value)> {
    steps(stage)
        .into_iter()
        .find(|(k, at, _)| k == kind && at.is_some())
        .map(|(_, at, event)| (at.unwrap_or_default(), event))
}

fn last<'a>(stage: &'a Served, kind: &str) -> Option<(u64, &'a Value)> {
    steps(stage)
        .into_iter()
        .rev()
        .find(|(k, at, _)| k == kind && at.is_some())
        .map(|(_, at, event)| (at.unwrap_or_default(), event))
}

// ---------------------------------------------------------------------------------------------
// The cadence table.

#[test]
fn the_table_carries_the_normal_beats_with_their_bands() {
    let session = Session::open([0x3c; 32]);
    let cadence = session.table()["cadence"].clone();
    let normal = cadence["rates"]["normal"]["local"]["beats"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(!normal.is_empty(), "{cadence}");
    assert!(
        cadence["rates"]["ultra"].is_null(),
        "Ultra is never offered"
    );
    let all = bands();
    let reference: Vec<&Value> = all["beats"].as_array().into_iter().flatten().collect();
    for beat in &normal {
        let name = beat["beat"].as_str().unwrap_or_default();
        if beat["source"] == "edge" {
            assert!(
                reference.iter().all(|b| b["beat"] != name),
                "{name} is the reference's, not EDGE's"
            );
            assert!(beat["ms"].as_u64().is_some(), "{name} is timed");
            continue;
        }
        let entry = reference
            .iter()
            .find(|b| b["beat"] == name)
            .unwrap_or_else(|| unreachable!("{name} is a reference beat"));
        assert_eq!(beat["kind"], entry["kind"], "{name}");
        let ((lo, hi), tolerance) = band(name);
        if entry["normal_ms"].is_null() {
            assert!(beat["band"].is_null() && beat["ms"].is_null(), "{name}");
            continue;
        }
        assert_eq!(beat["band"], json!([lo, hi]), "{name}");
        assert_eq!(beat["tolerance_ms"], tolerance, "{name}");
        if let Some(ms) = beat["ms"].as_u64() {
            within(name, ms, "the cadence table");
        } else {
            assert_eq!(
                entry["kind"], "derived-sum",
                "{name}: only sums are untimed"
            );
        }
    }
    // Every reference beat is served, except even money's (EDGE offers none, grill Q29-Q30).
    for entry in reference {
        let name = entry["beat"].as_str().unwrap_or_default();
        let served = normal.iter().any(|b| b["beat"] == name);
        assert_eq!(served, name != "even_money_chip_hold", "{name}");
    }
    // EDGE's own beats (spec "Cadence (server)").
    let edge = |name: &str| {
        normal
            .iter()
            .find(|b| b["beat"] == name && b["source"] == "edge")
            .and_then(|b| b["ms"].as_u64())
    };
    assert_eq!(edge("side_bet_markers"), Some(600));
    assert_eq!(edge("new_shoe_crossfade"), Some(400));
    assert_eq!(edge("hole_edge_on_hold"), Some(120));
}

#[test]
fn the_table_carries_turbo_as_the_reference_fast_rule() {
    let session = Session::open([0x3c; 32]);
    let rates = session.table()["cadence"]["rates"].clone();
    let normal = rates["normal"]["local"]["beats"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let turbo = rates["turbo"]["local"]["beats"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| unreachable!("Turbo is timed: {rates}"));
    assert!(rates["turbo"]["local"]["pending"].is_null(), "{rates}");
    // The same beats in the same order at both rates.
    let names = |beats: &[Value]| -> Vec<String> {
        beats
            .iter()
            .map(|b| b["beat"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    assert_eq!(names(&turbo), names(&normal));
    let all = bands();
    let reference: Vec<&Value> = all["beats"].as_array().into_iter().flatten().collect();
    for (fast, slow) in turbo.iter().zip(&normal) {
        let name = fast["beat"].as_str().unwrap_or_default();
        // Never longer than Normal.
        if let (Some(f), Some(n)) = (fast["ms"].as_u64(), slow["ms"].as_u64()) {
            assert!(f <= n, "{name}: Turbo {f} ms longer than Normal {n} ms");
        }
        assert_eq!(fast["source"], slow["source"], "{name}");
        if fast["source"] == "edge" {
            assert!(fast["ms"].as_u64().is_some(), "{name} is timed");
            continue;
        }
        let entry = reference
            .iter()
            .find(|b| b["beat"] == name)
            .unwrap_or_else(|| unreachable!("{name} is a reference beat"));
        if entry["fast_ms"].is_null() {
            assert!(fast["band"].is_null() && fast["ms"].is_null(), "{name}");
            continue;
        }
        let ((lo, hi), tolerance) = band_at(name, "fast_ms");
        assert_eq!(fast["band"], json!([lo, hi]), "{name}");
        assert_eq!(fast["tolerance_ms"], tolerance, "{name}");
        if let Some(ms) = fast["ms"].as_u64() {
            assert!(
                ms + tolerance >= lo && ms <= hi + tolerance,
                "{name}: Turbo {ms} ms outside [{lo}, {hi}] ± {tolerance}"
            );
        }
    }
    let edge = |name: &str| {
        turbo
            .iter()
            .find(|b| b["beat"] == name && b["source"] == "edge")
            .and_then(|b| b["ms"].as_u64())
    };
    // EDGE's beats halved (spec "Cadence (server)"); the hold, the wait, the nudge and the
    // dealer's face-up flight unchanged (REA §1).
    assert_eq!(edge("side_bet_markers"), Some(300));
    assert_eq!(edge("new_shoe_crossfade"), Some(200));
    assert_eq!(edge("hole_edge_on_hold"), Some(60));
    let ms = |beats: &[Value], name: &str| {
        beats
            .iter()
            .find(|b| b["beat"] == name)
            .and_then(|b| b["ms"].as_u64())
    };
    for same in [
        "result_hold",
        "post_collect_wait",
        "shoe_nudge_per_card",
        "card_flight_dealer_up",
        "dealer_draw_each",
    ] {
        assert_eq!(ms(&turbo, same), ms(&normal, same), "{same} unchanged");
    }
    assert_eq!(ms(&turbo, "pre_reveal_pause"), Some(0));
    assert_eq!(ms(&turbo, "post_flip_pause"), Some(0));
    assert_eq!(ms(&turbo, "post_payout_hold"), Some(60));
}

#[test]
fn turbo_is_offered_and_ultra_is_refused_with_the_shared_shoe() {
    let mut session = Session::open([0x3c; 32]);
    let rate =
        |word: &str| serde_json::from_value(json!(word)).unwrap_or_else(|e| unreachable!("{e}"));
    let reply = session.run(Command::SetRate {
        rate: rate("turbo"),
    });
    assert_eq!(reply["ok"]["rate"], "turbo", "{reply}");
    assert_eq!(session.server.snapshot().rate, rate("turbo"));
    let reply = session.run(Command::SetRate {
        rate: rate("ultra"),
    });
    assert_eq!(reply["refused"]["rule"], "rate_unavailable", "{reply}");
    // The listing's Runs reason, served whole (S3 R4, shared-server reconcile ca9c784).
    assert_eq!(
        reply["refused"]["reason"], "Runs unavailable · rounds share a shoe",
        "{reply}"
    );
    assert_eq!(
        session.server.snapshot().rate,
        rate("turbo"),
        "nothing changed"
    );
    let reply = session.run(Command::SetRate {
        rate: rate("normal"),
    });
    assert_eq!(reply["ok"]["rate"], "normal", "{reply}");
}

// ---------------------------------------------------------------------------------------------
// The stamps.

#[test]
fn every_stage_kind_keeps_its_order_and_its_beats_inside_their_bands() {
    for name in SCENARIOS {
        let (_, stages) = scenario(name);
        for stage in &stages {
            assert_order(name, stage);
            let moved = (stage.action.as_deref() == Some("split"))
                .then(|| {
                    steps(stage)
                        .into_iter()
                        .find(|(k, _, e)| k == "dealt" && e["index"] == 0)
                        .and_then(|(_, _, e)| e["spot"].as_str().map(str::to_owned))
                })
                .flatten();
            check_measured(name, &measured(stage, moved.as_deref()));
        }
    }
}

/// A stage's events without their stamps and anchors: what the round is, whatever its pace.
fn unstamped(stage: &Served) -> Vec<Value> {
    stage
        .events
        .iter()
        .map(|e| {
            let mut e = e.clone();
            if let Some(fields) = e.as_object_mut() {
                for drop in ["reveal_at", "at", "seq", "rate"] {
                    fields.remove(drop);
                }
            }
            e
        })
        .collect()
}

fn moved_hand(stage: &Served) -> Option<String> {
    (stage.action.as_deref() == Some("split"))
        .then(|| {
            steps(stage)
                .into_iter()
                .find(|(k, _, e)| k == "dealt" && e["index"] == 0)
                .and_then(|(_, _, e)| e["spot"].as_str().map(str::to_owned))
        })
        .flatten()
}

#[test]
fn turbo_keeps_the_order_its_beats_inside_the_fast_bands_and_never_runs_longer() {
    for name in SCENARIOS {
        let (_, normal) = scenario(name);
        let (_, turbo) = scenario_at(name, "turbo");
        assert_eq!(turbo.len(), normal.len(), "{name}: the same stages");
        assert_eq!(turbo[0].events[0]["kind"], "committed", "{name}");
        assert_eq!(turbo[0].events[0]["rate"], "turbo", "{name}");
        for (fast, slow) in turbo.iter().zip(&normal) {
            assert_eq!(unstamped(fast), unstamped(slow), "{name}: the same round");
            assert_order(name, fast);
            check_measured_at(
                name,
                &measured(fast, moved_hand(fast).as_deref()),
                Rate::Turbo,
            );
            let at = |stage: &Served| -> Vec<Option<u64>> {
                steps(stage).into_iter().map(|(_, at, _)| at).collect()
            };
            for ((kind, f), s) in steps(fast)
                .iter()
                .map(|(k, _, _)| k.clone())
                .zip(at(fast))
                .zip(at(slow))
            {
                if let (Some(f), Some(s)) = (f, s) {
                    assert!(
                        f <= s,
                        "{name}/{}: {kind} at {f} ms, Normal {s} ms",
                        fast.kind
                    );
                }
            }
        }
        // Somewhere in the round Turbo is strictly faster.
        let end = |stages: &[Served]| {
            stages
                .iter()
                .filter_map(|stage| steps(stage).into_iter().filter_map(|(_, at, _)| at).max())
                .sum::<u64>()
        };
        assert!(end(&turbo) < end(&normal), "{name}: Turbo is faster");
    }
}

#[test]
fn turbo_skips_the_reveal_pauses_and_halves_the_camera() {
    let (_, stages) = scenario_at("hit-then-dealer-draws", "turbo");
    let stand = stages.last().unwrap_or_else(|| unreachable!("a stand"));
    let (turned, _) = find(stand, "turned").unwrap_or_else(|| unreachable!("turned"));
    assert_eq!(
        turned,
        cadence::TURBO.camera_to_dealer,
        "no pause, then half the move"
    );
    assert_eq!(turned, 500);
    let (_, stages) = scenario_at("insurance-taken", "turbo");
    let first = steps(&stages[1])
        .into_iter()
        .find_map(|(_, at, _)| at)
        .unwrap_or_else(|| unreachable!("a stamp"));
    assert_eq!(first, 300 + 1_000, "half the chip, half the check line");
}

#[test]
fn the_five_spot_opening_at_turbo_lies_in_its_fast_derived_band() {
    let (_, stages) = scenario_at("five-spots", "turbo");
    let (total, _) = last(&stages[0], "game_state").unwrap_or_else(|| unreachable!("game_state"));
    within_at(
        "opening_deal_total_five_seats",
        total,
        "fast_ms",
        "Turbo's opening",
    );
}

/// Spec "Cadence (server)" and grill Q118: the seam hands no rate to a decision (seam Q96), so a
/// rate chosen mid-hand applies from the next round and the hand on the felt keeps its pace.
#[test]
fn a_rate_chosen_mid_hand_applies_from_the_next_round() {
    let (_, normal) = scenario("hit-then-dealer-draws");
    let seed = seed_where(ONE, |t| {
        let hit_once = std::cell::Cell::new(false);
        on_turn(t)
            && score(&t.seats[0].hands[0].cards).0 <= 11
            && dealer_draws(t, &|_| {
                if hit_once.replace(true) {
                    Decision::Stand
                } else {
                    Decision::Hit
                }
            })
            .is_some_and(|draws| draws >= 1)
    });
    let mut session = Session::open(seed);
    let deal = session.deal(ONE);
    assert!(session.deciding());
    let set = session.run(Command::SetRate { rate: Rate::Turbo });
    assert_eq!(set["ok"]["rate"], "turbo", "{set}");
    let changed: Vec<Value> = events(&set)
        .into_iter()
        .filter(|e| e["kind"] == "rate_changed")
        .collect();
    assert_eq!(changed.len(), 1, "{set}");
    assert_eq!(changed[0]["rate"], "turbo");
    assert!(session.deciding(), "the hand goes on");
    let hit = session.decide("hit");
    let stand = session.decide("stand");
    // The hand keeps Normal's stamps, stage for stage.
    for (played, reference) in [&deal, &hit, &stand].into_iter().zip(&normal) {
        let stamps = |stage: &Served| -> Vec<Option<u64>> {
            steps(stage).into_iter().map(|(_, at, _)| at).collect()
        };
        assert_eq!(stamps(played), stamps(reference), "{}", played.kind);
    }
    // The next round is committed and stamped at Turbo.
    let next = session.deal(ONE);
    assert_eq!(
        next.events
            .iter()
            .find(|e| e["kind"] == "committed")
            .map(|e| e["rate"].clone()),
        Some(json!("turbo"))
    );
    // The dealer's up card leaves after spot 1's nudge and its flight, halved at Turbo.
    let second = |stage: &Served| {
        steps(stage)
            .into_iter()
            .filter(|(k, _, _)| k == "dealt")
            .filter_map(|(_, at, _)| at)
            .nth(1)
            .unwrap_or_else(|| unreachable!("two cards"))
    };
    let seat0 = cadence::flight_beats()
        .into_iter()
        .find(|b| b.name == "card_flight_seat0")
        .unwrap_or_else(|| unreachable!("seat 0's flight"));
    assert_eq!(
        second(&normal[0]),
        cadence::SHOE_NUDGE_MS + seat0.ms.unwrap_or_default()
    );
    assert_eq!(
        second(&next),
        cadence::SHOE_NUDGE_MS + seat0.turbo_ms.unwrap_or_default()
    );
    assert!(second(&next) < second(&normal[0]));
}

#[test]
fn the_deal_starts_at_its_anchor_and_a_hit_draws_at_once() {
    let (_, stages) = scenario("hit-then-dealer-draws");
    let deal = &stages[0];
    assert_eq!(
        find(deal, "dealt").map(|(at, _)| at),
        Some(0),
        "the first card at the commit"
    );
    let hit = &stages[1];
    assert_eq!(hit.action.as_deref(), Some("hit"));
    // The camera is at the seat already: the card leaves the shoe at the decision.
    assert_eq!(find(hit, "dealt").map(|(at, _)| at), Some(0));
}

#[test]
fn the_reveal_pauses_moves_the_camera_turns_the_hole_card_and_flies_to_the_payout() {
    let (_, stages) = scenario("hit-then-dealer-draws");
    let stand = stages.last().unwrap_or_else(|| unreachable!("a stand"));
    assert_eq!(stand.action.as_deref(), Some("stand"));
    let (turned, _) = find(stand, "turned").unwrap_or_else(|| unreachable!("turned"));
    within("pre_reveal_pause", cadence::PRE_REVEAL_PAUSE_MS, "reveal");
    within("camera_to_dealer", cadence::CAMERA_TO_DEALER_MS, "reveal");
    assert_eq!(
        turned,
        cadence::PRE_REVEAL_PAUSE_MS + cadence::CAMERA_TO_DEALER_MS,
        "pause, then the camera from the seat to the dealer"
    );
    // The dealer's final state: the settled state that follows the outcome is not the anchor.
    let state = steps(stand)
        .into_iter()
        .take_while(|(kind, _, _)| kind != "outcome_determined")
        .filter(|(kind, _, _)| kind == "game_state")
        .filter_map(|(_, at, _)| at)
        .last()
        .unwrap_or_else(|| unreachable!("game_state"));
    let (outcome, _) = find(stand, "outcome_determined").unwrap_or_else(|| unreachable!("outcome"));
    within("camera_dealer_to_payout", outcome - state, "payout");
}

#[test]
fn insurance_holds_the_check_line_after_the_answer() {
    let (_, stages) = scenario("insurance-taken");
    let deal = &stages[0];
    let offered = steps(deal)
        .into_iter()
        .find(|(k, _, _)| k == "offered")
        .map(|(_, _, e)| e.clone())
        .unwrap_or_default();
    assert!(
        offered["offers"].to_string().contains("insurance"),
        "{offered}"
    );
    let answer = &stages[1];
    assert_eq!(answer.kind, "insurance");
    assert!(steps(answer).iter().any(|(k, _, _)| k == "stake_added"));
    within("chip_from_rack", cadence::CHIP_FROM_RACK_MS, "insurance");
    within(
        "dealer_peek_message_hold",
        cadence::CHECK_LINE_MS,
        "insurance",
    );
    let first = steps(answer)
        .into_iter()
        .find_map(|(_, at, _)| at)
        .unwrap_or_else(|| unreachable!("a stamp"));
    assert_eq!(first, cadence::CHIP_FROM_RACK_MS + cadence::CHECK_LINE_MS);

    let (_, stages) = scenario("insurance-declined-dealer-blackjack");
    let answer = &stages[1];
    assert_eq!(answer.action.as_deref(), Some("no_insurance"));
    let (turned, _) = find(answer, "turned").unwrap_or_else(|| unreachable!("turned"));
    // The check line, the pause, then the camera from the shared pose to the dealer.
    assert_eq!(
        turned,
        cadence::CHECK_LINE_MS + cadence::PRE_REVEAL_PAUSE_MS + cadence::CAMERA_TO_DEALER_MS
    );
}

#[test]
fn a_split_lifts_places_and_slides_before_its_two_draws() {
    let (_, stages) = scenario("split");
    let split = &stages[1];
    assert_eq!(split.action.as_deref(), Some("split"));
    let dealt: Vec<u64> = steps(split)
        .into_iter()
        .filter(|(k, _, _)| k == "dealt")
        .filter_map(|(_, at, _)| at)
        .collect();
    assert!(dealt.len() >= 3, "{dealt:?}");
    assert_eq!(
        dealt[0],
        cadence::CHIP_FROM_RACK_MS,
        "the split's stake moves first"
    );
    assert_eq!(
        dealt[1] - dealt[0],
        cadence::SPLIT_LIFT_MS + cadence::SPLIT_PLACE_MS + cadence::SPLIT_SLIDE_MS
    );
}

/// The payout stacks of a settled outcome, classified as BJ-07's `planStage` does: a hand that
/// wins (WIN, BLACKJACK), an insurance or a side bet that pays is a winning stack flown in one
/// by one; a push stays; everything else is swept to the rack together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stacks {
    winning: u64,
    swept: u64,
}

impl Stacks {
    /// The stacks the payout beat runs for: each winner, else one sweep, else none.
    fn stacks(self) -> u64 {
        if self.winning > 0 {
            self.winning
        } else {
            u64::from(self.swept > 0)
        }
    }
}

/// Reads the served outcome's `hands`, `sides` and `insurance` (`stage::outcome`). An outcome
/// carrying none of them is not Blackjack's served outcome and is refused (BJ-25 #3: the
/// chains read `results`, which the server never sends, and counted every round as no-win).
fn stacks(outcome: &Value) -> Stacks {
    let arrays = ["hands", "sides", "insurance"].map(|key| outcome[key].as_array());
    assert!(
        arrays.iter().any(Option::is_some),
        "an outcome without hands, sides or insurance: {outcome}"
    );
    let mut counted = Stacks {
        winning: 0,
        swept: 0,
    };
    for (key, lines) in ["hands", "sides", "insurance"].iter().zip(arrays) {
        for line in lines.into_iter().flatten() {
            match (key, line["result"].as_str()) {
                (_, Some("WIN")) | (&"hands", Some("BLACKJACK")) => counted.winning += 1,
                (&"hands", Some("PUSH")) => {}
                (_, Some(_)) => counted.swept += 1,
                (_, None) => unreachable!("a {key} line without a result: {line}"),
            }
        }
    }
    counted
}

/// The committed fixtures' stacks (`scenario`), as (winning, swept): the chains below are
/// timed from these.
const STACK_COUNTS: [(&str, u64, u64); 9] = [
    ("hit-then-dealer-draws", 0, 1),
    ("five-spots", 5, 0),
    ("insurance-taken", 0, 2),
    ("insurance-declined-dealer-blackjack", 0, 1),
    ("split", 2, 0),
    ("double", 0, 1),
    ("ten-up-blackjack-with-sides", 0, 3),
    ("sides-then-stand", 0, 3),
    ("reshuffle", 1, 4),
];

fn expected_stacks(name: &str) -> Stacks {
    let (_, winning, swept) = STACK_COUNTS
        .iter()
        .find(|(scenario, _, _)| *scenario == name)
        .copied()
        .unwrap_or_else(|| unreachable!("no stack count for {name}"));
    Stacks { winning, swept }
}

#[test]
fn the_stack_reader_refuses_an_outcome_without_hands_sides_or_insurance() {
    let refused = std::panic::catch_unwind(|| stacks(&json!({"results": [], "dealer": {}})));
    assert!(refused.is_err(), "the old `results` shape is refused");
    let read = stacks(&json!({
        "hands": [
            {"id": "hand-1/1", "result": "BLACKJACK"},
            {"id": "hand-2/1", "result": "PUSH"},
            {"id": "hand-3/1", "result": "BUST"},
        ],
        "sides": [{"target": "hand-1.pairs", "result": "WIN"}],
        "insurance": [{"spot": 3, "result": "LOSS"}],
    }));
    assert_eq!(
        read,
        Stacks {
            winning: 2,
            swept: 2
        }
    );
    assert_eq!(read.stacks(), 2);
    assert_eq!(stacks(&json!({"hands": [{"result": "LOSS"}]})).stacks(), 1);
    assert_eq!(stacks(&json!({"hands": [{"result": "PUSH"}]})).stacks(), 0);
}

#[test]
#[expect(
    clippy::print_stderr,
    reason = "F12: the derived chains are reported, not asserted"
)]
fn the_five_spot_opening_lies_in_its_derived_band_and_the_chains_are_reported() {
    let (_, stages) = scenario("five-spots");
    let deal = &stages[0];
    let (total, _) = last(deal, "game_state").unwrap_or_else(|| unreachable!("game_state"));
    let ((lo, hi), tolerance) = band("opening_deal_total_five_seats");
    eprintln!(
        "opening_deal_total_five_seats: EDGE {total} ms; reference [{lo}, {hi}] ± {tolerance}"
    );
    assert!(
        total + tolerance >= lo && total <= hi + tolerance,
        "five-spot opening {total} ms outside [{lo}, {hi}] ± {tolerance}"
    );
    let (_, one) = scenario("hit-then-dealer-draws");
    let (centre, _) = last(&one[0], "game_state").unwrap_or_else(|| unreachable!("game_state"));
    let ((lo, hi), tolerance) = band("opening_deal_total_centre_seat_only");
    eprintln!(
        "opening_deal_total_centre_seat_only (spot 1 here, not the centre): EDGE {centre} ms; \
         reference [{lo}, {hi}] ± {tolerance}"
    );
    // The derived chains from the last decision: the outcome's arrival and bets open, with
    // EDGE's payout (stacks one by one, the hold, the Result hold, the collect and its wait).
    let chains = &bands()["derived_round_chains"];
    for name in SCENARIOS {
        let (_, stages) = scenario(name);
        let Some(last_stage) = stages.last() else {
            continue;
        };
        let Some((outcome, event)) = find(last_stage, "outcome_determined") else {
            continue;
        };
        let draws = steps(last_stage)
            .iter()
            .filter(|(k, _, e)| {
                k == "dealt" && e["spot"] == "dealer" && e["index"].as_u64() >= Some(2)
            })
            .count();
        let counted = stacks(&event["outcome"]);
        assert_eq!(
            counted,
            expected_stacks(name),
            "{name}: winning and swept stacks"
        );
        let won = counted.winning;
        let stacks = counted.stacks();
        let result = outcome + stacks * cadence::PAYOUT_STACK_MS + cadence::POST_PAYOUT_HOLD_MS;
        let collect = cadence::RESULT_HOLD_MS
            + cadence::CARDS_GATHER_MS
            + cadence::STACK_TO_HOLDER_MS
            + cadence::POST_COLLECT_WAIT_MS;
        let key = format!(
            "normal_draws{}_{}",
            draws.min(2),
            if won > 0 { "win" } else { "nowin" }
        );
        eprintln!(
            "{name} ({} stage, {draws} dealer draws, {won} winning stacks): outcome at {outcome} \
             ms (reference resolved_to_result {}); Result at {result} ms; bets open {}-{} ms \
             (reference {})",
            last_stage.kind,
            chains[&key]["resolved_to_result_ms"],
            result + collect,
            result + collect + cadence::CARDS_GATHER_STAGGER_MS,
            chains[&key]["resolved_to_bets_open_ms"],
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The shared fixture.

/// A stage as the fixture keeps it: its kind, the decision, and its events with each stamp
/// as an offset from the anchor (`reveal_ms`), without sequence numbers, intents, quote IDs or
/// the shoe's unseen composition (bulk the plan never reads).
fn fixture_stage(stage: &Served) -> Value {
    let keep = [
        "committed",
        "dealt",
        "turned",
        "shoe",
        "stake_added",
        "game_state",
        "offered",
        "outcome_determined",
        "settled",
        "credited",
    ];
    let events: Vec<Value> = stage
        .events
        .iter()
        .filter(|e| keep.iter().any(|k| e["kind"] == *k))
        .map(|e| {
            let mut e = e.clone();
            if let Some(fields) = e.as_object_mut() {
                for drop in ["seq", "v", "intent", "at", "quote_id", "book_id"] {
                    fields.remove(drop);
                }
                if let Some(at) = fields.remove("reveal_at").and_then(|at| at.as_u64()) {
                    fields.insert("reveal_ms".into(), json!(at - stage.anchor));
                }
                if let Some(view) = fields.get_mut("view").and_then(Value::as_object_mut) {
                    view.remove("unseen");
                }
            }
            e
        })
        .collect();
    json!({
        "kind": stage.kind,
        "action": stage.action,
        "target": stage.target,
        "events": events,
    })
}

fn fixture_rounds(rate: &str) -> BTreeMap<&'static str, Value> {
    SCENARIOS
        .iter()
        .map(|&name| {
            let (book, stages) = scenario_at(name, rate);
            let book: BTreeMap<String, i64> = book
                .iter()
                .map(|&(seat, bet, amount)| {
                    (format!("hand-{}.{}", seat + 1, bet_word(bet)), amount)
                })
                .collect();
            (
                name,
                json!({
                    "book": book,
                    "stages": stages.iter().map(fixture_stage).collect::<Vec<_>>(),
                }),
            )
        })
        .collect()
}

fn fixture() -> Value {
    json!({
        "source": "crates/edge-table-server/tests/blackjack_cadence.rs (BJ-08, BJ-11): served \
                   stages of chosen rounds at Normal (rounds) and at Turbo (turbo_rounds); \
                   reveal_ms is each stamp's offset from its stage's anchor. Rewrite with \
                   BLESS_BLACKJACK_STAGES=1.",
        "cadence": Session::open([0x3c; 32]).table()["cadence"]["rates"]["normal"]["local"]["beats"],
        "turbo_cadence": Session::open([0x3c; 32]).table()["cadence"]["rates"]["turbo"]["local"]["beats"],
        "rounds": fixture_rounds("normal"),
        "turbo_rounds": fixture_rounds("turbo"),
    })
}

#[test]
fn the_shared_fixture_is_the_served_stages() {
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&fixture()).unwrap_or_default()
    );
    if std::env::var_os("BLESS_BLACKJACK_STAGES").is_some() {
        std::fs::write(FIXTURE_PATH, &text).unwrap_or_else(|e| unreachable!("write: {e}"));
    }
    let on_disk = std::fs::read_to_string(FIXTURE_PATH).unwrap_or_default();
    assert!(
        on_disk == text,
        "{FIXTURE_PATH} is stale: rerun with BLESS_BLACKJACK_STAGES=1"
    );
}

// ---------------------------------------------------------------------------------------------
// The journal and pace.

/// Whether `value` holds `key` anywhere.
fn keyed(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(k, v)| k == key || keyed(v, key)),
        Value::Array(items) => items.iter().any(|v| keyed(v, key)),
        _ => false,
    }
}

#[test]
fn the_canonical_journal_drops_the_stamps_and_replays_unchanged() {
    let seed = seed_where(ONE, |t| on_turn(t) && t.can_decide(Decision::Split).is_ok());
    let journal = |seed| {
        let mut session = Session::open(seed);
        session.round(ONE, &policy(false, "split"));
        session.round(ONE, &policy(false, "hit"));
        canonical_journal(session.server.transcript())
    };
    let one = journal(seed);
    assert_eq!(one, journal(seed), "two sessions, the same journal");
    let journal = json!(one);
    assert!(
        !keyed(&journal, "reveal_at"),
        "the stamps are presentation only"
    );
    assert!(!keyed(&journal, "at"), "nor the anchors");

    // The transcript replays, on the real presentation clock (other stamps), to the same
    // events but for the stamps.
    let mut session = Session::open(seed);
    session.round(ONE, &policy(false, "split"));
    let records = session.server.transcript().to_vec();
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let mut ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let seated = ledger
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("seat: {e}"));
    let mut replayed = TableServer::new(
        Box::new(seated),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    transcript::replay(&records, &mut replayed, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
}

#[test]
fn no_command_waits_for_the_reveal() {
    // The real presentation clock: every command lands while the last stage is still being
    // presented, and none is refused for pace.
    let seed = seed_where(ONE, on_turn_ref);
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let mut ledger =
        LocalLedger::development(clock.clone(), seed).unwrap_or_else(|e| unreachable!("{e}"));
    let seated = ledger
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let server = TableServer::new(
        Box::new(seated),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let mut session = Session {
        server,
        requests: 0,
    };
    session.run(Command::OpenTable { game: GAME.into() });
    for _ in 0..3 {
        let stages = session.round(ONE, &policy(false, "hit"));
        let last = stages.last().unwrap_or_else(|| unreachable!("a stage"));
        let (outcome, _) = find(last, "outcome_determined").unwrap_or_else(|| unreachable!("o"));
        assert!(
            outcome > 0,
            "the reveal is still running when the next round commits"
        );
    }
}

fn on_turn_ref(table: &mut Table) -> bool {
    on_turn(table)
}

// ---------------------------------------------------------------------------------------------
// Pace is presentation only (BJ-11).

/// A small deterministic generator (xorshift64*), so a failing case names its trial.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(n).unwrap_or(1)).unwrap_or_default()
    }
}

/// A random book: one to five spots, each with a Main, sometimes PAIRS or TRIO beside it.
fn random_book(rng: &mut Rng) -> Vec<(usize, Bet, i64)> {
    const CHIPS: [i64; 3] = [50, 100, 200];
    let mut spots: Vec<usize> = (0..5).collect();
    let mut book = Vec::new();
    for _ in 0..=rng.below(5) {
        let seat = spots.remove(rng.below(spots.len()));
        book.push((seat, Bet::Main, CHIPS[rng.below(3)]));
        for side in [Bet::PerfectPairs, Bet::TwentyOneThree] {
            if rng.below(3) == 0 {
                book.push((seat, side, 50));
            }
        }
    }
    book.sort_by_key(|&(seat, bet, _)| (seat, bet != Bet::Main));
    book
}

/// `value` without what pace may change: stamps, anchors, sequence numbers and the rate.
fn paceless(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| !["reveal_at", "at", "seq", "rate"].contains(&key.as_str()))
                .map(|(key, field)| (key.clone(), paceless(field)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(paceless).collect()),
        other => other.clone(),
    }
}

/// Plays `rounds` random rounds of trial `trial` at `rate`: every reply (the quote's
/// included) without its pace, the canonical journal without its pace, and the balance.
fn random_play(trial: u64, rate: &str, rounds: usize) -> (Vec<Value>, Vec<Value>, i64) {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (trial + 1).wrapping_mul(0x1000_0000_01b3));
    let mut seed = [0u8; 32];
    seed[..8].copy_from_slice(&rng.next().to_le_bytes());
    let mut session = Session::at(seed, rate);
    let mut replies = Vec::new();
    for _ in 0..rounds {
        let book = random_book(&mut rng);
        session.run(Command::Clear);
        for &(seat, bet, amount) in &book {
            session.run(Command::SelectChip { value: amount });
            let target = format!("hand-{}.{}", seat + 1, bet_word(bet));
            let placed = session.run(Command::Place { target, chips: 1 });
            assert!(placed["ok"].is_object(), "trial {trial}: {placed}");
        }
        replies.push(paceless(&session.run(Command::Quote)));
        // The economy may refuse a book (a variance limit): at both paces alike.
        let commit = session.run(Command::Commit { quote_id: None });
        replies.push(paceless(&commit));
        for _ in 0..24 {
            if !session.deciding() {
                break;
            }
            let offered: Vec<String> = session
                .server
                .snapshot()
                .offers
                .iter()
                .filter(|offer| offer.unavailable.is_none())
                .map(|offer| offer.action.clone())
                .collect();
            let action = offered[rng.below(offered.len())].clone();
            let stage = session.decide(&action);
            replies.push(paceless(
                &json!({ "action": action, "events": stage.events }),
            ));
        }
        assert!(!session.deciding(), "trial {trial}: the round settles");
    }
    let journal = canonical_journal(session.server.transcript())
        .iter()
        .filter(|entry| entry["command"]["set_rate"].is_null() && entry["command"] != "set_rate")
        .map(paceless)
        .collect();
    let balance = session.server.snapshot().balance;
    (replies, journal, balance)
}

#[test]
fn turbo_changes_no_quote_card_outcome_or_credit_over_random_books_and_decisions() {
    let trials: u64 = std::env::var("BLACKJACK_PACE_TRIALS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(24);
    let mut decisions = 0;
    let mut dealt = 0;
    for trial in 0..trials {
        let (normal, normal_journal, normal_balance) = random_play(trial, "normal", 3);
        let (turbo, turbo_journal, turbo_balance) = random_play(trial, "turbo", 3);
        assert_eq!(turbo.len(), normal.len(), "trial {trial}");
        for (n, (fast, slow)) in turbo.iter().zip(&normal).enumerate() {
            assert_eq!(fast, slow, "trial {trial}, reply {n}");
        }
        assert_eq!(turbo_journal, normal_journal, "trial {trial}: the journal");
        assert_eq!(turbo_balance, normal_balance, "trial {trial}: the credit");
        decisions += normal.iter().filter(|r| r["action"].is_string()).count();
        dealt += normal
            .iter()
            .filter(|r| r["ok"].is_object() && r["events"][0]["kind"] == "committed")
            .count();
    }
    assert!(
        dealt >= usize::try_from(trials).unwrap_or_default(),
        "{dealt} rounds dealt"
    );
    assert!(
        decisions >= usize::try_from(trials).unwrap_or_default(),
        "{decisions} decisions"
    );
}
