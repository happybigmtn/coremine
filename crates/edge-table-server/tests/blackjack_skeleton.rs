//! BJ-01: seam S4 accepted for Blackjack, through the real `edge-table-server` binary over
//! MCP (the stdio proxy) on the local ledger. Where `blackjack_decisions.rs` proves S4 in
//! process on one spot, these journeys play two spots (1 and 3) on a served table and check
//! the Blackjack workflow's own decisions: ADR 0001's identifiers, grill Q98's deal order,
//! insurance's summed stake (Q101), the settle-in-the-fixing-call rule (ADR 0002), G2's stake
//! sources, G13 and the hole-card probe (Q100), `not_offered` for `cash_out` and a stale hand
//! (Q106), and parity, replay and the economy's balance.
//!
//! Every hand is chosen, not hoped for: the server is started on a seed file, and a twin of
//! its first table's shoe (the public table-chance derivation, generation 0, and the rule
//! crate's own `Table`) is scanned until its first two-spot deal is the situation a journey
//! needs. The twin also names the hole card for the probe.
#[path = "blackjack_support/hole_probe.rs"]
mod hole_probe;
mod support;

use craps_terminal::blackjack::rules::{score, Bet, Card, Decision, Phase as TablePhase, Table};
use edge_table_server::{
    backend::local::DEVELOPMENT,
    cards::{CardFamily, PublicCard},
    seat::table_seed,
    transcript,
};
use hole_probe::HoleProbe;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use support::{journal, journal_available, serve_with, state_dir, Client, Server};

const GAME: &str = "blackjack";
/// One chip of 1.00 on each of spots 1 and 3: small enough for the live limit at genesis.
const CHIP: i64 = 100;
const SPOTS: [usize; 2] = [0, 2];
/// Blackjack's crate numbers its suits clubs first (seam S3).
const FAMILY: CardFamily = CardFamily::CLUBS_DIAMONDS_HEARTS_SPADES;

// The twin.

/// The twin of the served table's private shoe after the deal of the two-spot book.
fn twin(seed: &[u8; 32]) -> Table {
    let mut table = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    table.balance = 1_000_000_000;
    for seat in SPOTS {
        table
            .place(seat, Bet::Main, CHIP)
            .unwrap_or_else(|e| unreachable!("the twin stakes: {e}"));
    }
    table
        .deal()
        .and_then(|()| table.reveal_opening())
        .unwrap_or_else(|e| unreachable!("the twin deals: {e}"));
    table
}

/// The first seed (bytes 0 and 1 varied) whose twin's first deal satisfies `wanted`.
fn seed_where(wanted: impl Fn(&mut Table) -> bool) -> [u8; 32] {
    for low in 0..=u8::MAX {
        for high in 0..=u8::MAX {
            let mut seed = [0x4b; 32];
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

/// Spot 1 is on its turn, no ace is up, and standing on spot 1 leaves spot 3 to play.
fn both_play(table: &mut Table) -> bool {
    !ace_up(table)
        && table.phase == TablePhase::Player
        && table.turn == Some((0, 0))
        && table.decide(Decision::Stand).is_ok()
        && table.turn == Some((2, 0))
}

/// An ace up, and a declined insurance leaves the players to play (no dealer natural).
fn ace_up_and_play_on(table: &mut Table) -> bool {
    ace_up(table)
        && table.phase == TablePhase::Insurance
        && table.decide(Decision::DeclineInsurance).is_ok()
        && table.phase == TablePhase::Player
}

/// A ten up and a dealer natural: the opening fixes the round.
fn dealer_natural_ten_up(table: &mut Table) -> bool {
    !ace_up(table) && score(&table.dealer).0 == 21
}

/// Both spots hold naturals and no ace is up: the opening fixes the round.
fn all_naturals(table: &mut Table) -> bool {
    !ace_up(table)
        && SPOTS
            .iter()
            .all(|&seat| score(&table.seats[seat].hands[0].cards).0 == 21)
}

/// Spot 1 holds a pair by value: a split is offered.
fn pair(table: &mut Table) -> bool {
    !ace_up(table)
        && table.phase == TablePhase::Player
        && table.turn == Some((0, 0))
        && table.can_decide(Decision::Split).is_ok()
}

fn public(card: Card) -> PublicCard {
    FAMILY
        .card(card.rank, card.suit)
        .unwrap_or_else(|| unreachable!("a card"))
}

// The served session.

/// Lowercase hex, as the seed file is written.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

fn seed_file(dir: &Path, seed: &[u8; 32]) -> PathBuf {
    let path = dir.with_extension("seed");
    std::fs::write(&path, hex(seed)).unwrap_or_else(|e| unreachable!("seed file: {e}"));
    path
}

struct Session {
    // The client is dropped before the server.
    client: Client,
    server: Server,
    requests: u32,
    last: std::time::Instant,
}

impl Session {
    /// A served table on `seed` with Blackjack open.
    fn open(name: &str, seed: &[u8; 32]) -> Self {
        let dir = state_dir(name);
        let path = seed_file(&dir, seed);
        let server = serve_with(&dir, &["--seed-file", path.to_str().unwrap_or_default()]);
        let mut client = Client::connect(&server);
        let opened = client.call("open_table", &json!({"game": GAME}));
        assert!(opened["ok"].is_object(), "{opened}");
        Self {
            client,
            server,
            requests: 0,
            last: std::time::Instant::now(),
        }
    }

    fn dir(&self) -> &Path {
        &self.server.dir
    }

    /// Calls `tool`, paced under the server's rate limit (20 commands a second), so a
    /// journey's reads never turn its writes into `rate_limit` refusals.
    fn call(&mut self, tool: &str, arguments: &Value) -> Value {
        let pace = std::time::Duration::from_millis(60);
        if let Some(wait) = pace.checked_sub(self.last.elapsed()) {
            std::thread::sleep(wait);
        }
        let reply = self.client.call(tool, arguments);
        self.last = std::time::Instant::now();
        reply
    }

    fn state(&mut self) -> Value {
        self.call("events", &json!({"since": u64::MAX}))["state"].clone()
    }

    /// Every event the session's stream carried, in order.
    fn stream(&mut self) -> Vec<Value> {
        self.call("events", &json!({"since": 0}))["events"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Places `book` (target, chips of 1.00) and commits it: the deal stage.
    fn deal_book(&mut self, book: &[(&str, u32)]) -> Value {
        let chip = self.call("select_chip", &json!({"value": CHIP}));
        assert!(chip["ok"].is_object(), "{chip}");
        for (target, chips) in book {
            let placed = self.call("place", &json!({"target": target, "chips": chips}));
            assert!(placed["ok"].is_object(), "{placed}");
        }
        self.call("commit", &json!({}))
    }

    /// One chip on the Main of spots 1 and 3.
    fn deal(&mut self) -> Value {
        self.deal_book(&[("hand-1.main", 1), ("hand-3.main", 1)])
    }

    fn offer(&mut self, action: &str) -> Option<Value> {
        self.state()["offers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|offer| offer["action"] == action)
            .cloned()
    }

    /// Decides with explicit arguments at revision `revision`.
    fn decide_with(&mut self, action: &str, target: Option<&str>, revision: &Value) -> Value {
        // The round the decision is made in (BJ-25 #1): the deciding round's own intent.
        let intent = self.state()["intent"].clone();
        self.requests += 1;
        let mut arguments = json!({
            "action": action,
            "intent": intent,
            "revision": revision,
            "request": format!("bj01-{}", self.requests),
        });
        if let Some(target) = target {
            arguments["target"] = json!(target);
        }
        self.call("decide", &arguments)
    }

    /// Decides `action` on the offer the round shows for it.
    fn decide(&mut self, action: &str) -> Value {
        let state = self.state();
        let target = state["offers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|offer| offer["action"] == action)
            .and_then(|offer| offer["target"].as_str().map(str::to_owned));
        self.decide_with(action, target.as_deref(), &state["offers_revision"])
    }

    /// Declines insurance and stands on every hand until the round settles; every reply.
    fn stand_out(&mut self) -> Vec<Value> {
        let mut replies = Vec::new();
        for _ in 0..12 {
            if self.state()["phase"] != "deciding" {
                return replies;
            }
            let action = if self.offer("no_insurance").is_some() {
                "no_insurance"
            } else {
                "stand"
            };
            let reply = self.decide(action);
            assert!(reply["ok"].is_object(), "{reply}");
            replies.push(reply);
        }
        unreachable!("the round settles within twelve decisions")
    }

    /// The request ID of the last decision sent.
    fn last_request(&self) -> String {
        format!("bj01-{}", self.requests)
    }

    /// The session's transcript, parsed.
    fn transcript(&self) -> (transcript::Header, Vec<transcript::Record>) {
        let text = std::fs::read_to_string(self.dir().join("transcript.jsonl")).unwrap_or_default();
        transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"))
    }

    /// The transcript's record of the decision sent with `request`.
    fn decision(&self, request: &str) -> transcript::Record {
        let records = self.transcript().1;
        let found: Vec<_> = records
            .into_iter()
            .filter(|record| {
                serde_json::to_value(&record.command).unwrap_or_default()["decide"]["request"]
                    == request
            })
            .collect();
        assert_eq!(found.len(), 1, "one record of request {request}");
        found.into_iter().next().unwrap_or_else(|| unreachable!())
    }

    /// BJ-23: replays the session's transcript in process from `seed` and asserts the same
    /// economy journal and the served snapshot.
    fn assert_replays(&mut self, seed: &[u8; 32]) {
        use craps_terminal::economy::{
            clock::{ScriptedClock, UnixTime},
            units::Cents,
        };
        use edge_table_server::{
            backend::local::LocalLedger,
            game::GameRegistry,
            server::{Identity, TableServer},
        };
        let served = self.state();
        let (header, recorded) = self.transcript();
        let clock = ScriptedClock::at(UnixTime(header.genesis));
        let mut ledger = LocalLedger::development(clock.clone(), *seed)
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        if let Some(amount) = header.house_donation {
            ledger = ledger
                .with_house_donation(Cents(amount))
                .unwrap_or_else(|e| unreachable!("donation: {e}"));
        }
        let seated = ledger
            .seat_for(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("seat: {e}"));
        let handle = ledger.journal_handle();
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
        transcript::replay(&recorded, &mut replayed, &clock)
            .unwrap_or_else(|e| unreachable!("replay: {e}"));
        assert_eq!(
            handle.envelopes(),
            journal(self.dir()).0,
            "the same journal"
        );
        assert_eq!(
            serde_json::to_value(replayed.snapshot()).unwrap_or_default(),
            served,
            "the same snapshot"
        );
    }

    fn journal_len(&self) -> usize {
        journal(self.dir()).0.len()
    }
}

// Reading replies.

/// BJ-23: the transcript's own words for a decision: its action, its outcome and its events,
/// each event's kind with `game_state` and `shoe` left out.
fn recorded_decision(record: &transcript::Record) -> (Value, Result<Value, String>, Vec<Value>) {
    let action =
        serde_json::to_value(&record.command).unwrap_or_default()["decide"]["action"].clone();
    let outcome = record
        .outcome
        .clone()
        .map_err(|refusal| refusal.rule.clone());
    let events = record
        .events
        .iter()
        .map(|event| serde_json::to_value(event).unwrap_or_default())
        .filter(|event| event["kind"] != "game_state" && event["kind"] != "shoe")
        .collect();
    (action, outcome, events)
}

/// The kinds of `events`.
fn kinds_of(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default())
        .collect()
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The kinds less `game_state` and `shoe`.
fn moves(reply: &Value) -> Vec<String> {
    kinds(reply)
        .into_iter()
        .filter(|kind| kind != "game_state" && kind != "shoe")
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

/// The actions of the last `offered` in `reply`, with each one's target.
fn offered(reply: &Value) -> Vec<(String, Value)> {
    events_of(reply, "offered")
        .last()
        .map(|offered| {
            offered["offers"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|offer| {
                    (
                        offer["action"].as_str().unwrap_or_default().to_owned(),
                        offer["target"].clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `kinds` follow `pattern`, where `kind*` is a run of zero or more.
fn follows(kinds: &[String], pattern: &[&str]) -> bool {
    match pattern.split_first() {
        None => kinds.is_empty(),
        Some((head, rest)) => match head.strip_suffix('*') {
            Some(kind) => {
                follows(kinds, rest)
                    || (kinds.first().is_some_and(|k| k == kind) && follows(&kinds[1..], pattern))
            }
            None => kinds.first().is_some_and(|k| k == head) && follows(&kinds[1..], rest),
        },
    }
}

/// The settled round's net is its gross less its stake, fees and added stakes.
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
        settled["gross"].as_i64().unwrap_or_default() - charged,
        "{settled}"
    );
}

/// The settling reply's order: the players' turn ends, the hole card turns, the dealer
/// draws, the game state follows the turn (G13), and the round settles in this same call.
/// BJ-03: the settled stage's game state, its stakes from the results (G2), follows the
/// outcome.
const SETTLES: [&str; 7] = [
    "turned",
    "dealt*",
    "game_state",
    "outcome_determined",
    "game_state",
    "settled",
    "credited",
];

fn assert_settles_after(reply: &Value, before: &[&str]) {
    let all: Vec<String> = kinds(reply).into_iter().filter(|k| k != "shoe").collect();
    let pattern: Vec<&str> = before.iter().copied().chain(SETTLES).collect();
    assert!(follows(&all, &pattern), "{pattern:?}: {all:?}\n{reply}");
}

/// Each `(action, target, rule)` decided at `revision` is refused `rule` with no events, no
/// change to the served state and nothing written by the economy.
fn assert_refused_changing_nothing(
    session: &mut Session,
    cases: &[(&str, Option<&str>, &str)],
    revision: &Value,
) {
    for &(action, target, rule) in cases {
        let state = session.state();
        let records = session.journal_len();
        let refused = session.decide_with(action, target, revision);
        assert_eq!(
            refused["refused"]["rule"], rule,
            "{action} {target:?}: {refused}"
        );
        assert!(kinds(&refused).is_empty(), "{refused}");
        assert_eq!(
            session.state(),
            state,
            "{action} {target:?} changed nothing"
        );
        assert_eq!(session.journal_len(), records, "the economy wrote nothing");
    }
}

// The journeys.

#[test]
fn the_served_table_names_adr_0001s_actions_keys_and_targets_and_no_cash_out() {
    let mut session = Session::open("bj01-identifiers", &[0x4b; 32]);
    let state = session.state();
    let actions: Vec<(String, String, String)> = state["table"]["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            (
                a["id"].as_str().unwrap_or_default().to_owned(),
                a["key"].as_str().unwrap_or_default().to_owned(),
                a["label"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let want = [
        ("hit", "h", "HIT"),
        ("stand", "s", "STAND"),
        ("double", "d", "DOUBLE"),
        ("split", "p", "SPLIT"),
        ("insurance", "y", "INSURANCE"),
        ("no_insurance", "n", "NO INSURANCE"),
    ]
    .map(|(a, b, c)| (a.to_owned(), b.to_owned(), c.to_owned()));
    assert_eq!(actions, want);
    let text = state["table"].to_string();
    for absent in ["cash_out", "surrender", "even_money"] {
        assert!(!text.contains(absent), "{absent} is not offered: {text}");
    }
    assert_eq!(state["table"]["roster"]["targets"], 15, "{state}");
    assert_eq!(
        state["table"]["roster"]["artifact"],
        "blackjack-roster.json"
    );
    assert!(state["table"]["runs"].is_null(), "no Runs: {state}");

    // Every one of the fifteen targets is a target; a sixth spot and the seam's
    // illustrative names are not.
    for spot in 1..=5 {
        for family in ["main", "perfect-pairs", "21-plus-3"] {
            let target = format!("hand-{spot}.{family}");
            let placed = session.call("place", &json!({"target": target, "chips": 1}));
            assert!(placed["ok"].is_object(), "{target}: {placed}");
        }
    }
    for wrong in [
        "hand-6.main",
        "hand-01.main",
        "spot-1.main",
        "seat-1/hand-1",
    ] {
        let refused = session.call("place", &json!({"target": wrong, "chips": 1}));
        assert!(refused["refused"].is_object(), "{wrong}: {refused}");
    }

    // The listing gives the economy's SharedShoe reason for no projection.
    let tables = session.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|t| t["game"] == GAME))
        .cloned()
        .unwrap_or_default();
    assert_eq!(listing["projection"]["available"], false, "{listing}");
    let reason = listing["projection"]["reason"].as_str().unwrap_or_default();
    assert!(reason.contains("share a shoe"), "{listing}");
}

/// Grill Q98: a two-spot deal (spots 1 and 3) is `committed`, `accepted`, the crate's
/// two-pass deal with the hole card face down, the game state and the offers; the cards are
/// the twin's and land one after another.
fn assert_two_pass_deal(dealt: &Value, table: &Table) {
    // Grill Q98: committed, accepted, the two-pass deal, the game state, the offers.
    let all: Vec<String> = kinds(dealt).into_iter().filter(|k| k != "shoe").collect();
    assert_eq!(
        all,
        [
            "committed",
            "accepted",
            "dealt",
            "dealt",
            "dealt",
            "dealt",
            "dealt",
            "dealt",
            "game_state",
            "offered"
        ],
        "{dealt}"
    );
    let cards: Vec<(Value, Value, Value)> = events_of(dealt, "dealt")
        .iter()
        .map(|e| (e["spot"].clone(), e["index"].clone(), e["card"].clone()))
        .collect();
    let card = |seat: usize, i: usize| json!(public(table.seats[seat].hands[0].cards[i]));
    assert_eq!(
        cards,
        [
            (json!("hand-1/1"), json!(0), card(0, 0)),
            (json!("hand-3/1"), json!(0), card(2, 0)),
            (json!("dealer"), json!(0), json!(public(table.dealer[0]))),
            (json!("hand-1/1"), json!(1), card(0, 1)),
            (json!("hand-3/1"), json!(1), card(2, 1)),
            (json!("dealer"), json!(1), Value::Null),
        ]
    );
    // Each card lands after the one before.
    let stamps: Vec<u64> = events_of(dealt, "dealt")
        .iter()
        .filter_map(|e| e["reveal_at"].as_u64())
        .collect();
    assert_eq!(stamps.len(), 6);
    assert!(stamps.windows(2).all(|w| w[0] < w[1]), "{stamps:?}");
}

#[test]
fn two_spots_deal_in_two_passes_then_play_in_spot_order_and_the_last_stand_settles() {
    let seed = seed_where(both_play);
    let table = twin(&seed);
    let mut session = Session::open("bj01-two-spots", &seed);
    let before = journal_available(session.dir());
    // A PAIRS stake on spot 1 (G2: the crate zeroes it at the opening; game state keeps it).
    let dealt = session.deal_book(&[
        ("hand-1.main", 1),
        ("hand-1.perfect-pairs", 1),
        ("hand-3.main", 1),
    ]);
    assert!(dealt["ok"].is_object(), "{dealt}");

    assert_two_pass_deal(&dealt, &table);

    let game_state = &events_of(&dealt, "game_state")[0]["state"];
    assert_eq!(game_state["stage"], "player", "{game_state}");
    assert_eq!(game_state["turn"], "hand-1/1");
    assert_eq!(
        game_state["dealer"]["total"],
        score(&[table.dealer[0]]).0,
        "the up card alone"
    );
    let spots: Vec<Value> = game_state["spots"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        spots.iter().map(|s| s["spot"].clone()).collect::<Vec<_>>(),
        [json!("hand-1"), json!("hand-3")]
    );
    assert_eq!(spots[0]["hands"][0]["id"], "hand-1/1");
    assert_eq!(spots[0]["hands"][0]["stake"], CHIP);
    assert_eq!(spots[0]["perfect_pairs"], CHIP, "G2: {game_state}");
    assert_eq!(spots[1]["hands"][0]["id"], "hand-3/1");
    assert_eq!(spots[1]["perfect_pairs"], 0);

    let first: Vec<String> = offered(&dealt).into_iter().map(|(a, _)| a).collect();
    assert!(first.contains(&"hit".to_owned()) && first.contains(&"stand".to_owned()));
    assert!(offered(&dealt).iter().all(|(_, t)| *t == "hand-1/1"));
    assert_eq!(dealt["state"]["offers_revision"], 0);

    // Spot 1 stands: spot 3 is on its turn, nothing settles.
    let stood = session.decide("stand");
    assert_eq!(moves(&stood), ["decided", "offered"], "{stood}");
    assert_eq!(events_of(&stood, "decided")[0]["target"], "hand-1/1");
    assert_eq!(
        events_of(&stood, "game_state")[0]["state"]["turn"],
        "hand-3/1"
    );
    assert!(offered(&stood).iter().all(|(_, t)| *t == "hand-3/1"));
    let revision = stood["state"]["offers_revision"].clone();
    assert_eq!(revision, 1);

    // Refused while spot 3 decides, each changing nothing: a stale hand, an action outside
    // the vocabulary, a hand action without its target (the seam names the offer's target
    // exactly; it supersedes grill Q106's optional target), and insurance with no ace up.
    let cases: [(&str, Option<&str>, &str); 6] = [
        ("hit", Some("hand-1/1"), "not_offered"),
        ("stand", Some("hand-1/1"), "not_offered"),
        ("cash_out", Some("hand-3/1"), "not_offered"),
        ("stand", None, "not_offered"),
        ("insurance", None, "not_offered"),
        ("hit", Some("hand-3/2"), "not_offered"),
    ];
    assert_refused_changing_nothing(&mut session, &cases, &revision);

    // Spot 3's stand ends the players' turn and settles in the same call (ADR 0002).
    let last = session.decide("stand");
    assert_settles_after(&last, &["decided"]);
    let turned = events_of(&last, "turned")[0];
    assert_eq!(turned["spot"], "dealer");
    assert_eq!(turned["index"], 1);
    assert_eq!(
        turned["card"],
        json!(public(table.dealer[1])),
        "the hole card"
    );
    let after = &events_of(&last, "game_state")[0]["state"];
    assert_eq!(after["stage"], "dealer", "{after}");
    // G2: the settling stage still shows the stakes.
    assert_eq!(after["spots"][0]["hands"][0]["stake"], CHIP, "{after}");
    assert_eq!(after["spots"][0]["perfect_pairs"], CHIP, "{after}");
    let stream = session.stream();
    assert_net(&last, &stream);
    assert_eq!(last["state"]["phase"], "open");
    let gross = events_of(&last, "settled")[0]["gross"]
        .as_i64()
        .unwrap_or_default();
    let fees = events_of(&dealt, "accepted")[0]["fees"]
        .as_i64()
        .unwrap_or_default();
    assert_eq!(
        journal_available(session.dir()),
        before - 3 * CHIP - fees + gross,
        "the balance is the economy journal's"
    );
    assert_eq!(last["state"]["balance"], journal_available(session.dir()));
}

#[test]
fn insurance_taken_is_one_offer_summed_over_the_spots() {
    let seed = seed_where(ace_up_and_play_on);
    let half = CHIP / 2;

    // Taken: one stake of the sum, added to the book, then the hands play.
    let mut taken = Session::open("bj01-insurance-taken", &seed);
    let dealt = taken.deal();
    let all: Vec<String> = kinds(&dealt).into_iter().filter(|k| k != "shoe").collect();
    assert_eq!(all[all.len() - 2..], ["game_state", "offered"], "{dealt}");
    assert_eq!(
        events_of(&dealt, "game_state")[0]["state"]["stage"],
        "insurance"
    );
    assert_eq!(
        offered(&dealt),
        [
            ("insurance".to_owned(), Value::Null),
            ("no_insurance".to_owned(), Value::Null)
        ]
    );
    let offer = taken
        .offer("insurance")
        .unwrap_or_else(|| unreachable!("insurance is offered"));
    assert_eq!(
        offer["stake"],
        2 * half,
        "the sum over spots 1 and 3: {offer}"
    );
    let before = journal_available(taken.dir());
    let insured = taken.decide("insurance");
    assert!(insured["ok"].is_object(), "{insured}");
    assert_eq!(
        moves(&insured),
        ["decided", "stake_added", "offered"],
        "{insured}"
    );
    assert!(events_of(&insured, "decided")[0]["target"].is_null());
    let added = events_of(&insured, "stake_added")[0];
    assert_eq!(added["stake_kind"], "insurance");
    assert_eq!(added["amount"], 2 * half);
    assert_eq!(
        journal_available(taken.dir()),
        before - 2 * half,
        "one debit of the summed stake"
    );
    let state = &events_of(&insured, "game_state")[0]["state"];
    assert_eq!(state["spots"][0]["insurance"], half, "{state}");
    assert_eq!(state["spots"][1]["insurance"], half, "{state}");
    let request = taken.last_request();
    let replies = taken.stand_out();
    let last = replies.last().cloned().unwrap_or_default();
    assert_net(&last, &taken.stream());
    assert_eq!(last["state"]["balance"], journal_available(taken.dir()));
    // BJ-23: the transcript journals the decision itself, with one summed stake.
    let (action, outcome, events) = recorded_decision(&taken.decision(&request));
    assert_eq!(action, "insurance");
    assert!(outcome.is_ok(), "{outcome:?}");
    assert_eq!(
        kinds_of(&events),
        ["decided", "stake_added", "offered"],
        "{events:?}"
    );
    assert_eq!(events[0]["action"], "insurance");
    assert_eq!(events[1]["stake_kind"], "insurance");
    assert_eq!(events[1]["amount"], 2 * half, "one summed stake");
    taken.assert_replays(&seed);
}

#[test]
fn insurance_declined_is_journaled_with_no_stake() {
    let seed = seed_where(ace_up_and_play_on);

    // Declined: journaled, no stake.
    let mut declined = Session::open("bj01-insurance-declined", &seed);
    declined.deal();
    let before = journal_available(declined.dir());
    let answer = declined.decide("no_insurance");
    assert_eq!(moves(&answer), ["decided", "offered"], "{answer}");
    assert_eq!(events_of(&answer, "decided")[0]["action"], "no_insurance");
    assert_eq!(journal_available(declined.dir()), before);
    let request = declined.last_request();
    declined.stand_out();
    // BJ-23: journaled as its own decision, with no economic event.
    let (action, outcome, events) = recorded_decision(&declined.decision(&request));
    assert_eq!(action, "no_insurance");
    assert!(outcome.is_ok(), "{outcome:?}");
    assert_eq!(kinds_of(&events), ["decided", "offered"], "{events:?}");
    assert_eq!(events[0]["action"], "no_insurance");
    declined.assert_replays(&seed);
}

#[test]
fn insurance_refused_changes_nothing_and_declining_still_plays_on() {
    let seed = seed_where(ace_up_and_play_on);
    let half = CHIP / 2;

    // Refused: the balance cannot cover the sum; shown with its reason, nothing changes,
    // and declining still plays on.
    let mut short = Session::open("bj01-insurance-refused", &seed);
    let free = short.call("account", &json!({}))["ok"]["account"]["available"]
        .as_i64()
        .unwrap_or_default();
    // Leave the two Mains, their fees' headroom and less than the summed insurance.
    let keep = 2 * CHIP + half;
    let withdrawn = short.call("withdraw", &json!({"amount": free - keep}));
    assert!(withdrawn["ok"].is_object(), "{withdrawn}");
    let dealt = short.deal();
    assert!(dealt["ok"].is_object(), "{dealt}");
    let offer = short
        .offer("insurance")
        .unwrap_or_else(|| unreachable!("insurance is shown"));
    assert!(offer["unavailable"].is_string(), "with its reason: {offer}");
    assert_eq!(offer["stake"], 2 * half);
    let state = short.state();
    let records = short.journal_len();
    let refused = short.decide("insurance");
    let refused_request = short.last_request();
    assert_eq!(
        refused["refused"]["rule"], "insufficient_balance",
        "{refused}"
    );
    assert!(kinds(&refused).is_empty());
    assert_eq!(short.state(), state, "nothing changed");
    assert_eq!(short.journal_len(), records, "the economy wrote nothing");
    let answer = short.decide("no_insurance");
    assert!(answer["ok"].is_object(), "{answer}");
    let declined_request = short.last_request();
    short.stand_out();
    assert_eq!(short.state()["balance"], journal_available(short.dir()));
    // BJ-23: the refusal is journaled with its rule and no event; the decline after it is a
    // decision of its own.
    let (action, outcome, events) = recorded_decision(&short.decision(&refused_request));
    assert_eq!(action, "insurance");
    assert_eq!(outcome, Err("insufficient_balance".to_owned()));
    assert!(events.is_empty(), "no economic event: {events:?}");
    let (action, outcome, events) = recorded_decision(&short.decision(&declined_request));
    assert_eq!(action, "no_insurance");
    assert!(outcome.is_ok(), "{outcome:?}");
    assert_eq!(kinds_of(&events), ["decided", "offered"], "{events:?}");
    short.assert_replays(&seed);
}

#[test]
fn a_round_the_opening_fixes_settles_in_the_deal_stage() {
    for (name, wanted) in [
        (
            "bj01-dealer-natural",
            dealer_natural_ten_up as fn(&mut Table) -> bool,
        ),
        ("bj01-all-naturals", all_naturals),
    ] {
        let seed = seed_where(wanted);
        let mut session = Session::open(name, &seed);
        let dealt = session.deal();
        assert_settles_after(
            &dealt,
            &[
                "committed",
                "accepted",
                "dealt",
                "dealt",
                "dealt",
                "dealt",
                "dealt",
                "dealt",
            ],
        );
        assert!(events_of(&dealt, "offered").is_empty(), "{name}: {dealt}");
        assert_net(&dealt, &session.stream());
        assert_eq!(dealt["state"]["phase"], "open", "{name}");
        assert_eq!(dealt["state"]["balance"], journal_available(session.dir()));
    }
}

#[test]
fn the_hole_card_and_the_dealers_stage_stay_hidden_until_it_is_turned() {
    for (name, wanted) in [
        ("bj01-probe-play", both_play as fn(&mut Table) -> bool),
        ("bj01-probe-ace", ace_up_and_play_on),
        ("bj01-probe-ace-any", ace_up),
        ("bj01-probe-natural", dealer_natural_ten_up),
        ("bj01-probe-pair", pair),
    ] {
        let seed = seed_where(wanted);
        let table = twin(&seed);
        let hole = public(table.dealer[1]);
        let up = score(&[table.dealer[0]]).0;
        let mut session = Session::open(name, &seed);
        let mut replies = vec![session.deal()];
        // Split a pair where offered, so the probe sees a split stage too.
        let splits = session.offer("split").is_some();
        assert!(splits || name != "bj01-probe-pair", "{name}: split offered");
        if splits {
            let split = session.decide("split");
            assert!(split["ok"].is_object(), "{name}: {split}");
            replies.push(split);
        }
        replies.extend(session.stand_out());
        // BJ-23: each reply's snapshot is held to the cards public when it was taken.
        let mut by_reply = HoleProbe::new(hole);
        for reply in &replies {
            for event in reply["events"].as_array().into_iter().flatten() {
                by_reply
                    .event(event)
                    .unwrap_or_else(|leak| unreachable!("{name}: {leak}"));
            }
            by_reply
                .snapshot(&reply["state"])
                .unwrap_or_else(|leak| unreachable!("{name}: {leak}"));
        }
        assert!(by_reply.turned(), "{name}: the replies turn the hole card");
        assert_eq!(
            by_reply.moves(),
            usize::from(splits),
            "{name}: BJ-26: the split's move"
        );
        // The whole stream, in order.
        let stream = session.stream();
        let mut probe = HoleProbe::new(hole);
        for event in &stream {
            let hidden = !probe.turned();
            probe
                .event(event)
                .unwrap_or_else(|leak| unreachable!("{name}: {leak}"));
            if hidden && event["kind"] == "game_state" {
                let state = &event["state"];
                assert_ne!(state["stage"], "dealer", "{name}: G13: {event}");
                assert_eq!(
                    state["dealer"]["total"], up,
                    "{name}: the up card alone: {event}"
                );
            }
        }
        assert!(probe.turned(), "{name}: the hole card is turned in the end");
        assert_eq!(
            probe.moves(),
            usize::from(splits),
            "{name}: BJ-26: the split's move"
        );
        assert_eq!(
            replies.last().cloned().unwrap_or_default()["state"]["phase"],
            "open",
            "{name}"
        );
    }
}

/// A scripted session over MCP: hit below 12, else stand; insurance declined; four rounds
/// on spots 1 and 3, the balance checked against the economy's journal after each.
fn scripted(name: &str, seed: &[u8; 32]) -> Session {
    let mut session = Session::open(name, seed);
    for round in 0..4 {
        let dealt = session.deal();
        assert_eq!(
            events_of(&dealt, "accepted").len(),
            1,
            "round {round}: {dealt}"
        );
        while session.state()["phase"] == "deciding" {
            let action = if session.offer("no_insurance").is_some() {
                "no_insurance"
            } else {
                let state = session.state();
                let target = session
                    .offer("stand")
                    .and_then(|offer| offer["target"].as_str().map(str::to_owned))
                    .unwrap_or_default();
                let hand: Vec<Card> = state["cards"][&target]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|card| serde_json::from_value::<PublicCard>(card.clone()).ok())
                    .map(|card| Card {
                        rank: card.rank.number(),
                        suit: FAMILY.suit_index(card.suit),
                    })
                    .collect();
                if score(&hand).0 < 12 {
                    "hit"
                } else {
                    "stand"
                }
            };
            let reply = session.decide(action);
            assert!(reply["ok"].is_object(), "{reply}");
        }
        assert_eq!(
            session.state()["balance"],
            journal_available(session.dir()),
            "round {round}: the balance is the economy journal's"
        );
    }
    session
}

#[test]
fn two_served_sessions_on_one_seed_journal_the_same_and_the_transcript_replays() {
    use edge_table_server::transcript::canonical_journal;
    let seed = seed_where(both_play);
    let mut one = scripted("bj01-parity-a", &seed);
    let mut two = scripted("bj01-parity-b", &seed);
    let recorded = one.transcript().1;
    assert_eq!(
        canonical_journal(&recorded),
        canonical_journal(&two.transcript().1),
        "the same canonical journal"
    );
    assert!(
        canonical_journal(&recorded)
            .iter()
            .any(|r| r.to_string().contains("\"decide\"")),
        "decisions are journaled"
    );
    let _ = two.state();

    // The transcript replays in process to the same economy journal and snapshot.
    one.assert_replays(&seed);
}

/// BJ-21: betting undo must never restore the native table's completed hands into
/// a new betting phase. The slot owns placement-list undo, while the native table
/// remains the same shoe continuation across both accepted deals.
#[test]
fn a_deal_after_settlement_place_undo_place_is_accepted_over_mcp() {
    let seed = seed_where(both_play);
    let mut session = Session::open("bj21-deal-after-undo", &seed);
    let first = session.deal_book(&[("hand-1.main", 1)]);
    assert_eq!(events_of(&first, "accepted").len(), 1, "{first}");
    session.stand_out();
    assert_eq!(session.state()["phase"], "open");
    let before = journal_available(session.dir());
    let journal_before = journal(session.dir()).0;

    let placed = session.call("place", &json!({"target": "hand-1.main", "chips": 1}));
    assert!(placed["ok"].is_object(), "{placed}");
    let undone = session.call("undo", &json!({}));
    assert!(undone["ok"].is_object(), "{undone}");
    assert_eq!(undone["state"]["book"], json!({}));
    assert_eq!(undone["state"]["balance"], before);
    assert_eq!(
        journal(session.dir()).0,
        journal_before,
        "edits do not touch native authority"
    );

    let second = session.deal_book(&[("hand-1.main", 1)]);
    assert_eq!(events_of(&second, "accepted").len(), 1, "{second}");
    session.stand_out();
    let state = session.state();
    assert_eq!(state["phase"], "open");
    assert_eq!(state["balance"], journal_available(session.dir()));
    let stream = session.stream();
    for kind in ["accepted", "settled", "credited"] {
        assert_eq!(
            stream.iter().filter(|event| event["kind"] == kind).count(),
            2,
            "{kind}"
        );
    }
    let public: Vec<edge_table_server::protocol::PublicEvent> =
        serde_json::from_value(json!(stream)).unwrap_or_else(|error| unreachable!("{error}"));
    assert_eq!(
        serde_json::to_value(edge_table_server::protocol::Snapshot::fold(&public))
            .unwrap_or_default(),
        state
    );
}
