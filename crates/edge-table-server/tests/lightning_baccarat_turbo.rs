//! This table's Turbo (LB-09; spec "Timing"; grill Q61, Q88, Q89, Q91, F9), through the Table
//! Server's own interface on the local ledger. The reference has one rate, so Turbo is EDGE's
//! design and its tests assert order and EDGE's own bands, not a measurement:
//! - the served cadence has Normal and Turbo; Turbo's `source` says "EDGE design, no reference
//!   rate" and names its decision;
//! - `set_rate(turbo)` is accepted; Ultra is refused with the Runs reason ("rounds share a
//!   shoe");
//! - Turbo's beats follow Q88 (gallery at once over 0.6 s, landings 0.25 s apart, pairs turned
//!   together, a third card 0.4 s after the last turn, the Result 0.3 s after the last turn
//!   unmatched, credit 0.9 s and bets open 2.0 s after the Result), in order, every card still
//!   dealt and turned, and a coup lasts about 6–7.5 s;
//! - a coup committed at Turbo is stamped at Turbo's beats for its shape, and a rate chosen
//!   during a reveal applies from the next coup;
//! - over random books, Normal and Turbo coups on one seed are equal but for time (Q61).
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    games::lightning_baccarat::cadence::{Shape, Timeline, NORMAL, TURBO},
    protocol::Rate,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const GAME: &str = "lightning-baccarat";

fn server(seed: u8) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let opened = server
        .execute("test", Command::OpenTable { game: GAME.into() })
        .to_json();
    assert!(opened["ok"].is_object(), "{opened}");
    server
}

fn served(server: &TableServer) -> Value {
    server
        .snapshot()
        .table
        .as_ref()
        .map(|t| t.cadence.clone())
        .unwrap_or_default()
}

fn set_rate(server: &mut TableServer, rate: Rate) -> Value {
    server.execute("test", Command::SetRate { rate }).to_json()
}

#[test]
fn the_table_serves_normal_and_turbo_and_labels_turbo_as_edges_design() {
    let cadence = served(&server(3));
    let rates = cadence["rates"]
        .as_object()
        .map(|r| r.keys().cloned().collect::<Vec<_>>());
    assert_eq!(rates, Some(vec!["normal".to_owned(), "turbo".to_owned()]));
    let turbo = &cadence["source"]["turbo"];
    assert_eq!(
        turbo["design"], "EDGE design, no reference rate",
        "{cadence}"
    );
    assert!(
        turbo["decided"].as_str().is_some_and(|d| d.contains("Q88")),
        "{turbo}"
    );
    // The arc stays readable at Turbo (F9): its travel and afterglow are named.
    assert!(
        turbo["arc"].as_str().is_some_and(|a| a.contains("120 ms")),
        "{turbo}"
    );
    // The shell offers a rate the table times for its backend.
    let local = &cadence["rates"]["turbo"]["local"];
    assert!(
        local.is_object() && local.get("pending").is_none(),
        "{cadence}"
    );
    assert_eq!(local["turns"]["pairs_together"], true, "{local}");
    assert_eq!(
        cadence["rates"]["normal"]["local"]["turns"]["pairs_together"],
        false
    );
}

#[test]
fn turbo_is_accepted_and_ultra_is_refused_with_the_runs_reason() {
    let mut server = server(4);
    let turbo = set_rate(&mut server, Rate::Turbo);
    assert_eq!(turbo["ok"]["rate"], "turbo", "{turbo}");
    let ultra = set_rate(&mut server, Rate::Ultra);
    assert_eq!(ultra["refused"]["rule"], "rate_unavailable", "{ultra}");
    let reason = ultra["refused"]["reason"].as_str().unwrap_or_default();
    assert!(
        reason.contains("Runs") && reason.contains("rounds share a shoe"),
        "{reason}"
    );
    // The refusal changed nothing: the session stays at Turbo.
    assert_eq!(server.snapshot().rate, Rate::Turbo);
    let normal = set_rate(&mut server, Rate::Normal);
    assert_eq!(normal["ok"]["rate"], "normal", "{normal}");
}

/// Every coup shape: 1–5 charged cards, 4–6 table cards, a match or not, among the first four
/// and on each third card.
fn shapes() -> Vec<Shape> {
    let mut out = Vec::new();
    for charged in 1..=5 {
        for thirds in [
            vec![],
            vec![false],
            vec![true],
            vec![false, false],
            vec![false, true],
            vec![true, false],
            vec![true, true],
        ] {
            for first_four_match in [false, true] {
                out.push(Shape {
                    charged,
                    first_four_match,
                    thirds: thirds.clone(),
                });
            }
        }
    }
    out
}

/// Q88's beats, in ms (the design, an independent source): the relations a Turbo coup keeps.
const LANDING_APART: u64 = 250;
const GALLERY_OVER: u64 = 600;
const THIRD_AFTER_LAST_TURN: u64 = 400;
const RESULT_AFTER_LAST_TURN: u64 = 300;
const BETS_OPEN_AFTER_RESULT: u64 = 2_000;
/// EDGE's band for a coup's length, Commit to bets open: "about 6–7.5 s" (Q88); the rare coup
/// whose two third cards both match (two arcs, the strike's hold between) runs to 7.9 s.
const COUP_MS: (u64, u64) = (5_800, 7_900);
const COUP_USUAL_MS: u64 = 7_500;
/// The card's turn at Turbo in the browser's Turbo style (`planner.ts` `TURBO_STYLE.turn`): the
/// arc leaves as the turn completes.
const TURBO_TURN: u64 = 250;

fn ordered(t: &Timeline, what: &str) {
    let mut beats = vec![t.charged, t.last_settled, t.deal];
    beats.extend(t.landings);
    beats.extend(t.turns);
    for (lands, turned) in &t.thirds {
        beats.extend([*lands, *turned]);
    }
    beats.push(t.result);
    beats.push(t.bets_open);
    assert!(beats.windows(2).all(|w| w[0] <= w[1]), "{what}: {beats:?}");
    for s in &t.strikes {
        assert!(*s > t.turns[3] && *s < t.result, "{what}: strike {s}");
    }
}

#[test]
fn every_turbo_coup_keeps_q88s_beats_in_order_inside_edges_bands() {
    for shape in shapes() {
        let what = format!("{shape:?}");
        let t = TURBO.timeline(&shape);
        let n = NORMAL.timeline(&shape);
        ordered(&t, &what);
        // The gallery: every charged card at once, settled over 0.6 s.
        assert_eq!(t.last_settled - t.charged, GALLERY_OVER, "{what}");
        // Every card is still dealt and turned (Q89): 0.25 s between landings, pairs together.
        assert_eq!(t.thirds.len(), shape.thirds.len(), "{what}");
        for w in t.landings.windows(2) {
            assert_eq!(w[1] - w[0], LANDING_APART, "{what}");
        }
        assert_eq!(
            t.turns[0], t.turns[1],
            "{what}: the Player pair turns together"
        );
        assert_eq!(
            t.turns[2], t.turns[3],
            "{what}: the Banker pair turns together"
        );
        assert!(t.turns[2] > t.turns[0], "{what}: Player before Banker");
        if let Some((lands, _)) = t.thirds.first() {
            if !shape.first_four_match {
                assert_eq!(lands - t.turns[3], THIRD_AFTER_LAST_TURN, "{what}");
            }
        }
        let last_turn = t.thirds.last().map_or(t.turns[3], |(_, turned)| *turned);
        if !shape.matched() {
            assert_eq!(t.result - last_turn, RESULT_AFTER_LAST_TURN, "{what}");
        }
        assert_eq!(t.bets_open - t.result, BETS_OPEN_AFTER_RESULT, "{what}");
        // The compound beats: one after the first four when they match, one per matching third.
        assert_eq!(
            t.strikes.len(),
            usize::from(shape.first_four_match) + shape.thirds.iter().filter(|m| **m).count(),
            "{what}"
        );
        // About 6–7.5 s a coup, and never longer than Normal.
        assert!(
            (COUP_MS.0..=COUP_MS.1).contains(&t.bets_open),
            "{what}: {} ms",
            t.bets_open
        );
        if shape.thirds != [true, true] || shape.first_four_match {
            assert!(t.bets_open <= COUP_USUAL_MS, "{what}: {} ms", t.bets_open);
        }
        assert!(t.bets_open < n.bets_open && t.result < n.result, "{what}");
    }
}

#[test]
fn the_arc_stays_readable_at_turbo() {
    // F9: a matching card's arc (travel 120 ms, afterglow 300 ms) leaves as its turn completes
    // and is over before the Result, at every shape.
    let served = edge_table_server::games::lightning_baccarat::cadence::served();
    let arc = &served["rates"]["turbo"]["local"]["arc"];
    assert_eq!(arc["travel"], 0.12, "{arc}");
    assert_eq!(arc["afterglow"], 0.3, "{arc}");
    for shape in shapes().into_iter().filter(Shape::matched) {
        let t = TURBO.timeline(&shape);
        let last_matching_turn = shape
            .thirds
            .iter()
            .zip(&t.thirds)
            .filter(|(m, _)| **m)
            .map(|(_, (_, turned))| *turned)
            .chain(shape.first_four_match.then_some(t.turns[3]))
            .max()
            .unwrap_or_default();
        assert!(
            t.result >= last_matching_turn + TURBO_TURN + 120 + 300,
            "{shape:?}: the arc is cut by the Result"
        );
    }
}

fn place(server: &mut TableServer, target: &str, chips: u32) -> Value {
    server
        .execute(
            "test",
            Command::Place {
                target: target.into(),
                chips,
            },
        )
        .to_json()
}

fn commit(server: &mut TableServer) -> Vec<Value> {
    let reply = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    reply["events"].as_array().cloned().unwrap_or_default()
}

/// A committed coup's shape from its public outcome and its stamps after the Commit.
fn stamped(events: &[Value]) -> Option<(Rate, Shape, Timeline)> {
    let committed = events.iter().find(|e| e["kind"] == "committed")?;
    let at = committed["at"].as_u64()?;
    let rate: Rate = serde_json::from_value(committed["rate"].clone()).ok()?;
    let outcome = events.iter().find(|e| e["kind"] == "outcome_determined")?;
    let o = &outcome["outcome"];
    let arcs_at = |spot: &str, index: u64| {
        o["arcs"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|a| a["spot"] == spot && a["index"].as_u64() == Some(index))
    };
    let shape = Shape {
        charged: o["charged"].as_array().map_or(0, Vec::len),
        first_four_match: (0..2).any(|i| arcs_at("player", i) || arcs_at("banker", i)),
        thirds: ["player", "banker"]
            .into_iter()
            .filter(|spot| o[*spot].as_array().map_or(0, Vec::len) == 3)
            .map(|spot| arcs_at(spot, 2))
            .collect(),
    };
    let offsets = |kind: &str| -> Vec<u64> {
        events
            .iter()
            .filter(|e| e["kind"] == kind)
            .filter_map(|e| e["reveal_at"].as_u64())
            .map(|r| r - at)
            .collect()
    };
    let (dealt, turned) = (offsets("dealt"), offsets("turned"));
    let charged = events
        .iter()
        .find(|e| {
            e["kind"] == "game_state"
                && e["state"]["charged"]
                    .as_array()
                    .is_some_and(|c| !c.is_empty())
        })
        .and_then(|e| e["reveal_at"].as_u64())
        .map(|r| r - at)?;
    let result = outcome["reveal_at"].as_u64()? - at;
    let cadence = if rate == Rate::Turbo { TURBO } else { NORMAL };
    let expected = cadence.timeline(&shape);
    let timeline = Timeline {
        charged,
        landings: [0, 1, 2, 3].map(|i| dealt[i]),
        turns: [0, 1, 2, 3].map(|i| turned[i]),
        thirds: dealt[4..]
            .iter()
            .zip(&turned[4..])
            .map(|(d, t)| (*d, *t))
            .collect(),
        result,
        ..expected
    };
    Some((rate, shape, timeline))
}

#[test]
fn a_coup_committed_at_turbo_is_stamped_at_turbos_beats_and_a_change_applies_from_the_next() {
    let mut server = server(7);
    // A Normal coup; Turbo is chosen while it is still being revealed (its stamps are ahead of
    // the clock), and the coup keeps Normal.
    assert!(place(&mut server, "player", 1)["ok"].is_object());
    let first = commit(&mut server);
    assert_eq!(set_rate(&mut server, Rate::Turbo)["ok"]["rate"], "turbo");
    let (rate, shape, t) = stamped(&first).unwrap_or_else(|| unreachable!("{first:?}"));
    assert_eq!(rate, Rate::Normal);
    assert_eq!(t, NORMAL.timeline(&shape), "the first coup keeps Normal");
    // Every following coup is stamped at Turbo's beats for its shape.
    let (mut thirds, mut matched) = (0, 0);
    let mut coups = Vec::new();
    for coup in 0..12 {
        assert!(
            place(&mut server, "banker", 1)["ok"].is_object(),
            "coup {coup}"
        );
        let events = commit(&mut server);
        let (rate, shape, t) = stamped(&events).unwrap_or_else(|| unreachable!("{events:?}"));
        assert_eq!(rate, Rate::Turbo, "coup {coup}");
        assert_eq!(t, TURBO.timeline(&shape), "coup {coup} {shape:?}");
        thirds += shape.thirds.len();
        matched += usize::from(shape.matched());
        coups.push(reveal_of(&events));
    }
    assert!(thirds > 0 && matched > 0, "{thirds} {matched}");
    the_web_fixture_is(&Value::Array(coups));
    // Back to Normal from the next coup.
    assert_eq!(set_rate(&mut server, Rate::Normal)["ok"]["rate"], "normal");
    assert!(place(&mut server, "player", 1)["ok"].is_object());
    let events = commit(&mut server);
    let (rate, shape, t) = stamped(&events).unwrap_or_else(|| unreachable!("{events:?}"));
    assert_eq!(rate, Rate::Normal);
    assert_eq!(t, NORMAL.timeline(&shape));
}

/// A coup's reveal as the browser's planner reads it (`coupFacts`): its `committed`, charged
/// cards, cards and outcome, the Commit at 0 and every stamp in ms after it.
fn reveal_of(events: &[Value]) -> Value {
    let at = events
        .iter()
        .find(|e| e["kind"] == "committed")
        .and_then(|e| e["at"].as_u64())
        .unwrap_or_default();
    let kinds = [
        "committed",
        "game_state",
        "dealt",
        "turned",
        "outcome_determined",
    ];
    Value::Array(
        events
            .iter()
            .filter(|e| kinds.iter().any(|k| e["kind"] == *k))
            .map(|e| {
                let mut e = e.clone();
                if let Some(map) = e.as_object_mut() {
                    map.remove("seq");
                    if map.contains_key("at") {
                        map.insert("at".into(), 0.into());
                    }
                    if let Some(r) = map.get("reveal_at").and_then(Value::as_u64) {
                        map.insert("reveal_at".into(), (r - at).into());
                    }
                }
                e
            })
            .collect(),
    )
}

/// The browser's Turbo planner tests read real Turbo coups from a fixture; it is these coups
/// exactly (`LB_BLESS_CADENCE=1` rewrites it).
fn the_web_fixture_is(coups: &Value) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/lightning-baccarat/fixtures/turbo-coups.json");
    if std::env::var_os("LB_BLESS_CADENCE").is_some() {
        let text = serde_json::to_string_pretty(coups).unwrap_or_default() + "\n";
        std::fs::write(&path, text).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let fixture: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    assert_eq!(
        &fixture,
        coups,
        "{} differs from the served Turbo coups",
        path.display()
    );
}

/// What a reply did, with its time removed: its events without their stamps, the Commit's
/// clock, its rate and the stream's sequence numbers (the Turbo session has one more event,
/// its `rate_changed`), and its answer or refusal.
fn timeless(reply: &Value) -> Value {
    let events: Vec<Value> = reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| {
            let mut e = event.clone();
            if let Some(map) = e.as_object_mut() {
                for key in ["reveal_at", "at", "rate", "seq"] {
                    map.remove(key);
                }
            }
            e
        })
        .collect();
    serde_json::json!({ "events": events, "ok": reply["ok"], "refused": reply["refused"] })
}

/// A small deterministic generator for the books (xorshift).
struct Books(u64);

impl Books {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn book(&mut self) -> Vec<(&'static str, u32)> {
        const TARGETS: [&str; 5] = ["player", "banker", "tie", "player_pair", "banker_pair"];
        let n = 1 + self.next() % 3;
        (0..n)
            .map(|_| {
                let target = TARGETS[usize::try_from(self.next() % 5).unwrap_or(0)];
                (target, 1 + u32::try_from(self.next() % 3).unwrap_or(0))
            })
            .collect()
    }
}

fn committed_at(reply: &Value) -> u64 {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e["kind"] == "committed")
        .and_then(|e| e["at"].as_u64())
        .unwrap_or_default()
}

#[test]
fn over_random_books_normal_and_turbo_differ_only_in_time() {
    // Q61: the same seed and the same books at Normal and at Turbo give the same quotes,
    // refusals, cards, outcomes, settlements and credits; only the stamps differ.
    for seed in [11_u8, 12, 13] {
        let mut normal = server(seed);
        let mut turbo = server(seed);
        assert_eq!(set_rate(&mut turbo, Rate::Turbo)["ok"]["rate"], "turbo");
        let mut books = Books(0x9e37_79b9_7f4a_7c15 ^ u64::from(seed));
        let mut stamps_differ = 0;
        for coup in 0..6 {
            for (target, chips) in books.book() {
                let a = place(&mut normal, target, chips);
                let b = place(&mut turbo, target, chips);
                assert_eq!(timeless(&a), timeless(&b), "seed {seed} coup {coup}");
            }
            let quote_a = normal.execute("test", Command::Quote).to_json();
            let quote_b = turbo.execute("test", Command::Quote).to_json();
            assert_eq!(
                timeless(&quote_a),
                timeless(&quote_b),
                "seed {seed} coup {coup}: quote"
            );
            let commit = |s: &mut TableServer| {
                s.execute("test", Command::Commit { quote_id: None })
                    .to_json()
            };
            let (a, b) = (commit(&mut normal), commit(&mut turbo));
            assert_eq!(timeless(&a), timeless(&b), "seed {seed} coup {coup}");
            let result = |r: &Value| {
                r["events"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|e| e["kind"] == "outcome_determined")
                    .map(|e| e["reveal_at"].as_u64().unwrap_or_default() - committed_at(r))
            };
            if let (Some(ra), Some(rb)) = (result(&a), result(&b)) {
                assert!(rb < ra, "seed {seed} coup {coup}: Turbo's Result is sooner");
                stamps_differ += 1;
            }
            let clear = |s: &mut TableServer| s.execute("test", Command::Clear).to_json();
            assert_eq!(timeless(&clear(&mut normal)), timeless(&clear(&mut turbo)));
        }
        assert!(stamps_differ > 0, "seed {seed}: no coup was dealt");
        assert_eq!(
            normal.snapshot().balance,
            turbo.snapshot().balance,
            "seed {seed}"
        );
    }
}
