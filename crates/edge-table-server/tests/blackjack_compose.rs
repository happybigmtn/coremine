//! BJ-03: any Blackjack book composed, committed, decided and settled over MCP, through the
//! real `edge-table-server` binary (the stdio proxy) on the local ledger.
//!
//! The seam is the Table Server's command grammar and journal: every assertion reads a reply,
//! the served state or the economy's journal, never the module. Rounds that need a situation
//! (a pair, an ace up, naturals) are chosen, not hoped for: the server starts on a seed file,
//! and a twin of its first table's shoe (the public table-chance derivation, generation 0, and
//! the rule crate's own `Table`) is scanned until its first deal of the book is the situation.
mod support;

use craps_terminal::blackjack::rules::{score, Bet, Decision, Phase as TablePhase, Table};
use edge_table_server::{
    backend::local::DEVELOPMENT,
    protocol::{PublicEvent, Snapshot},
    seat::table_seed,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use support::{journal, journal_available, serve_with, state_dir, Client, Server};

const GAME: &str = "blackjack";

// The twin.

/// One placement of a book: seat index, bet, amount.
type Placing = (usize, Bet, i64);

/// The twin of the served table's first table after the deal of `book`.
fn twin(seed: &[u8; 32], book: &[Placing]) -> Table {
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

/// The first seed (bytes 0, 1 and 2 varied) whose twin's first deal of `book` satisfies
/// `wanted`.
fn seed_where(book: &[Placing], wanted: impl Fn(&mut Table) -> bool) -> [u8; 32] {
    for third in 0..=u8::MAX {
        for low in 0..=u8::MAX {
            for high in 0..=u8::MAX {
                let mut seed = [0x3c; 32];
                seed[0] = low;
                seed[1] = high;
                seed[2] = third;
                if wanted(&mut twin(&seed, book)) {
                    return seed;
                }
            }
        }
    }
    unreachable!("no seed deals the wanted hand")
}

// The served session.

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
    client: Client,
    server: Server,
    requests: u32,
    last: std::time::Instant,
}

impl Session {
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

    /// Calls `tool`, paced under the server's rate limit (20 commands a second).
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

    fn book(&mut self) -> Value {
        self.state()["book"].clone()
    }

    fn chip(&mut self, value: i64) {
        let chip = self.call("select_chip", &json!({"value": value}));
        assert!(chip["ok"].is_object(), "{chip}");
    }

    fn place(&mut self, target: &str, chips: u32) -> Value {
        self.call("place", &json!({"target": target, "chips": chips}))
    }

    /// Places `book` as single placements of its amounts (each a chip the table has).
    fn compose(&mut self, book: &[Placing]) {
        for &(seat, bet, amount) in book {
            self.chip(amount);
            let placed = self.place(&target(seat, bet), 1);
            assert!(placed["ok"].is_object(), "{placed}");
        }
    }

    fn decide(&mut self, action: &str) -> Value {
        let state = self.state();
        let target = state["offers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|offer| offer["action"] == action)
            .and_then(|offer| offer["target"].as_str().map(str::to_owned));
        self.requests += 1;
        let mut arguments = json!({
            "action": action,
            "intent": state["intent"],
            "revision": state["offers_revision"],
            "request": format!("bj03-{}", self.requests),
        });
        if let Some(target) = target {
            arguments["target"] = json!(target);
        }
        let reply = self.call("decide", &arguments);
        if reply["ok"].is_object() {
            let expected = state["offers"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|offer| offer["action"] == action)
                .and_then(|offer| offer["stake"].as_i64());
            let added = events_of(&reply, "stake_added");
            if let Some(amount) = expected {
                assert_eq!(added.len(), 1, "{reply}");
                assert_eq!(added[0]["amount"], amount, "{reply}");
                assert_eq!(added[0]["stake_kind"], action, "{reply}");
            } else {
                assert!(added.is_empty(), "{reply}");
            }
        }
        reply
    }
}

impl Session {
    /// Every event the session's stream carried, in order.
    fn stream(&mut self) -> Vec<Value> {
        self.call("events", &json!({"since": 0}))["events"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Commits the felt's book: the deal stage.
    fn commit(&mut self) -> Value {
        self.call("commit", &json!({}))
    }

    /// Takes `choose(state)` until the round settles; every reply.
    fn play(&mut self, choose: impl Fn(&Value) -> &'static str) -> Vec<Value> {
        let mut replies = Vec::new();
        for _ in 0..40 {
            let state = self.state();
            if state["phase"] != "deciding" {
                return replies;
            }
            let reply = self.decide(choose(&state));
            assert!(reply["ok"].is_object(), "{reply}");
            replies.push(reply);
        }
        unreachable!("the round settles within forty decisions")
    }

    /// Declines insurance and stands on every hand until the round settles.
    fn stand_out(&mut self) -> Vec<Value> {
        self.play(|state| {
            if offered(state, "no_insurance") {
                "no_insurance"
            } else {
                "stand"
            }
        })
    }

    /// The balance is the economy journal's, and F28 holds over the whole stream.
    fn audit(&mut self) {
        let balance = self.state()["balance"].clone();
        assert_eq!(balance, json!(journal_available(self.dir())), "balance");
        let stream = self.stream();
        f28(&stream);
    }
}

/// Whether the state offers `action`.
fn offered(state: &Value, action: &str) -> bool {
    state["offers"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|offer| offer["action"] == action)
}

/// F28 (BJ-19 B3), folding the stream as a client does: at every `game_state` the game
/// state's stakes (hands, side bets, insurance) equal the snapshot's `total_bet`, and every
/// `stake_added` is a double, split or insurance whose amount the spendable balance falls by.
fn f28(stream: &[Value]) {
    let mut snapshot = Snapshot::default();
    let mut checked = 0;
    for value in stream {
        let event: PublicEvent = serde_json::from_value(value.clone())
            .unwrap_or_else(|e| unreachable!("an event: {e}: {value}"));
        let before = snapshot.balance;
        let total_before = snapshot.total_bet;
        snapshot.apply(&event);
        match value["kind"].as_str() {
            Some("game_state") => {
                let state = &value["state"];
                let stakes: i64 = state["spots"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|spot| {
                        spot["hands"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|hand| hand["stake"].as_i64())
                            .sum::<i64>()
                            + spot["perfect_pairs"].as_i64().unwrap_or_default()
                            + spot["twenty_one_three"].as_i64().unwrap_or_default()
                            + spot["insurance"].as_i64().unwrap_or_default()
                    })
                    .sum();
                assert_eq!(stakes, snapshot.total_bet, "F28 at {value}");
                checked += 1;
            }
            Some("stake_added") => {
                let amount = value["amount"].as_i64().unwrap_or_default();
                assert!(amount > 0, "{value}");
                assert!(
                    ["double", "split", "insurance"]
                        .contains(&value["stake_kind"].as_str().unwrap_or_default()),
                    "{value}"
                );
                assert_eq!(snapshot.balance, before - amount, "{value}");
                assert_eq!(snapshot.total_bet, total_before + amount, "{value}");
            }
            _ => {}
        }
    }
    assert!(checked > 0 || stream.iter().all(|e| e["kind"] != "committed"));
}

fn target(seat: usize, bet: Bet) -> String {
    let suffix = match bet {
        Bet::Main => "main",
        Bet::PerfectPairs => "perfect-pairs",
        Bet::TwentyOneThree => "21-plus-3",
    };
    format!("hand-{}.{suffix}", seat + 1)
}

fn refused(reply: &Value, rule: &str) {
    assert_eq!(reply["refused"]["rule"], rule, "{reply}");
    assert!(
        kinds(reply).iter().all(|kind| kind == "refused"),
        "a refusal emits only its `refused`: {reply}"
    );
}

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

// Composing a book.

#[test]
fn every_target_takes_a_chip_and_is_refused_past_its_limit_and_past_the_balance() {
    let mut session = Session::open("bj03-targets", &[0x3c; 32]);
    let balance = session.state()["balance"].as_i64().unwrap_or_default();
    assert!(balance > 0, "a funded seat");

    // A side bet needs its spot's Main.
    session.chip(50);
    refused(&session.place("hand-2.perfect-pairs", 1), "side_needs_main");
    refused(&session.place("hand-2.21-plus-3", 1), "side_needs_main");

    // All fifteen, spot by spot, Main first.
    for seat in 0..5 {
        for bet in Bet::ALL {
            let placed = session.place(&target(seat, bet), 1);
            assert!(placed["ok"].is_object(), "{placed}");
        }
    }
    let book = session.book();
    assert_eq!(
        book.as_object().map(serde_json::Map::len),
        Some(15),
        "{book}"
    );
    assert!(book.as_object().into_iter().flatten().all(|(_, v)| v == 50));

    // Every target refuses the crate's maximum before changing anything.
    for seat in 0..5 {
        for bet in Bet::ALL {
            session.call("clear", &json!({}));
            session.chip(50);
            if bet != Bet::Main {
                assert!(session.place(&target(seat, Bet::Main), 1)["ok"].is_object());
            }
            let before = session.book();
            let chips = u32::try_from(bet.maximum() / 50 + 1).unwrap_or_default();
            let over = session.place(&target(seat, bet), chips);
            refused(&over, "target_limit");
            assert_eq!(over["refused"]["live_limit"], bet.maximum());
            assert_eq!(session.book(), before);

            // Fill a different Main to the balance, retaining the side's required Main.
            let held = if bet == Bet::Main { 0 } else { 50 };
            let filler = target((seat + 1) % 5, Bet::Main);
            let chips = u32::try_from((balance - held) / 50).unwrap_or_default();
            assert!(session.place(&filler, chips)["ok"].is_object());
            let before = session.book();
            let over = session.place(&target(seat, bet), 1);
            refused(&over, "insufficient_balance");
            assert_eq!(over["refused"]["reason"], "Insufficient balance");
            assert_eq!(session.book(), before);
        }
    }
}

#[test]
fn remove_undo_clear_double_and_a_favourite_are_each_one_edit_refused_whole() {
    let mut session = Session::open("bj03-edits", &[0x3c; 32]);
    let book = |pairs: &[(&str, i64)]| -> Value {
        Value::Object(
            pairs
                .iter()
                .map(|(target, stake)| ((*target).to_owned(), json!(stake)))
                .collect(),
        )
    };

    // Nothing to remove, undo, clear or double on an empty felt; no previous book to rebet.
    refused(
        &session.call("remove", &json!({"target": "hand-1.main"})),
        "nothing_on_target",
    );
    refused(&session.call("undo", &json!({})), "nothing_to_undo");
    refused(&session.call("clear", &json!({})), "empty_book");
    refused(&session.call("double", &json!({})), "empty_book");
    refused(&session.call("rebet", &json!({})), "no_previous_book");

    session.chip(100);
    session.place("hand-1.main", 2);
    session.place("hand-1.perfect-pairs", 1);
    session.place("hand-3.main", 1);

    // `remove` takes the target's last placed chip; the Main's last chip under a side bet
    // is refused (grill Q86), with the side bet named first.
    let removed = session.call("remove", &json!({"target": "hand-1.main"}));
    assert!(removed["ok"].is_object(), "{removed}");
    assert_eq!(
        session.book(),
        book(&[
            ("hand-1.main", 100),
            ("hand-1.perfect-pairs", 100),
            ("hand-3.main", 100)
        ])
    );
    let under = session.call("remove", &json!({"target": "hand-1.main"}));
    refused(&under, "side_needs_main");
    assert_eq!(
        under["refused"]["reason"],
        "Remove the spot's side bets first"
    );
    // Removing the Main of a spot without side bets empties it.
    assert!(session.call("remove", &json!({"target": "hand-3.main"}))["ok"].is_object());
    assert_eq!(
        session.book(),
        book(&[("hand-1.main", 100), ("hand-1.perfect-pairs", 100)])
    );
    // One undo per edit: the removal of spot 3's chip comes back.
    assert!(session.call("undo", &json!({}))["ok"].is_object());
    assert_eq!(session.book()["hand-3.main"], 100);

    // `double` doubles every target, side bets with their Mains; one undo takes it back.
    let doubled = session.call("double", &json!({}));
    assert!(doubled["ok"].is_object(), "{doubled}");
    assert_eq!(
        session.book(),
        book(&[
            ("hand-1.main", 200),
            ("hand-1.perfect-pairs", 200),
            ("hand-3.main", 200)
        ])
    );
    assert!(session.call("undo", &json!({}))["ok"].is_object());
    assert_eq!(session.book()["hand-1.main"], 100);

    // Capped at a target's maximum, as American Roulette caps.
    session.chip(10_000);
    session.place("hand-1.perfect-pairs", 3); // 3.00 + 300.00 = 301.00 of 500.00
    let capped = session.call("double", &json!({}));
    assert!(capped["ok"].is_object(), "{capped}");
    assert_eq!(session.book()["hand-1.perfect-pairs"], 50_000);
    assert_eq!(session.book()["hand-1.main"], 200);
    assert!(session.call("undo", &json!({}))["ok"].is_object());

    // Refused whole past the balance: 1,000.00 cannot hold twice 600.00.
    session.place("hand-3.main", 3); // spot 3: 301.00; the book 1.00 + 301.00 + 301.00
    let before = session.book();
    let over = session.call("double", &json!({}));
    refused(&over, "insufficient_balance");
    assert_eq!(session.book(), before);

    // A target already at its maximum stays there while the rest double.
    session.call("clear", &json!({}));
    session.chip(100);
    session.place("hand-2.main", 1);
    session.chip(10_000);
    session.place("hand-2.perfect-pairs", 5);
    session.call("remove", &json!({"target": "hand-2.main"}));
    let full = session.call("double", &json!({}));
    assert!(full["ok"].is_object(), "the Main still doubles: {full}");
    assert_eq!(session.book()["hand-2.perfect-pairs"], 50_000);

    // `clear` is one edit; `undo` restores the whole book.
    let cleared_from = session.book();
    assert!(session.call("clear", &json!({}))["ok"].is_object());
    assert!(session
        .book()
        .as_object()
        .is_none_or(serde_json::Map::is_empty));
    assert!(session.call("undo", &json!({}))["ok"].is_object());
    assert_eq!(session.book(), cleared_from);
}

/// A favourite: saved with its description, placed onto a non-empty book as one edit, and
/// refused whole with the first failure (grill Q218, Q219).
#[test]
fn a_favourite_is_placed_onto_the_book_as_one_edit_or_refused_whole() {
    let mut session = Session::open("bj03-favourite", &[0x3c; 32]);
    let book = |pairs: &[(&str, i64)]| -> Value {
        Value::Object(
            pairs
                .iter()
                .map(|(target, stake)| ((*target).to_owned(), json!(stake)))
                .collect(),
        )
    };
    session.chip(100);
    session.chip(100);
    session.place("hand-2.main", 2);
    session.place("hand-2.21-plus-3", 1);
    let saved = session.call("save_favourite", &json!({"name": "spot two"}));
    let favourite = &saved["ok"]["favourite"];
    // The fewest of the table's chips: one 2.00 and one 1.00.
    assert_eq!(favourite["chips"], 2, "{saved}");
    assert_eq!(
        favourite["numbers"],
        json!(["Spot 2", "Spot 2 TRIO"]),
        "{saved}"
    );
    let id = favourite["id"].as_str().unwrap_or_default().to_owned();
    session.call("clear", &json!({}));
    session.place("hand-1.main", 1);
    let placed = session.call("place_favourite", &json!({"id": id}));
    assert!(placed["ok"].is_object(), "{placed}");
    assert_eq!(
        session.book(),
        book(&[
            ("hand-1.main", 100),
            ("hand-2.main", 200),
            ("hand-2.21-plus-3", 100)
        ])
    );
    assert!(session.call("undo", &json!({}))["ok"].is_object());
    assert_eq!(session.book(), book(&[("hand-1.main", 100)]));
    // Onto a book that leaves too little: refused whole, the book unchanged.
    session.chip(10_000);
    session.place("hand-1.main", 9);
    for (chip, chips) in [(2_500, 3), (500, 4), (200, 1)] {
        session.chip(chip);
        session.place("hand-1.main", chips);
    }
    assert_eq!(
        session.book()["hand-1.main"],
        99_800,
        "3.00 short of the favourite"
    );
    let before = session.book();
    refused(
        &session.call("place_favourite", &json!({"id": id})),
        "insufficient_balance",
    );
    assert_eq!(session.book(), before);
}

// Rounds.

/// The book of one 0.50 chip on all fifteen targets.
fn all_fifteen() -> Vec<Placing> {
    (0..5)
        .flat_map(|seat| Bet::ALL.into_iter().map(move |bet| (seat, bet, 50)))
        .collect()
}

#[test]
fn a_book_on_all_fifteen_targets_settles_and_the_balance_is_the_journals() {
    let mut session = Session::open("bj03-fifteen", &[0x3c; 32]);
    for round in 0..3 {
        session.compose(&all_fifteen());
        let dealt = session.commit();
        assert!(
            events_of(&dealt, "accepted").len() == 1,
            "round {round}: {dealt}"
        );
        assert_eq!(events_of(&dealt, "accepted")[0]["stake"], 750);
        session.stand_out();
        session.audit();
        keep(&mut session, "bj03-fifteen");
        let state = session.state();
        assert_eq!(state["phase"], "open");
        assert_eq!(state["game"]["stage"], "settled", "{state}");
        let outcome = &state["history"][0];
        assert_public_outcome(outcome, &session.stream());
        // From the deal stage on, every spot's side bets show their result and category.
        let deal_state = &events_of(&dealt, "game_state")[0]["state"];
        assert_eq!(deal_state["shoe"], 1, "{deal_state}");
        assert!(deal_state["cut_reserve"].is_null(), "{deal_state}");
        for spot in deal_state["spots"].as_array().into_iter().flatten() {
            let sides = spot["sides"].as_array().cloned().unwrap_or_default();
            assert_eq!(sides.len(), 2, "{spot}");
            for side in &sides {
                assert_eq!(side["stake"], 50, "{side}");
                assert_eq!(side["category"].is_null(), side["gross"] == 0, "{side}");
                assert_eq!(
                    side["result"],
                    if side["gross"] == 0 { "LOSS" } else { "WIN" }
                );
            }
        }
    }
}

/// The round's public outcome (grill Q107) is the statistics' contract, and the last
/// `outcome_determined`'s returns attribute every gross to its roster target (Q108): a Main
/// its hands' gross plus its spot's insurance, a side bet its own.
fn assert_public_outcome(outcome: &Value, stream: &[Value]) {
    use edge_table_server::games::blackjack::statistics::PublicRound;
    let round: PublicRound = serde_json::from_value(outcome.clone())
        .unwrap_or_else(|e| unreachable!("the outcome is a public round: {e}: {outcome}"));
    let stakes: i64 = round.hands.iter().map(|h| h.stake).sum::<i64>()
        + round.sides.iter().map(|s| s.stake).sum::<i64>()
        + round.insurance.iter().map(|i| i.stake).sum::<i64>();
    assert_eq!(round.net, round.gross - stakes, "Q109: {outcome}");
    for family in ["sides", "insurance"] {
        for line in outcome[family].as_array().into_iter().flatten() {
            assert_eq!(
                line["result"],
                if line["gross"] == 0 { "LOSS" } else { "WIN" }
            );
        }
    }
    let determined = stream
        .iter()
        .rev()
        .find(|event| event["kind"] == "outcome_determined")
        .unwrap_or_else(|| unreachable!("an outcome"));
    let returns = &determined["returns"];
    let mut expected = std::collections::BTreeMap::<String, i64>::new();
    for (hand, line) in round
        .hands
        .iter()
        .zip(outcome["hands"].as_array().into_iter().flatten())
    {
        let spot = hand.id.split('/').next().unwrap_or_default();
        *expected.entry(format!("{spot}.main")).or_default() +=
            line["gross"].as_i64().unwrap_or_default();
    }
    for insurance in &round.insurance {
        *expected
            .entry(format!("{}.main", insurance.spot))
            .or_default() += insurance.gross;
    }
    for side in &round.sides {
        *expected.entry(side.target.clone()).or_default() += side.gross;
    }
    expected.retain(|_, gross| *gross != 0);
    let returned: std::collections::BTreeMap<String, i64> =
        serde_json::from_value(returns.clone()).unwrap_or_default();
    let returned: std::collections::BTreeMap<String, i64> =
        returned.into_iter().filter(|(_, g)| *g != 0).collect();
    assert_eq!(returned, expected, "Q108: {determined}");
    assert_eq!(
        returned.values().sum::<i64>(),
        round.gross,
        "every gross attributed"
    );
}

/// G3: a commit the economy refuses leaves the book on the felt and the live table unstaked,
/// so the next accepted commit stakes the book once.
#[test]
fn a_refused_commit_then_an_accepted_one_stakes_the_book_once() {
    let mut session = Session::open("bj03-g3", &[0x3c; 32]);
    // 10.00 on one Main is past the live limit at genesis (fixture `s4-journeys.json`).
    session.chip(500);
    session.place("hand-1.main", 2);
    let refused_commit = session.commit();
    assert!(
        refused_commit["refused"].is_object() || !events_of(&refused_commit, "refused").is_empty(),
        "the economy refuses 10.00: {refused_commit}"
    );
    assert!(events_of(&refused_commit, "accepted").is_empty());
    let state = session.state();
    assert_eq!(state["phase"], "open", "{state}");
    assert_eq!(
        state["book"]["hand-1.main"], 1_000,
        "the book stays on the felt"
    );

    // The same felt, cut to 2.00: accepted at exactly that stake.
    session.call("clear", &json!({}));
    session.chip(200);
    session.place("hand-1.main", 1);
    let dealt = session.commit();
    let accepted = events_of(&dealt, "accepted");
    assert_eq!(accepted.len(), 1, "{dealt}");
    assert_eq!(accepted[0]["stake"], 200, "staked once: {dealt}");
    let deal_state = &events_of(&dealt, "game_state")[0]["state"];
    assert_eq!(deal_state["spots"][0]["hands"][0]["stake"], 200);
    session.stand_out();
    session.audit();
    keep(&mut session, "bj03-g3");
    // The economy's book holds 2.00, not 12.00 or 4.00.
    let (_, journal) = journal(session.dir());
    let staked: i64 = journal
        .state()
        .books
        .values()
        .map(|book| book.stake.0)
        .sum();
    assert_eq!(staked, 200, "the journal's books");
}

// Journeys chosen on the twin.

/// One 0.50 Main on spot 1.
const ONE: [Placing; 1] = [(0, Bet::Main, 50)];

/// Plays `policy` on the twin until no decision is left; the decisions taken, in order.
fn script(table: &mut Table, policy: impl Fn(&Table) -> Decision) -> Vec<Decision> {
    let mut taken = Vec::new();
    while matches!(table.phase, TablePhase::Insurance | TablePhase::Player) && taken.len() < 40 {
        let decision = policy(table);
        if table.decide(decision).is_err() {
            break;
        }
        taken.push(decision);
    }
    taken
}

fn word(decision: Decision) -> &'static str {
    match decision {
        Decision::Hit => "hit",
        Decision::Stand => "stand",
        Decision::Double => "double",
        Decision::Split => "split",
        Decision::Insure => "insurance",
        Decision::DeclineInsurance => "no_insurance",
        Decision::CashOut => "cash_out",
    }
}

/// Split while the crate allows, then stand; no insurance.
fn split_all(table: &Table) -> Decision {
    if table.phase == TablePhase::Insurance {
        Decision::DeclineInsurance
    } else if table.can_decide(Decision::Split).is_ok() {
        Decision::Split
    } else {
        Decision::Stand
    }
}

fn ace_up(table: &Table) -> bool {
    table.dealer[0].rank == 1
}

/// The round on `seed` with `book`, played by the twin's `decisions`; every reply.
fn journey(
    name: &str,
    seed: &[u8; 32],
    book: &[Placing],
    decisions: &[Decision],
) -> (Session, Value, Vec<Value>) {
    let mut session = Session::open(name, seed);
    session.compose(book);
    let dealt = session.commit();
    assert_eq!(events_of(&dealt, "accepted").len(), 1, "{dealt}");
    let mut replies = Vec::new();
    for decision in decisions {
        let reply = session.decide(word(*decision));
        assert!(reply["ok"].is_object(), "{decision:?}: {reply}");
        replies.push(reply);
    }
    assert_eq!(session.state()["phase"], "open", "the round settled");
    session.audit();
    keep(&mut session, name);
    (session, dealt, replies)
}

/// With `EDGE_BJ_EVIDENCE` set to a directory, writes the session's public stream there as
/// `<name>.json`: the journey log the ticket keeps as evidence.
fn keep(session: &mut Session, name: &str) {
    if let Some(dir) = std::env::var_os("EDGE_BJ_EVIDENCE") {
        let stream = Value::Array(session.stream());
        let path = Path::new(&dir).join(format!("{name}.json"));
        let text = serde_json::to_string_pretty(&stream).unwrap_or_default();
        std::fs::write(&path, text).unwrap_or_else(|e| unreachable!("{}: {e}", path.display()));
    }
}

/// The game state the round left: its settled stage.
fn settled_state(session: &mut Session) -> Value {
    session.state()["game"].clone()
}

fn outcome_of(session: &mut Session) -> Value {
    let outcome = session.state()["history"][0].clone();
    assert_public_outcome(&outcome, &session.stream());
    outcome
}

fn stake_kinds(replies: &[Value]) -> Vec<String> {
    replies
        .iter()
        .flat_map(|reply| events_of(reply, "stake_added"))
        .map(|event| event["stake_kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn a_spot_splits_to_four_hands_with_their_creation_numbers() {
    let four = |table: &mut Table| {
        !ace_up(table) && {
            script(table, split_all);
            table.seats[0].hands.len() == 4
        }
    };
    let seed = seed_where(&ONE, four);
    let decisions = script(&mut twin(&seed, &ONE), split_all);
    let (mut session, _, replies) = journey("bj03-four", &seed, &ONE, &decisions);
    assert_eq!(stake_kinds(&replies), ["split", "split", "split"]);
    for added in replies.iter().flat_map(|r| events_of(r, "stake_added")) {
        assert_eq!(added["amount"], 50, "{added}");
    }
    let state = settled_state(&mut session);
    let ids: Vec<&str> = state["spots"][0]["hands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|hand| hand["id"].as_str())
        .collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        ["hand-1/1", "hand-1/2", "hand-1/3", "hand-1/4"],
        "{state}"
    );
    let outcome = outcome_of(&mut session);
    assert_eq!(outcome["hands"].as_array().map(Vec::len), Some(4));
    assert!(outcome["hands"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|hand| hand["from_split"] == true || hand["id"] == "hand-1/1"));
}

#[test]
fn split_aces_take_one_card_each_and_never_split_again() {
    let aces = |table: &mut Table| {
        let hand = &table.seats[0].hands[0].cards;
        !ace_up(table)
            && table.phase == TablePhase::Player
            && hand[0].rank == 1
            && hand[1].rank == 1
    };
    let seed = seed_where(&ONE, aces);
    let (mut session, dealt, replies) = journey("bj03-aces", &seed, &ONE, &[Decision::Split]);
    let offers = &events_of(&dealt, "offered")[0]["offers"];
    assert!(offers.to_string().contains("\"split\""), "{offers}");
    // One decision ends the spot: both aces stand on one card each; nothing more is offered.
    assert_eq!(stake_kinds(&replies), ["split"]);
    assert!(
        events_of(&replies[0], "offered").is_empty(),
        "{}",
        replies[0]
    );
    let state = settled_state(&mut session);
    for hand in state["spots"][0]["hands"].as_array().into_iter().flatten() {
        assert_ne!(hand["status"], "playing", "{hand}");
        assert_ne!(
            hand["status"], "natural",
            "a split hand is never a natural: {hand}"
        );
    }
    let cards = session.state()["cards"].clone();
    assert_eq!(
        cards["hand-1/1"].as_array().map(Vec::len),
        Some(2),
        "{cards}"
    );
    assert_eq!(
        cards["hand-1/2"].as_array().map(Vec::len),
        Some(2),
        "{cards}"
    );
}

#[test]
fn a_split_hand_doubles() {
    let das = |table: &mut Table| {
        let ready = !ace_up(table)
            && table.phase == TablePhase::Player
            && table.seats[0].hands[0].cards[0].rank != 1;
        ready && table.decide(Decision::Split).is_ok() && {
            let after = table.phase;
            after == TablePhase::Player && table.can_decide(Decision::Double).is_ok()
        }
    };
    let seed = seed_where(&ONE, das);
    let mut decisions = vec![Decision::Split, Decision::Double];
    let mut table = twin(&seed, &ONE);
    for decision in &decisions {
        table
            .decide(*decision)
            .unwrap_or_else(|e| unreachable!("{e}"));
    }
    decisions.extend(script(&mut table, |_| Decision::Stand));
    let (mut session, _, replies) = journey("bj03-das", &seed, &ONE, &decisions);
    assert_eq!(stake_kinds(&replies)[..2], ["split", "double"]);
    let outcome = outcome_of(&mut session);
    let first = outcome["hands"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|hand| hand["id"] == "hand-1/1")
        .cloned()
        .unwrap_or_default();
    assert_eq!(first["doubled"], true, "{outcome}");
    assert_eq!(first["stake"], 100, "{outcome}");
    assert_eq!(first["from_split"], true, "{outcome}");
}

#[test]
fn a_split_21_is_not_a_natural_and_pays_even_money() {
    let split21 = |table: &mut Table| {
        !ace_up(table)
            && table.phase == TablePhase::Player
            && table.seats[0].hands[0].cards[0].rank >= 10
            && table.decide(Decision::Split).is_ok()
            && table.seats[0]
                .hands
                .iter()
                .any(|hand| hand.cards.len() == 2 && score(&hand.cards).0 == 21)
    };
    let seed = seed_where(&ONE, split21);
    let mut table = twin(&seed, &ONE);
    let mut decisions = vec![Decision::Split];
    table
        .decide(Decision::Split)
        .unwrap_or_else(|e| unreachable!("{e}"));
    decisions.extend(script(&mut table, |_| Decision::Stand));
    let (mut session, _, _) = journey("bj03-split21", &seed, &ONE, &decisions);
    let outcome = outcome_of(&mut session);
    let twenty_one: Vec<Value> = outcome["hands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|hand| hand["total"] == 21)
        .cloned()
        .collect();
    assert!(!twenty_one.is_empty(), "{outcome}");
    for hand in twenty_one {
        assert_ne!(hand["result"], "BLACKJACK", "{hand}");
        if hand["result"] == "WIN" {
            assert_eq!(hand["gross"], 100, "1:1 on 0.50: {hand}");
        }
    }
    let state = settled_state(&mut session);
    assert!(
        state["spots"][0]["hands"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|hand| hand["status"] == "21"),
        "{state}"
    );
}

#[test]
fn insurance_on_a_natural_is_explained_taken_and_settled() {
    let natural_under_ace = |table: &mut Table| {
        ace_up(table)
            && table.phase == TablePhase::Insurance
            && score(&table.seats[0].hands[0].cards).0 == 21
    };
    let seed = seed_where(&ONE, natural_under_ace);
    let mut table = twin(&seed, &ONE);
    let mut decisions = vec![Decision::Insure];
    table
        .decide(Decision::Insure)
        .unwrap_or_else(|e| unreachable!("{e}"));
    decisions.extend(script(&mut table, |_| Decision::Stand));
    let mut session = Session::open("bj03-insure-natural", &seed);
    session.compose(&ONE);
    let dealt = session.commit();
    let deal_state = &events_of(&dealt, "game_state")[0]["state"];
    assert_eq!(deal_state["stage"], "insurance");
    let explanation = &deal_state["insurance"];
    assert_eq!(explanation["spots"], json!(["hand-1"]), "{deal_state}");
    assert_eq!(
        explanation["stake"], 25,
        "half the Main, floored: {deal_state}"
    );
    assert_eq!(explanation["line"], "Insures spot 1: +0.25", "{deal_state}");
    assert_eq!(
        explanation["natural"],
        "A natural that takes insurance is paid 1:1 whatever the dealer has",
        "{deal_state}"
    );
    assert_eq!(
        deal_state["dealer"]["totals"],
        json!([1, 11]),
        "{deal_state}"
    );
    let mut replies = Vec::new();
    for decision in &decisions {
        let reply = session.decide(word(*decision));
        assert!(reply["ok"].is_object(), "{reply}");
        replies.push(reply);
    }
    session.audit();
    keep(&mut session, "bj03-insure-natural");
    assert_eq!(stake_kinds(&replies), ["insurance"]);
    let outcome = outcome_of(&mut session);
    assert_eq!(outcome["insurance"][0]["stake"], 25, "{outcome}");
    // Paid 1:1 on the Main either way (the second critic's check of Q30): a push and
    // insurance's 2:1, or the natural's 3:2 and the insurance lost; net +0.50.
    assert_eq!(outcome["net"], 50, "{outcome}");
}

#[test]
fn an_all_natural_opening_settles_at_the_deal_and_pays_three_to_two() {
    let book: [Placing; 2] = [(0, Bet::Main, 50), (2, Bet::Main, 50)];
    let all = |table: &mut Table| {
        !ace_up(table)
            && score(&table.dealer).0 != 21
            && [0, 2]
                .iter()
                .all(|&seat| score(&table.seats[seat].hands[0].cards).0 == 21)
    };
    let seed = seed_where(&book, all);
    let mut session = Session::open("bj03-naturals", &seed);
    session.compose(&book);
    let dealt = session.commit();
    assert!(events_of(&dealt, "offered").is_empty(), "{dealt}");
    assert_eq!(events_of(&dealt, "settled").len(), 1, "{dealt}");
    session.audit();
    keep(&mut session, "bj03-naturals");
    let outcome = outcome_of(&mut session);
    for hand in outcome["hands"].as_array().into_iter().flatten() {
        assert_eq!(hand["result"], "BLACKJACK", "{hand}");
        assert_eq!(hand["gross"], 125, "0.50 back with 0.75: {hand}");
    }
    let state = settled_state(&mut session);
    assert_eq!(state["stage"], "settled");
    for spot in state["spots"].as_array().into_iter().flatten() {
        assert_eq!(spot["hands"][0]["status"], "natural", "{spot}");
        assert_eq!(spot["hands"][0]["totals"], json!([21]), "{spot}");
    }
}

#[test]
fn an_all_bust_round_turns_the_hole_card_and_draws_nothing_then_rebets() {
    let bust = |table: &mut Table| {
        !ace_up(table)
            && table.phase == TablePhase::Player
            && score(&table.dealer).0 < 17
            && {
                script(table, |_| Decision::Hit);
                score(&table.seats[0].hands[0].cards).0 > 21
            }
            && score(&table.dealer[..1]).0 < 7
    };
    let seed = seed_where(&ONE, bust);
    let decisions = script(&mut twin(&seed, &ONE), |_| Decision::Hit);
    let (mut session, dealt, replies) = journey("bj03-bust", &seed, &ONE, &decisions);
    // A soft hand is printed with both totals while it is live.
    let first = &events_of(&dealt, "game_state")[0]["state"]["spots"][0]["hands"][0];
    if first["soft"] == true {
        let total = first["total"].as_i64().unwrap_or_default();
        assert_eq!(first["totals"], json!([total - 10, total]), "{first}");
    } else {
        assert_eq!(first["totals"], json!([first["total"]]), "{first}");
    }
    let last = replies.last().cloned().unwrap_or_default();
    assert_eq!(events_of(&last, "turned").len(), 1, "{last}");
    assert!(
        events_of(&last, "dealt")
            .iter()
            .all(|card| card["spot"] != "dealer"),
        "the dealer draws nothing: {last}"
    );
    let outcome = outcome_of(&mut session);
    assert_eq!(outcome["hands"][0]["result"], "BUST");
    assert_eq!(outcome["net"], -50);

    // Rebet restores the last accepted book, onto an empty felt only.
    let rebet = session.call("rebet", &json!({}));
    assert!(rebet["ok"].is_object(), "{rebet}");
    assert_eq!(session.book(), json!({"hand-1.main": 50}));
    refused(&session.call("rebet", &json!({})), "book_not_empty");
}

/// Q17: every Main the book can hold pays a natural in whole cents, by the crate's own
/// settlement on a recorded shoe.
#[test]
fn every_main_pays_a_natural_in_whole_cents() {
    use craps_terminal::blackjack::rules::Card;
    let card = |rank, suit| Card { rank, suit };
    for stake in (50..=Bet::Main.maximum()).step_by(50) {
        let mut table = Table::new(0);
        table.balance = Bet::Main.maximum() * 2;
        let gross = table
            .replay_cards(vec![card(1, 0), card(9, 1), card(13, 2), card(8, 3)])
            .and_then(|()| table.place(0, Bet::Main, stake))
            .and_then(|()| table.deal())
            .and_then(|()| table.reveal_opening())
            .ok()
            .and_then(|()| table.projected_settlements())
            .and_then(|results| results.into_iter().find(|r| r.hand == Some(0)))
            .map(|result| result.gross);
        assert_eq!(gross.map(|g| g * 2), Some(stake * 5), "{stake}");
    }
}

/// Q102/Q103: a decision the crate refuses on the hand in turn is listed with its reason in
/// the game state (the seam's offers carry only funding reasons), never hidden.
#[test]
fn the_game_state_lists_each_unavailable_decision_with_its_reason() {
    let plain = |table: &mut Table| {
        let cards = &table.seats[0].hands[0].cards;
        let ready = !ace_up(table)
            && table.phase == TablePhase::Player
            && cards[0].rank.min(10) != cards[1].rank.min(10);
        ready && table.decide(Decision::Hit).is_ok() && {
            let after = table.phase;
            after == TablePhase::Player
        }
    };
    let seed = seed_where(&ONE, plain);
    let mut session = Session::open("bj03-reasons", &seed);
    session.compose(&ONE);
    let dealt = session.commit();
    let state = &events_of(&dealt, "game_state")[0]["state"];
    assert_eq!(
        state["unavailable"],
        json!([{"action": "split", "target": "hand-1/1", "reason": "Split needs two cards of the same value"}]),
        "{state}"
    );
    let hit = session.decide("hit");
    let state = &events_of(&hit, "game_state")[0]["state"];
    assert_eq!(
        state["unavailable"],
        json!([
            {"action": "double", "target": "hand-1/1", "reason": "Double needs two cards"},
            {"action": "split", "target": "hand-1/1", "reason": "Split needs two cards of the same value"},
        ]),
        "{state}"
    );
    // Deciding one is refused by the seam as not offered: it is not an offer.
    let refused_split = session.decide("split");
    assert_eq!(
        refused_split["refused"]["rule"], "not_offered",
        "{refused_split}"
    );
    session.stand_out();
    assert!(
        session.state()["game"]["unavailable"].is_null()
            || session.state()["game"]["unavailable"] == json!([])
    );
}

// The listing, the quote and what a shared shoe refuses.

const SHARED_SHOE: &str = "Runs unavailable · rounds share a shoe";

#[test]
fn the_listing_quote_projection_and_ultra_say_the_shoe_is_shared() {
    let mut session = Session::open("bj03-listing", &[0x3c; 32]);
    let tables = session.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|t| t["game"] == GAME)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        listing["round"], "Five hands against the dealer's hole card, from an eight-deck shoe",
        "{tables}"
    );
    assert_eq!(listing["projection"]["reason"], SHARED_SHOE, "{listing}");
    assert_eq!(listing["runs"]["reason"], SHARED_SHOE, "{listing}");

    session.compose(&[(0, Bet::Main, 100), (0, Bet::PerfectPairs, 50)]);
    let projected = session.call("project", &json!({"runs": 10}));
    assert_eq!(projected["refused"]["reason"], SHARED_SHOE, "{projected}");
    let ultra = session.call("set_rate", &json!({"rate": "ultra"}));
    // The listing's Runs reason, served whole (S3 R4, shared-server reconcile ca9c784).
    assert_eq!(ultra["refused"]["reason"], SHARED_SHOE, "{ultra}");
    let quote = session.call("quote", &json!({}));
    // Every Main's tooltip quotes, with the crate's figures.
    for seat in 0..5 {
        let id = target(seat, Bet::Main);
        let tooltip = session.call("quote", &json!({"target": id}));
        assert_eq!(tooltip["ok"]["target"]["id"], json!(id), "{tooltip}");
        assert_eq!(tooltip["ok"]["target"]["limit"], 500_000, "{tooltip}");
        // The Main's payout as the felt prints it, never a bare 1 to 1 (BJ-05).
        assert_eq!(
            tooltip["ok"]["target"]["payout_line"], "Blackjack 3:2 / Win 1:1",
            "{tooltip}"
        );
    }
    let quote = &quote["ok"]["quote"];
    assert_eq!(quote["stake"], 150);
    assert_eq!(quote["credit"], "0", "no EDGE at a shoe table: {quote}");
    assert_eq!(quote["expected_cost"], "unpriced", "{quote}");
    // F24: the quote line's reasons are the economy's codes (CR-BJ6 §3), no Blackjack words.
    assert_eq!(quote["unpriced"], "policy_estimate", "{quote}");
    assert!(
        quote["eligibility"]["status"].as_str() != Some("earns"),
        "{quote}"
    );
}

/// A side bet's tooltip (CR-BJ6 §2, BJ-22 item 5): priced beside its spot's Main as the book
/// holds it (the economy's prerequisite), its live limit read on its own leg
/// (`GameModule::target_limit_request`). Without a Main it is refused `side_needs_main`;
/// while the hole card is down, `bets_closed` (BJ-22).
#[test]
fn a_side_bets_tooltip_quotes_beside_its_main_on_every_spot() {
    let lines = [
        (
            Bet::PerfectPairs,
            "Mixed pair 6:1 / Coloured pair 12:1 / Same-suit pair 25:1",
        ),
        (
            Bet::TwentyOneThree,
            "Flush 5:1 / Straight 10:1 / Three of a kind 30:1 / Straight flush 40:1 / Suited three of a kind 100:1",
        ),
    ];
    let mut session = Session::open("bj03-side-tooltip", &[0x3c; 32]);
    for seat in 0..5 {
        for (bet, line) in lines {
            let id = target(seat, bet);
            session.call("clear", &json!({}));
            let alone = session.call("quote", &json!({"target": id}));
            refused(&alone, "side_needs_main");
            session.compose(&[(seat, Bet::Main, 100)]);
            session.chip(50);
            let tooltip = session.call("quote", &json!({"target": id}));
            let quoted = &tooltip["ok"]["target"];
            assert_eq!(quoted["id"], json!(id), "{tooltip}");
            assert_eq!(quoted["payout_line"], line, "{tooltip}");
            assert_eq!(quoted["limit"], 50_000, "{tooltip}");
            assert_eq!(quoted["stake"], 0, "{tooltip}");
            let live = quoted["live_maximum"].as_i64().unwrap_or_default();
            assert!(live > 0 && live <= 50_000, "{tooltip}");
            // The cost row prices the chip beside the Main the book holds.
            assert_eq!(quoted["cost"]["stake"], 150, "{tooltip}");
            assert_eq!(quoted["admissibility"], json!({"ok": true}), "{tooltip}");
        }
    }
    // While the hole card is down the tooltip names nothing (BJ-22).
    let book = [(0, Bet::Main, 100)];
    let seed = seed_where(&book, |table| table.phase == TablePhase::Player);
    let mut session = Session::open("bj03-side-tooltip-closed", &seed);
    session.compose(&book);
    assert!(session.commit()["ok"].is_object());
    for (bet, _) in lines {
        refused(
            &session.call("quote", &json!({"target": target(0, bet)})),
            "bets_closed",
        );
    }
}

/// The ticket's `project` refusal in the economy's words: the listing's `SharedShoe` reason
/// (CR-BJ6 §1, answered by the S4 follow-up `g/seam/S4-project-reason`), not the projection
/// worker's developer reservation.
#[test]
fn project_is_refused_with_the_shared_shoe_reason() {
    let mut session = Session::open("bj03-project", &[0x3c; 32]);
    session.compose(&ONE);
    let projected = session.call("project", &json!({"runs": 10}));
    assert_eq!(
        projected["refused"]["rule"], "projection_unavailable",
        "{projected}"
    );
    assert_eq!(projected["refused"]["reason"], SHARED_SHOE, "{projected}");
}

#[test]
fn pending_side_wins_cannot_fund_a_decision_before_settlement() {
    let book = [(0, Bet::Main, 100), (0, Bet::PerfectPairs, 50)];
    for action in ["double", "split", "insurance"] {
        let seed = seed_where(&book, |table| {
            let phase = if action == "insurance" {
                TablePhase::Insurance
            } else {
                TablePhase::Player
            };
            table.phase == phase
                && table
                    .settlements
                    .iter()
                    .any(|r| r.hand.is_none() && r.gross >= 100)
                && table
                    .can_decide(match action {
                        "double" => Decision::Double,
                        "split" => Decision::Split,
                        _ => Decision::Insure,
                    })
                    .is_ok()
        });
        let mut session = Session::open(&format!("bj03-pending-{action}"), &seed);
        let available = session.state()["balance"].as_i64().unwrap_or_default();
        let withdrawn = session.call("withdraw", &json!({"amount": available - 150}));
        assert!(withdrawn["ok"].is_object(), "{withdrawn}");
        session.compose(&book);
        let dealt = session.commit();
        assert!(dealt["ok"].is_object(), "{dealt}");
        let before = session.state();
        let offer = before["offers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|o| o["action"] == action)
            .cloned()
            .unwrap_or_default();
        assert!(
            offer["unavailable"]
                .as_str()
                .is_some_and(|s| s.contains("side-bet wins are paid at settlement")),
            "{offer}"
        );
        let denied = session.decide(action);
        refused(&denied, "insufficient_balance");
        assert!(
            denied["refused"]["reason"]
                .as_str()
                .is_some_and(|s| s.contains("side-bet wins are paid at settlement")),
            "{denied}"
        );
        assert_eq!(session.state()["balance"], before["balance"]);
        assert!(events_of(&denied, "stake_added").is_empty());
        session.stand_out();
        session.audit();
        keep(&mut session, &format!("bj03-pending-{action}"));
    }
}

#[test]
fn rebet_revalidates_spendable_and_a_refused_commit_preserves_the_last_accepted_book() {
    let mut session = Session::open("bj03-rebet-atomic", &[0x3c; 32]);
    session.compose(&ONE);
    let dealt = session.commit();
    assert!(dealt["ok"].is_object(), "{dealt}");
    session.stand_out();
    session.audit();
    let available = session.state()["balance"].as_i64().unwrap_or_default();
    assert!(session.call("withdraw", &json!({"amount": available - 25}))["ok"].is_object());
    let denied = session.call("rebet", &json!({}));
    refused(&denied, "insufficient_balance");
    assert_eq!(session.book(), json!({}));
    assert!(session.call("deposit", &json!({"amount": available - 25}))["ok"].is_object());
    assert!(session.call("rebet", &json!({}))["ok"].is_object());
    assert_eq!(session.book(), json!({"hand-1.main": 50}));
    session.call("clear", &json!({}));
    session.chip(500);
    session.place("hand-3.main", 2);
    let denied = session.commit();
    // The economy refuses the committed book (its variance limit binds below 10.00 here):
    // a refused commit, not a refused edit, and nothing is staked.
    assert!(denied["refused"].is_object(), "{denied}");
    assert_eq!(events_of(&denied, "committed").len(), 1, "{denied}");
    assert!(events_of(&denied, "dealt").is_empty(), "{denied}");
    session.call("clear", &json!({}));
    assert!(session.call("rebet", &json!({}))["ok"].is_object());
    assert_eq!(session.book(), json!({"hand-1.main": 50}));
}

/// The browser's words contract (`web/src/games/blackjack/fixtures/refusals.json`, BJ-17) is the
/// server's own (BJ-05): each shared code the felt reacts to, produced here, gives exactly a
/// reason the contract lists for that code, and every listed reason is one the server gives.
#[test]
fn the_refusal_words_are_the_browsers_contract() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/blackjack/fixtures/refusals.json");
    let contract: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_default())
        .unwrap_or_default();
    assert!(
        contract.is_object(),
        "the words contract at {}",
        path.display()
    );
    let words = |code: &str| -> Vec<String> {
        let listed = contract[code]["words"].as_array();
        assert!(listed.is_some(), "{code} has words");
        listed
            .into_iter()
            .flatten()
            .map(|w| w.as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let mut given: Vec<(String, String)> = Vec::new();
    let mut note = |reply: &Value, rule: &str| {
        refused(reply, rule);
        let reason = reply["refused"]["reason"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        given.push((rule.to_owned(), reason));
    };
    let mut session = Session::open("bj05-refusal-words", &[0x3c; 32]);
    // A side bet without its Main, and a Main removal under side bets.
    session.chip(50);
    let side = session.place(&target(1, Bet::PerfectPairs), 1);
    note(&side, "side_needs_main");
    session.compose(&[(1, Bet::Main, 50), (1, Bet::PerfectPairs, 50)]);
    let removal = session.call("remove", &json!({"target": target(1, Bet::Main)}));
    note(&removal, "side_needs_main");
    // A side bet past its maximum.
    session.call("clear", &json!({}));
    session.compose(&[(0, Bet::Main, 50)]);
    session.chip(10_000);
    for _ in 0..5 {
        let placed = session.place(&target(0, Bet::PerfectPairs), 1);
        assert!(placed["ok"].is_object(), "{placed}");
    }
    let limit = session.place(&target(0, Bet::PerfectPairs), 1);
    note(&limit, "target_limit");
    // The balance (1,000.00 on the development ledger).
    session.call("clear", &json!({}));
    for _ in 0..10 {
        let placed = session.place(&target(2, Bet::Main), 1);
        assert!(placed["ok"].is_object(), "{placed}");
    }
    let short = session.place(&target(2, Bet::Main), 1);
    note(&short, "insufficient_balance");
    // An empty book's commit.
    session.call("clear", &json!({}));
    let empty = session.call("commit", &json!({}));
    note(&empty, "empty_book");
    // A placement while the hand is played.
    session.compose(&[(2, Bet::Main, 100)]);
    let dealt = session.call("commit", &json!({}));
    assert!(dealt["ok"].is_object(), "{dealt}");
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let closed = session.place(&target(3, Bet::Main), 1);
    note(&closed, "bets_closed");
    for (rule, reason) in &given {
        assert!(
            words(rule).contains(reason),
            "{rule}: the server says {reason:?}; the contract lists {:?}",
            words(rule)
        );
    }
    for code in [
        "target_limit",
        "insufficient_balance",
        "side_needs_main",
        "bets_closed",
        "empty_book",
    ] {
        for listed in words(code) {
            assert!(
                given
                    .iter()
                    .any(|(rule, reason)| rule == code && *reason == listed),
                "{code}: the contract lists {listed:?}, which the server never gave"
            );
        }
    }
}

/// BJ-25 #6: the felt prints the terms the server pays. The table serves its printed roster
/// on `table_opened` and in the snapshot: every target's minimum, limit and payout lines, the
/// checked-in roster artifact's figures, so the browser keeps no numeric copy of its own.
#[test]
fn the_served_table_carries_the_printed_roster() {
    let mut session = Session::open("bj25-printed", &[0x25; 32]);
    let artifact: Value = serde_json::from_str(
        &edge_table_server::games::blackjack::roster::artifact_json().unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(artifact["targets"].as_array().map(Vec::len), Some(15));
    let state = session.state();
    assert_eq!(state["printed"], artifact, "{state}");
    let events = session.call("events", &json!({"since": 0}));
    let opened = events["events"]
        .as_array()
        .and_then(|events| events.iter().find(|e| e["kind"] == "table_opened"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(opened["printed"], artifact, "{opened}");
    // The figures the felt prints: PAIRS' lines and a side bet's limit, as the server pays.
    let pairs = &state["printed"]["targets"][1];
    assert_eq!(pairs["id"], "hand-1.perfect-pairs");
    assert_eq!(pairs["limit"], 50_000);
    assert_eq!(
        pairs["printed"][2],
        json!({"name": "Same-suit pair", "pays": 25, "per": 1})
    );
}
