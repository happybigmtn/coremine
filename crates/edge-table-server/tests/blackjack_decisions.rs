//! Seam S4's acceptance on Blackjack (seam ticket 04, BJ ADRs 0001-0002, the typed-decisions
//! handoff): a hand that waits for the player, played in process through
//! [`TableServer::execute`] on the seated local ledger.
//!
//! Every hand is chosen, not hoped for: a twin of the table's private shoe is rebuilt from the
//! development seed with the public table-chance derivation ([`table_seed`], generation 0 for
//! the first table) and the rule crate's own `Table`, and [`seed_where`] scans seeds until the
//! twin's first deal is the situation a test needs (an ace up, a pair, a hand that can hit and
//! go on). The twin also names the hole card for the hidden-state probe.
//!
//! The expected stages and refusals are the fixture `crates/edge-table-server/fixtures/blackjack/s4-journeys.json`,
//! which S8's browser journeys read too.
//!
//! These tests compile now and are ignored until Blackjack's module is in its slot
//! (`src/games/blackjack/`): the core's deciding phase is green in `deciding_core.rs` and the
//! grammar in `decide_grammar.rs` / `decide_record.rs`.
#[path = "blackjack_support/hole_probe.rs"]
mod hole_probe;

use craps_terminal::{
    blackjack::rules::{score, Bet, Decision, Phase as TablePhase, Table},
    economy::clock::{ScriptedClock, UnixTime},
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    cards::{CardFamily, PublicCard},
    decide::{DecideArgs, RequestId},
    game::GameRegistry,
    protocol::Phase,
    seat::table_seed,
    server::{Command, Identity, TableServer},
    transcript::{self, canonical_journal},
};
use hole_probe::HoleProbe;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const GAME: &str = "blackjack";
const WAITS: &str = "S4: needs Blackjack's module in its slot (src/games/blackjack/module.rs)";
const FIXTURE: &str = include_str!("../fixtures/blackjack/s4-journeys.json");
const GENESIS: i64 = 1_792_000_000;
/// The development ledger on `seed`, at genesis capacity. The fixture's Main is 2.00: at
/// genesis A5 refuses a 10.00 Main (live limit 3.54) and A6 still binds near 3.20 after a
/// house donation, since a Main is priced with its contingent room (7 × Main).
fn ledger(clock: &ScriptedClock, seed: [u8; 32]) -> LocalLedger {
    LocalLedger::development(clock.clone(), seed).unwrap_or_else(|e| unreachable!("ledger: {e}"))
}
/// Blackjack's crate numbers its suits clubs first (seam S3, `blackjack_cards.rs`).
const FAMILY: CardFamily = CardFamily::CLUBS_DIAMONDS_HEARTS_SPADES;

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap_or_else(|e| unreachable!("fixture: {e}"))
}

fn stage(name: &str) -> Value {
    fixture()["stages"][name].clone()
}

fn stake() -> i64 {
    fixture()["book"]["stake"].as_i64().unwrap_or_default()
}

// The twin.

/// The twin of the first table's private shoe after the deal of the fixture's book.
fn twin(seed: &[u8; 32]) -> Table {
    let mut table = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    // The twin decides only which cards come; its money never limits a decision.
    table.balance = 1_000_000_000;
    let dealt = table
        .place(0, Bet::Main, stake())
        .and_then(|()| table.deal())
        .and_then(|()| table.reveal_opening());
    dealt.unwrap_or_else(|e| unreachable!("the twin deals: {e}"));
    table
}

/// The first seed (bytes 0 and 1 varied) whose twin's first deal satisfies `wanted`.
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

/// Spot 1's hand is on its turn and no ace is up: hit, stand and double are offered.
fn on_turn_no_ace(table: &mut Table) -> bool {
    !ace_up(table) && table.phase == TablePhase::Player
}

/// As [`on_turn_no_ace`], and a hit leaves the hand on its turn (below 21). It hits the
/// twin it is given.
fn hit_goes_on(table: &mut Table) -> bool {
    if !on_turn_no_ace(table) {
        return false;
    }
    table.decide(Decision::Hit).is_ok() && table.phase == TablePhase::Player
}

/// As [`on_turn_no_ace`], with a pair by value: split is offered.
fn pair(table: &mut Table) -> bool {
    on_turn_no_ace(table) && table.can_decide(Decision::Split).is_ok()
}

fn public(card: craps_terminal::blackjack::rules::Card) -> PublicCard {
    FAMILY
        .card(card.rank, card.suit)
        .unwrap_or_else(|| unreachable!("a card"))
}

// The session.

struct Session {
    server: TableServer,
    journal: JournalHandle,
    requests: u32,
    /// Every event, in order, as the stream carried it.
    stream: Vec<Value>,
}

impl Session {
    /// A seated session on `seed` with Blackjack open.
    fn open(seed: [u8; 32]) -> Self {
        let clock = ScriptedClock::at(UnixTime(GENESIS));
        let mut ledger = ledger(&clock, seed);
        let seated = ledger
            .seat_for(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("seat: {e}"));
        let journal = ledger.journal_handle();
        let server = TableServer::new(
            Box::new(seated),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            Box::new(clock.clone()),
        );
        let mut session = Self {
            server,
            journal,
            requests: 0,
            stream: Vec::new(),
        };
        let opened = session.run(Command::OpenTable { game: GAME.into() });
        assert!(opened["ok"].is_object(), "{opened}");
        session
    }

    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("test", command).to_json();
        self.stream
            .extend(reply["events"].as_array().into_iter().flatten().cloned());
        reply
    }

    /// Places the fixture's book and commits it: the deal stage.
    fn deal(&mut self) -> Value {
        let book = fixture()["book"].clone();
        self.run(Command::SelectChip {
            value: book["chip"].as_i64().unwrap_or_default(),
        });
        let placed = self.run(Command::Place {
            target: book["target"].as_str().unwrap_or_default().into(),
            chips: u32::try_from(book["chips"].as_u64().unwrap_or_default()).unwrap_or_default(),
        });
        assert!(placed["ok"].is_object(), "{placed}");
        self.run(Command::Commit { quote_id: None })
    }

    fn state(&self) -> Value {
        serde_json::to_value(self.server.snapshot()).unwrap_or_default()
    }

    fn revision(&self) -> u32 {
        self.server.snapshot().offers_revision.unwrap_or_default()
    }

    /// The offer of `action` the round shows now.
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

    /// Decides `action` on the offer the round shows for it, at the current revision.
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
        let intent = self.server.snapshot().intent.unwrap_or_default();
        self.run(Command::Decide(DecideArgs {
            action: action.into(),
            target: target.map(Into::into),
            intent,
            revision,
            request,
        }))
    }

    /// Stands on every offered hand until the round settles; the last reply.
    fn stand_out(&mut self) -> Value {
        let mut last = Value::Null;
        for _ in 0..8 {
            if self.server.snapshot().phase != Phase::Deciding {
                return last;
            }
            let action = if self.offer("no_insurance").is_some() {
                "no_insurance"
            } else {
                "stand"
            };
            last = self.decide(action);
            assert!(last["ok"].is_object(), "{last}");
        }
        unreachable!("the round settles within eight decisions")
    }

    fn available(&mut self) -> i64 {
        let account = self.run(Command::Account);
        account["ok"]["account"]["available"]
            .as_i64()
            .unwrap_or_else(|| unreachable!("account: {account}"))
    }
}

// Reading replies.

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// Whether `kinds` (less the stage's ignored kinds) follow the stage's pattern, where
/// `kind*` is a run of zero or more.
fn follows(kinds: &[String], stage: &Value) -> bool {
    fn walk(pattern: &[String], kinds: &[String]) -> bool {
        match pattern.split_first() {
            None => kinds.is_empty(),
            Some((head, rest)) => match head.strip_suffix('*') {
                Some(kind) => {
                    walk(rest, kinds)
                        || (kinds.first().is_some_and(|k| k == kind) && walk(pattern, &kinds[1..]))
                }
                None => kinds.first() == Some(head) && walk(rest, &kinds[1..]),
            },
        }
    }
    let ignore = strings(&stage["ignore"]);
    let kept: Vec<String> = kinds
        .iter()
        .filter(|kind| !ignore.contains(kind))
        .cloned()
        .collect();
    walk(&strings(&stage["kinds"]), &kept)
}

fn assert_stage(reply: &Value, name: &str) {
    let all = kinds(reply);
    assert!(follows(&all, &stage(name)), "{name}: {all:?}\n{reply}");
}

fn offered_actions(reply: &Value) -> Vec<String> {
    events_of(reply, "offered")
        .last()
        .map(|offered| {
            offered["offers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|offer| offer["unavailable"].is_null())
                .filter_map(|offer| offer["action"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Every stamp a reply's stage carries is at or after `anchor`.
fn assert_anchored(reply: &Value, anchor: u64) {
    for event in reply["events"].as_array().into_iter().flatten() {
        if let Some(at) = event["reveal_at"].as_u64() {
            assert!(at >= anchor, "{event} before its anchor {anchor}");
        }
    }
}

fn at_of(reply: &Value, kind: &str) -> u64 {
    events_of(reply, kind)
        .first()
        .and_then(|event| event["at"].as_u64())
        .unwrap_or_else(|| unreachable!("{kind}.at: {reply}"))
}

/// The settled round's net, gross less its stake, fees and added stakes.
fn assert_net(reply: &Value, stream: &[Value]) {
    let settled = events_of(reply, "settled")[0];
    let intent = &settled["intent"];
    let of = |kind: &str, field: &str| -> i64 {
        stream
            .iter()
            .filter(|event| event["kind"] == kind && event["intent"] == *intent)
            .filter_map(|event| event[field].as_i64())
            .sum()
    };
    let charged = of("accepted", "stake") + of("accepted", "fees") + of("stake_added", "amount");
    assert_eq!(
        settled["net"],
        settled["gross"].as_i64().unwrap_or_default() - charged
    );
}

// The journeys.

#[test]
fn main_on_spot_one_deals_four_with_the_hole_down_and_waits_for_hit_stand_or_double() {
    let seed = seed_where(hit_goes_on);
    let table = twin(&seed);
    let mut session = Session::open(seed);
    let before = session.available();
    let dealt = session.deal();
    assert_stage(&dealt, "deal_to_decision");
    let expected = stage("deal_to_decision");
    for (event, want) in events_of(&dealt, "dealt")
        .iter()
        .zip(expected["dealt"].as_array().into_iter().flatten())
    {
        assert_eq!(event["spot"], want[0], "{event}");
        assert_eq!(event["index"], want[1], "{event}");
        assert_eq!(event["card"].is_null(), want[2] == "down", "{event}");
    }
    let cards = &dealt["state"]["cards"];
    let hand = &table.seats[0].hands[0].cards;
    assert_eq!(
        cards["hand-1/1"],
        json!([public(hand[0]), public(hand[1])]),
        "the twin's cards"
    );
    assert_eq!(cards["dealer"], json!([public(table.dealer[0]), null]));
    assert_eq!(offered_actions(&dealt), strings(&expected["offers"]));
    assert_eq!(dealt["state"]["phase"], "deciding");
    assert_eq!(dealt["state"]["offers_revision"], expected["revision"]);
    assert_anchored(&dealt, at_of(&dealt, "committed"));
    assert_eq!(
        session.available(),
        before - stake(),
        "the deal debits the stake"
    );

    let hit = session.decide("hit");
    assert_stage(&hit, "hit_and_continue");
    assert_eq!(events_of(&hit, "decided")[0]["action"], "hit");
    assert_eq!(events_of(&hit, "decided")[0]["target"], "hand-1/1");
    assert_eq!(events_of(&hit, "dealt")[0]["spot"], "hand-1/1");
    assert_eq!(
        hit["state"]["offers_revision"],
        stage("hit_and_continue")["revision"]
    );
    assert_anchored(&hit, at_of(&hit, "decided"));

    let stood = session.decide("stand");
    assert_stage(&stood, "stand_to_settlement");
    let turned = events_of(&stood, "turned")[0];
    assert_eq!(turned["spot"], "dealer");
    assert_eq!(turned["index"], 1);
    assert_eq!(
        turned["card"],
        json!(public(table.dealer[1])),
        "the twin's hole card"
    );
    assert!(events_of(&stood, "dealt")
        .iter()
        .all(|event| event["spot"] == "dealer"));
    assert_anchored(&stood, at_of(&stood, "decided"));
    assert_net(&stood, &session.stream);
    let credited = events_of(&stood, "credited")[0]["balance"].clone();
    assert_eq!(
        credited,
        session.available(),
        "the balance is the economy's"
    );
    assert_eq!(stood["state"]["phase"], "open");
}

#[test]
fn double_adds_one_stake_of_its_kind_and_settles_in_the_same_call() {
    let mut session = Session::open(seed_where(on_turn_no_ace));
    session.deal();
    let before = session.available();
    let doubled = session.decide("double");
    assert_stage(&doubled, "double_to_settlement");
    let added = events_of(&doubled, "stake_added")[0];
    assert_eq!(
        added["stake_kind"],
        stage("double_to_settlement")["stake_kind"]
    );
    assert_eq!(added["amount"], stake());
    assert_eq!(
        added["book_id"],
        events_of(&json!({"events": session.stream}), "accepted")[0]["book_id"]
    );
    assert_net(&doubled, &session.stream);
    let gross = events_of(&doubled, "settled")[0]["gross"]
        .as_i64()
        .unwrap_or_default();
    assert_eq!(
        session.available(),
        before - stake() + gross,
        "one debit for the double"
    );
}

#[test]
fn split_adds_one_stake_and_makes_hand_two_without_renaming_hand_one() {
    let mut session = Session::open(seed_where(pair));
    let dealt = session.deal();
    assert!(
        offered_actions(&dealt).contains(&"split".to_owned()),
        "{dealt}"
    );
    let split = session.decide("split");
    assert_stage(&split, "split");
    let added = events_of(&split, "stake_added")[0];
    assert_eq!(added["stake_kind"], "split");
    assert_eq!(added["amount"], stake());
    let state = session.state();
    assert!(
        state["cards"]
            .get(stage("split")["new_hand"].as_str().unwrap_or_default())
            .is_some(),
        "{state}"
    );
    assert!(state["cards"].get("hand-1/1").is_some(), "{state}");
    let last = session.stand_out();
    assert_net(if last.is_null() { &split } else { &last }, &session.stream);
}

#[test]
fn a_double_the_balance_cannot_fund_is_refused_as_a_value_and_changes_nothing() {
    let mut session = Session::open(seed_where(on_turn_no_ace));
    // Leave the stake and half of it: the double's stake is out of reach.
    let free = session.available();
    let withdrawn = session.run(Command::Withdraw {
        amount: free - stake() - stake() / 2,
    });
    assert!(withdrawn["ok"].is_object(), "{withdrawn}");
    session.deal();
    let offer = session
        .offer("double")
        .unwrap_or_else(|| unreachable!("double is shown"));
    assert!(
        offer["unavailable"].is_string(),
        "shown with its reason: {offer}"
    );
    let snapshot = session.server.snapshot().clone();
    let records = session.journal.envelopes().len();
    let refused = session.decide("double");
    assert_eq!(
        refused["refused"]["rule"], "insufficient_balance",
        "{refused}"
    );
    assert!(kinds(&refused).is_empty(), "{refused}");
    assert_eq!(session.server.snapshot(), &snapshot);
    assert_eq!(
        session.journal.envelopes().len(),
        records,
        "the economy wrote nothing"
    );
    assert!(
        session.decide("stand")["ok"].is_object(),
        "the hand plays on"
    );
}

#[test]
fn insurance_is_offered_on_an_ace_up_and_taken_adds_half_the_main() {
    let seed = seed_where(ace_up);
    let mut session = Session::open(seed);
    let dealt = session.deal();
    assert_stage(&dealt, "insurance_offer");
    let expected = stage("insurance_offer");
    assert_eq!(offered_actions(&dealt), strings(&expected["offers"]));
    let insurance = session.offer("insurance").unwrap_or_default();
    assert!(
        insurance["target"].is_null(),
        "the whole table's question: {insurance}"
    );
    assert_eq!(insurance["stake"], expected["insurance_stake"]);
    let taken = session.decide("insurance");
    assert_stage(&taken, "insurance_taken");
    let added = events_of(&taken, "stake_added")[0];
    assert_eq!(added["stake_kind"], "insurance");
    assert_eq!(added["amount"], stage("insurance_taken")["amount"]);
    let last = session.stand_out();
    assert_net(if last.is_null() { &taken } else { &last }, &session.stream);
    assert!(canonical_text(&session).contains("\"insurance\""));
}

#[test]
fn no_insurance_is_journaled_and_adds_nothing() {
    let mut session = Session::open(seed_where(ace_up));
    session.deal();
    let declined = session.decide("no_insurance");
    assert_stage(&declined, "insurance_declined");
    assert_eq!(events_of(&declined, "decided")[0]["action"], "no_insurance");
    assert!(events_of(&declined, "decided")[0]["target"].is_null());
    session.stand_out();
    assert!(canonical_text(&session).contains("\"no_insurance\""));
}

#[test]
fn without_an_ace_up_insurance_is_never_offered() {
    let mut session = Session::open(seed_where(on_turn_no_ace));
    session.deal();
    session.stand_out();
    for event in session
        .stream
        .iter()
        .filter(|event| event["kind"] == "offered")
    {
        let text = event.to_string();
        assert!(!text.contains("insurance"), "{text}");
    }
}

#[test]
fn refused_decisions_and_moves_while_deciding_change_nothing() {
    let mut session = Session::open(seed_where(hit_goes_on));
    session.deal();
    session.decide("hit");
    for case in fixture()["refused_decisions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let revision = match case["revision"].as_str() {
            Some("previous") => session.revision() - 1,
            _ => session.revision(),
        };
        let snapshot = session.server.snapshot().clone();
        let records = session.journal.envelopes().len();
        let request = session.next_request();
        let refused = session.decide_with(
            case["action"].as_str().unwrap_or_default(),
            case["target"].as_str(),
            revision,
            request,
        );
        assert_eq!(
            refused["refused"]["rule"], case["rule"],
            "{}: {refused}",
            case["name"]
        );
        assert!(kinds(&refused).is_empty(), "{}", case["name"]);
        assert_eq!(session.server.snapshot(), &snapshot, "{}", case["name"]);
        assert_eq!(
            session.journal.envelopes().len(),
            records,
            "{}",
            case["name"]
        );
    }
    for case in fixture()["refusals_while_deciding"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let command: Command = serde_json::from_value(case["command"].clone())
            .unwrap_or_else(|e| unreachable!("{e}: {case}"));
        let refused = session.run(command);
        assert_eq!(refused["refused"]["rule"], case["rule"], "{refused}");
        assert_eq!(session.server.snapshot().phase, Phase::Deciding);
    }
}

#[test]
fn a_lost_reply_is_recovered_by_resending_the_request_and_the_owner_is_called_once() {
    let mut session = Session::open(seed_where(hit_goes_on));
    session.deal();
    let request = session.next_request();
    let revision = session.revision();
    let first = session.decide_with("hit", Some("hand-1/1"), revision, request.clone());
    let records = session.journal.envelopes().len();
    let head = session.server.snapshot().seq;
    let again = session.decide_with("hit", Some("hand-1/1"), revision, request.clone());
    assert_eq!(again["ok"], first["ok"]);
    assert!(kinds(&again).is_empty());
    assert_eq!(session.server.snapshot().seq, head);
    assert_eq!(
        session.journal.envelopes().len(),
        records,
        "one native decision"
    );
    let conflict = session.decide_with("stand", Some("hand-1/1"), revision + 1, request);
    assert_eq!(
        conflict["refused"]["rule"], "request_conflict",
        "{conflict}"
    );
}

/// BJ-25 #1: a decision built for one round, never sent, then delivered after that round
/// settled and the next was dealt. Target and revision restart every round (`hand-1/1`,
/// revision 0), so only the intent tells the rounds apart: the late request is refused
/// `stale_round` with no event, no journal record, no balance change and no snapshot change.
#[test]
fn a_decision_for_an_earlier_round_is_refused_stale_round_and_changes_nothing() {
    // The first seed whose second round offers DOUBLE on hand-1/1 at revision 0 (no ace up).
    let mut found = None;
    for low in 0..=u8::MAX {
        let mut seed = [0x3c; 32];
        seed[0] = low;
        let mut session = Session::open(seed);
        session.deal();
        if session.server.snapshot().phase != Phase::Deciding {
            continue;
        }
        let first = session.server.snapshot().intent;
        session.stand_out();
        session.deal();
        let second = session.server.snapshot().intent;
        let ready = session.server.snapshot().phase == Phase::Deciding
            && session.revision() == 0
            && session.offer("no_insurance").is_none()
            && session.offer("double").is_some_and(|offer| {
                offer["target"] == "hand-1/1" && offer.get("unavailable").is_none()
            });
        if ready {
            found = Some((seed, first, second));
            break;
        }
    }
    let (seed, first, second) =
        found.unwrap_or_else(|| unreachable!("a seed whose second hand doubles"));
    let (Some(first), Some(second)) = (first, second) else {
        unreachable!("both rounds carry an intent")
    };
    assert_ne!(first, second);

    // The same table again: the browser builds the late request in round one and never sends it.
    let mut session = Session::open(seed);
    session.deal();
    assert_eq!(session.server.snapshot().intent, Some(first));
    let late = DecideArgs {
        action: "double".into(),
        target: Some("hand-1/1".into()),
        intent: first,
        revision: 0,
        request: RequestId::parse("late").unwrap_or_else(|e| unreachable!("{e}")),
    };
    // The agent finishes round one and deals round two.
    for _ in 0..8 {
        if session.server.snapshot().phase != Phase::Deciding {
            break;
        }
        let action = if session.offer("no_insurance").is_some() {
            "no_insurance"
        } else {
            "stand"
        };
        let target = session
            .offer(action)
            .and_then(|offer| offer["target"].as_str().map(str::to_owned));
        let request = session.next_request();
        let reply = session
            .server
            .execute(
                "mcp",
                Command::Decide(DecideArgs {
                    action: action.into(),
                    target,
                    intent: first,
                    revision: session.revision(),
                    request,
                }),
            )
            .to_json();
        assert!(reply["ok"].is_object(), "{reply}");
    }
    session.deal();
    assert_eq!(session.server.snapshot().intent, Some(second));
    assert!(session.offer("double").is_some(), "round two offers double");

    let available = session.available();
    let snapshot = session.server.snapshot().clone();
    let records = session.journal.envelopes().len();
    let refused = session
        .server
        .execute("browser", Command::Decide(late))
        .to_json();
    assert_eq!(refused["refused"]["rule"], "stale_round", "{refused}");
    assert_eq!(
        refused["refused"]["reason"], "That decision was for an earlier hand",
        "{refused}"
    );
    assert!(kinds(&refused).is_empty(), "{refused}");
    assert_eq!(session.server.snapshot(), &snapshot);
    assert_eq!(session.journal.envelopes().len(), records);
    assert_eq!(session.available(), available);
    // Round two still takes its own double.
    let own = session.decide("double");
    assert!(own["ok"].is_object(), "{own}");
}

#[test]
fn the_hole_card_appears_nowhere_before_it_is_turned() {
    for (name, wanted) in [
        ("hit and stand", hit_goes_on as fn(&mut Table) -> bool),
        ("ace up", ace_up),
        ("pair", pair),
    ] {
        let seed = seed_where(wanted);
        let table = twin(&seed);
        let hole = public(table.dealer[1]);
        let mut session = Session::open(seed);
        let mut replies = vec![session.deal()];
        // BJ-26: split the pair where offered, so the probe sees a split's moved card.
        let splits = session.offer("split").is_some();
        assert!(splits || name != "pair", "{name}: split offered");
        if splits {
            replies.push(session.decide("split"));
        }
        while session.server.snapshot().phase == Phase::Deciding {
            let action = ["no_insurance", "stand"]
                .into_iter()
                .find(|action| session.offer(action).is_some())
                .unwrap_or("stand");
            replies.push(session.decide(action));
        }
        // BJ-23: the hole card's face may show before its turn only as another physical card
        // the events so far put face up; each reply's snapshot is held to that prefix.
        let mut probe = HoleProbe::new(hole);
        for reply in &replies {
            for event in reply["events"].as_array().into_iter().flatten() {
                probe
                    .event(event)
                    .unwrap_or_else(|leak| unreachable!("{name}: {leak}"));
            }
            probe
                .snapshot(&reply["state"])
                .unwrap_or_else(|leak| unreachable!("{name}: {leak}"));
        }
        assert!(probe.turned(), "{name}: the hole card is turned in the end");
        assert_eq!(
            probe.moves(),
            usize::from(splits),
            "{name}: the split's move is recognised"
        );
    }
}

/// The crate's score of the face-up cards at `spot`.
fn total_of(cards: &BTreeMap<String, Vec<Option<PublicCard>>>, spot: &str) -> u8 {
    let hand: Vec<craps_terminal::blackjack::rules::Card> = cards
        .get(spot)
        .into_iter()
        .flatten()
        .flatten()
        .map(|card| craps_terminal::blackjack::rules::Card {
            rank: card.rank.number(),
            suit: FAMILY.suit_index(card.suit),
        })
        .collect();
    score(&hand).0
}

fn canonical_text(session: &Session) -> String {
    serde_json::to_string(&canonical_journal(session.server.transcript())).unwrap_or_default()
}

/// A scripted session: hit below 12, else stand; insurance declined.
fn scripted(seed: [u8; 32]) -> Session {
    let mut session = Session::open(seed);
    for round in 0..3 {
        // Every round after the first is dealt from the same table: the continuation the
        // economy's owner replays.
        let dealt = session.deal();
        assert_eq!(
            events_of(&dealt, "accepted").len(),
            1,
            "round {round}: {dealt}"
        );
        while session.server.snapshot().phase == Phase::Deciding {
            let total = session
                .offer("stand")
                .and_then(|offer| offer["target"].as_str().map(str::to_owned))
                .map_or(21, |target| {
                    total_of(&session.server.snapshot().cards, &target)
                });
            let action = if session.offer("no_insurance").is_some() {
                "no_insurance"
            } else if total < 12 {
                "hit"
            } else {
                "stand"
            };
            let reply = session.decide(action);
            assert!(reply["ok"].is_object(), "{reply}");
        }
    }
    session
}

#[test]
fn two_sessions_on_one_seed_with_the_same_decisions_journal_the_same_and_replay() {
    let seed = seed_where(on_turn_no_ace);
    let one = scripted(seed);
    let two = scripted(seed);
    assert_eq!(
        canonical_journal(one.server.transcript()),
        canonical_journal(two.server.transcript())
    );
    assert_eq!(
        one.journal.envelopes(),
        two.journal.envelopes(),
        "the same economy journal"
    );

    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let mut ledger = ledger(&clock, seed);
    let seated = ledger
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let journal = ledger.journal_handle();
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
    transcript::replay(one.server.transcript(), &mut replayed, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(journal.envelopes(), one.journal.envelopes());
    assert_eq!(replayed.snapshot(), one.server.snapshot());
}

#[test]
#[ignore = "S4: needs restore_blackjack public on the owner (E1) to reopen a hand in flight"]
fn a_hand_in_flight_survives_a_restart_and_resumes_at_its_offers() {
    // S4: play to the deciding phase, drop the server, rebuild it on the same durable
    // ledger, open Blackjack: the snapshot shows the same cards (the hole still null), the
    // same offers at the same revision, and `decide(stand)` settles as it would have.
    let mut session = Session::open(seed_where(on_turn_no_ace));
    session.deal();
    unreachable!("{WAITS}: reopen needs E1");
}

#[test]
fn the_fixture_is_well_formed_and_names_the_vocabulary() {
    let fixture = fixture();
    let actions: Vec<String> = fixture["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|action| action["id"].as_str().map(str::to_owned))
        .collect();
    let words: Vec<String> = edge_table_server::games::blackjack::offers::Action::table_actions()
        .into_iter()
        .map(|action| action.id)
        .collect();
    assert_eq!(
        actions, words,
        "the fixture's actions are the module's vocabulary"
    );
    for (name, stage) in fixture["stages"].as_object().into_iter().flatten() {
        assert!(!strings(&stage["kinds"]).is_empty(), "{name}");
    }
    // The pattern reader itself.
    let stage = json!({"ignore": ["game_state"], "kinds": ["decided", "dealt*", "settled"]});
    let k = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert!(follows(&k(&["decided", "settled"]), &stage));
    assert!(follows(
        &k(&["decided", "game_state", "dealt", "dealt", "settled"]),
        &stage
    ));
    assert!(!follows(&k(&["decided", "turned", "settled"]), &stage));
    // Every refusal-while-deciding command parses as a Command.
    for case in fixture["refusals_while_deciding"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let parsed: Result<Command, _> = serde_json::from_value(case["command"].clone());
        assert!(parsed.is_ok(), "{case}");
    }
}

#[test]
fn the_twin_finds_every_situation_the_journeys_need() {
    for wanted in [
        hit_goes_on as fn(&mut Table) -> bool,
        on_turn_no_ace,
        pair,
        ace_up,
    ] {
        let seed = seed_where(wanted);
        let mut table = twin(&seed);
        assert_eq!(table.dealer.len(), 2);
        assert!(wanted(&mut table));
    }
}

/// A deal the opening cards decide (a natural with no ace up): the players' turn never
/// starts, so the deal itself settles (BJ ADR 0002).
fn decided_at_the_deal(table: &mut Table) -> bool {
    !ace_up(table) && table.phase == TablePhase::Dealer
}

#[test]
fn a_round_the_opening_decides_settles_in_the_deal_stage() {
    let mut session = Session::open(seed_where(decided_at_the_deal));
    let dealt = session.deal();
    let all = kinds(&dealt);
    let kept: Vec<&str> = all
        .iter()
        .map(String::as_str)
        .filter(|kind| *kind != "game_state" && *kind != "shoe")
        .collect();
    assert_eq!(
        kept[..6],
        ["committed", "accepted", "dealt", "dealt", "dealt", "dealt"],
        "{all:?}"
    );
    // The stage's shoe view (BJ-04) sits just before its last game state ahead of the outcome,
    // after every draw (BJ-08's order: the settled state follows the outcome).
    let outcome = all
        .iter()
        .position(|kind| kind == "outcome_determined")
        .unwrap_or(all.len());
    let last_state = all[..outcome].iter().rposition(|kind| kind == "game_state");
    let last_dealt = all
        .iter()
        .rposition(|kind| kind == "dealt" || kind == "turned");
    assert_eq!(
        last_state
            .and_then(|at| at.checked_sub(1))
            .map(|at| all[at].as_str()),
        Some("shoe"),
        "{all:?}"
    );
    assert!(last_dealt < last_state, "{all:?}");
    assert!(
        follows(
            &all,
            &json!({"ignore": ["game_state", "shoe"], "kinds": ["committed", "accepted", "dealt", "dealt", "dealt", "dealt", "turned", "dealt*", "outcome_determined", "settled", "credited"]})
        ),
        "{all:?}"
    );
    assert_net(&dealt, &session.stream);
    assert_eq!(dealt["state"]["phase"], "open");
}

#[test]
fn game_state_never_says_dealer_or_counts_the_hole_card_before_it_is_turned() {
    for wanted in [
        hit_goes_on as fn(&mut Table) -> bool,
        ace_up,
        decided_at_the_deal,
    ] {
        let seed = seed_where(wanted);
        let table = twin(&seed);
        let up = score(&[table.dealer[0]]).0;
        let mut session = Session::open(seed);
        session.deal();
        while session.server.snapshot().phase == Phase::Deciding {
            let action = if session.offer("no_insurance").is_some() {
                "no_insurance"
            } else {
                "stand"
            };
            session.decide(action);
        }
        let mut turned = false;
        for event in &session.stream {
            if event["kind"] == "turned" {
                turned = true;
            }
            if event["kind"] == "game_state" && !turned {
                let state = &event["state"];
                assert_ne!(state["stage"], "dealer", "G13: {event}");
                assert_eq!(state["dealer"]["total"], up, "the up card alone: {event}");
            }
        }
        assert!(turned);
    }
}

#[test]
fn the_identitys_table_carries_across_reopening_it_and_the_next_deal_is_accepted() {
    let mut session = Session::open(seed_where(on_turn_no_ace));
    session.deal();
    session.stand_out();
    let away = session.run(Command::OpenTable {
        game: "american-roulette".into(),
    });
    assert!(away["ok"].is_object(), "{away}");
    let back = session.run(Command::OpenTable { game: GAME.into() });
    assert!(back["ok"].is_object(), "{back}");
    let dealt = session.deal();
    assert_eq!(events_of(&dealt, "accepted").len(), 1, "{dealt}");
    session.stand_out();
    // Reopened from itself: the table the session leaves hands the shoe on.
    let again = session.run(Command::OpenTable { game: GAME.into() });
    assert!(again["ok"].is_object(), "{again}");
    let dealt = session.deal();
    assert_eq!(events_of(&dealt, "accepted").len(), 1, "{dealt}");
    session.stand_out();
    assert_eq!(session.server.snapshot().phase, Phase::Open);
}

#[test]
fn the_table_lists_its_actions_and_the_economys_reason_for_no_projection() {
    let session = Session::open(seed_where(on_turn_no_ace));
    let table =
        serde_json::to_value(session.server.snapshot()).unwrap_or_default()["table"].clone();
    let keys: Vec<(String, String)> = table["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            (
                a["id"].as_str().unwrap_or_default().to_owned(),
                a["key"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let expected: Vec<(String, String)> = fixture()["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            (
                a["id"].as_str().unwrap_or_default().to_owned(),
                a["key"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    assert_eq!(keys, expected);
    let registry = GameRegistry::standard();
    let listing = registry
        .listing(GAME)
        .unwrap_or_else(|| unreachable!("listed"));
    assert!(listing.available);
    assert!(!listing.projection.available);
    assert!(!listing.runs.available);
    let reason = listing.projection.reason.clone().unwrap_or_default();
    assert!(
        reason.contains("shoe"),
        "the economy's SharedShoe reason: {reason}"
    );
}

// The Codex review of 6e55d5b9 (S4's merge): BJ-22.

/// A public quote is priced on the shoe's unseen composition, which leaves the hole card out
/// while it is down: any digest or price of it would name the hole. While a round is in
/// flight neither `quote` nor `quote_target` answers, at every stage before `turned`.
#[test]
fn no_quote_answers_while_the_hole_card_is_down() {
    let probe = |session: &mut Session, name: &str| {
        for command in [
            Command::Quote,
            Command::QuoteTarget {
                target: "hand-1.main".into(),
            },
            Command::QuoteTarget {
                target: "hand-2.main".into(),
            },
        ] {
            let reply = session.run(command);
            assert_eq!(reply["refused"]["rule"], "bets_closed", "{name}: {reply}");
            assert!(
                reply["ok"].is_null(),
                "{name}: no quote while deciding: {reply}"
            );
        }
    };
    for (name, wanted) in [
        ("hit and stand", hit_goes_on as fn(&mut Table) -> bool),
        ("ace up", ace_up),
        ("pair", pair),
    ] {
        let mut session = Session::open(seed_where(wanted));
        // Before the deal the book quotes, so the refusal is the round's, not the table's.
        let book = fixture()["book"].clone();
        session.run(Command::SelectChip {
            value: book["chip"].as_i64().unwrap_or_default(),
        });
        session.run(Command::Place {
            target: "hand-1.main".into(),
            chips: 2,
        });
        let quoted = session.run(Command::Quote);
        assert!(quoted["ok"]["quote"]["quote_id"].is_string(), "{quoted}");
        session.run(Command::Clear);
        session.deal();
        let mut steps = 0;
        while session.server.snapshot().phase == Phase::Deciding {
            probe(&mut session, name);
            let action = ["no_insurance", "hit", "stand"]
                .into_iter()
                .find(|action| session.offer(action).is_some() && (*action != "hit" || steps == 0))
                .unwrap_or("stand");
            let reply = session.decide(action);
            assert!(reply["ok"].is_object(), "{name}: {reply}");
            steps += 1;
        }
        // Settled: the hole is turned and quoting reopens on the book rebet.
        let rebet = session.run(Command::Rebet);
        assert!(rebet["ok"].is_object(), "{name}: {rebet}");
        let quoted = session.run(Command::Quote);
        assert!(
            quoted["ok"]["quote"]["quote_id"].is_string(),
            "{name}: {quoted}"
        );
    }
}

/// The canonical decide entries' renumbered request IDs, in order.
fn canonical_requests(session: &Session) -> Vec<Value> {
    canonical_journal(session.server.transcript())
        .iter()
        .filter_map(|entry| entry.pointer("/command/decide/request").cloned())
        .collect()
}

/// The same hand decided with a hit, its retry, a conflicting reuse and a stand, under the
/// request IDs `spell` names.
fn decided_with(seed: [u8; 32], spell: impl Fn(u32) -> String) -> Session {
    let id = |n| RequestId::parse(&spell(n)).unwrap_or_else(|e| unreachable!("{e}"));
    let mut session = Session::open(seed);
    session.deal();
    let revision = session.revision();
    let hit = session.decide_with("hit", Some("hand-1/1"), revision, id(1));
    assert!(hit["ok"].is_object(), "{hit}");
    let retry = session.decide_with("hit", Some("hand-1/1"), revision, id(1));
    assert_eq!(retry["ok"], hit["ok"]);
    let conflict = session.decide_with("stand", Some("hand-1/1"), revision + 1, id(1));
    assert_eq!(
        conflict["refused"]["rule"], "request_conflict",
        "{conflict}"
    );
    let revision = session.revision();
    let stand = session.decide_with("stand", Some("hand-1/1"), revision, id(2));
    assert!(stand["ok"].is_object(), "{stand}");
    session
}

/// Each client mints its own request IDs: a browser's and an agent's spelling of the same
/// decisions journal the same, and a retry or a conflicting reuse still names its request.
#[test]
fn request_spellings_do_not_change_the_canonical_journal() {
    let seed = seed_where(hit_goes_on);
    let browser = decided_with(seed, |n| format!("browser-{n}"));
    let agent = decided_with(seed, |n| format!("agent-{}", 1000 - n));
    assert_eq!(canonical_text(&browser), canonical_text(&agent));
    assert_eq!(
        canonical_requests(&browser),
        vec![json!(1), json!(1), json!(1), json!(2)],
        "the retry and the conflict keep the first request's number"
    );
}

/// The book on the felt, as the session's snapshot shows it.
fn felt(session: &Session) -> Value {
    session.state()["book"].clone()
}

/// Undo restores only a book the balance can still stake: clear, withdraw all but a chip,
/// undo is refused, and the book and its undo history are unchanged.
#[test]
fn undo_refuses_a_book_the_balance_no_longer_covers_and_keeps_its_history() {
    let mut session = Session::open(seed_where(on_turn_no_ace));
    session.run(Command::SelectChip { value: 100 });
    let placed = session.run(Command::Place {
        target: "hand-1.main".into(),
        chips: 2,
    });
    assert!(placed["ok"].is_object(), "{placed}");
    let cleared = session.run(Command::Clear);
    assert!(cleared["ok"].is_object(), "{cleared}");
    let available = session.available();
    let leave = 100;
    let withdrawn = session.run(Command::Withdraw {
        amount: available - leave,
    });
    assert!(withdrawn["ok"].is_object(), "{withdrawn}");
    let before = felt(&session);
    let undone = session.run(Command::Undo);
    assert_eq!(
        undone["refused"]["rule"], "insufficient_balance",
        "{undone}"
    );
    assert_eq!(kinds(&undone), vec!["refused".to_owned()], "{undone}");
    assert_eq!(felt(&session), before, "the book is unchanged");
    // The history is unchanged too: with the balance back, the same undo is taken.
    let deposited = session.run(Command::Deposit {
        amount: available - leave,
    });
    assert!(deposited["ok"].is_object(), "{deposited}");
    let undone = session.run(Command::Undo);
    assert!(undone["ok"].is_object(), "{undone}");
    assert_eq!(felt(&session), json!({ "hand-1.main": 200 }));
}

/// Undo keeps the native table's 128 most recent books, the oldest evicted first.
#[test]
fn undo_keeps_at_most_the_native_128_books_and_the_most_recent_first() {
    let mut session = Session::open(seed_where(on_turn_no_ace));
    session.run(Command::SelectChip { value: 100 });
    for edit in 0..300 {
        let reply = if edit % 2 == 0 {
            session.run(Command::Place {
                target: "hand-1.main".into(),
                chips: 1,
            })
        } else {
            session.run(Command::Remove {
                target: "hand-1.main".into(),
            })
        };
        assert!(reply["ok"].is_object(), "edit {edit}: {reply}");
    }
    // The most recent edit was a remove: its undo puts the chip back.
    let undone = session.run(Command::Undo);
    assert!(undone["ok"].is_object(), "{undone}");
    assert_eq!(felt(&session), json!({ "hand-1.main": 100 }));
    let mut taken = 1;
    while session.run(Command::Undo)["ok"].is_object() {
        taken += 1;
        assert!(taken <= 300, "undo never ends");
    }
    assert_eq!(taken, 128);
}
