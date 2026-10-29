//! This table's Normal cadence (LB-07; spec "Timing"; grill Q62–Q72, Q109, F7, F8), through the
//! Table Server's own interface on the local ledger:
//! - the served cadence names the measured bands it comes from (file, profile, device) and
//!   labels the values that are EDGE's, the one-charged-card gallery among them (Q66);
//! - every served Normal number lies inside its row's [min − tolerance, max + tolerance] of
//!   `games/lightning-baccarat/validation/cadence-bands.json`;
//! - every dealt coup's `reveal_at` stamps (landings, turns, third cards, the Result) and its
//!   cycle to bets open lie inside the measured rows of its branch (charged-card count,
//!   table-card count, match);
//! - the table has Normal and EDGE's Turbo, never Ultra (Turbo's own tests are
//!   `lightning_baccarat_turbo.rs`, LB-09).
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    games::lightning_baccarat::cadence::{Shape, Timeline, NORMAL},
    protocol::Rate,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;
use std::sync::OnceLock;

const GAME: &str = "lightning-baccarat";
const BANDS_PATH: &str = "games/lightning-baccarat/validation/cadence-bands.json";
const BANDS: &str = include_str!("../../../games/lightning-baccarat/validation/cadence-bands.json");

fn bands() -> &'static Value {
    static PARSED: OnceLock<Value> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_json::from_str(BANDS).unwrap_or_else(|e| unreachable!("cadence-bands.json: {e}"))
    })
}

/// The desktop Normal row `beat` of `branch`, widened by its tolerance, in ms.
fn row(beat: &str, branch: &str) -> Option<(f64, f64)> {
    let rows = bands()["profiles"]["normal"]["desktop"]["beats"]
        .as_array()?
        .clone();
    let row = rows
        .iter()
        .find(|row| row["beat"] == beat && row["branch"] == branch)?;
    let tol = row["tolerance_ms"].as_f64()?;
    Some((
        row["observed"]["min"].as_f64()? - tol,
        row["observed"]["max"].as_f64()? + tol,
    ))
}

fn band(beat: &str, branch: &str) -> (f64, f64) {
    row(beat, branch).unwrap_or_else(|| unreachable!("no row {beat}/{branch}"))
}

fn within(ms: f64, beat: &str, branch: &str, what: &str) {
    let (lo, hi) = band(beat, branch);
    assert!(
        ms >= lo - 1e-6 && ms <= hi + 1e-6,
        "{what}: {ms} ms outside {beat}/{branch} [{lo}, {hi}]"
    );
}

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

/// The served cadence table.
fn served() -> Value {
    server(3)
        .snapshot()
        .table
        .as_ref()
        .map(|t| t.cadence.clone())
        .unwrap_or_default()
}

/// The served local-ledger Normal number at `path`, in ms (the table serves seconds).
fn ms(cadence: &Value, path: &[&str]) -> f64 {
    let mut v = &cadence["rates"]["normal"]["local"];
    for key in path {
        v = &v[*key];
    }
    let seconds = v
        .as_f64()
        .unwrap_or_else(|| unreachable!("normal.{} is not a number: {v}", path.join(".")));
    seconds * 1000.0
}

#[test]
fn the_cadence_names_the_measured_bands_and_labels_edges_own_values() {
    let cadence = served();
    let source = &cadence["source"];
    assert_eq!(source["table"], BANDS_PATH, "{source}");
    assert_eq!(source["profile"], "normal");
    assert_eq!(source["device"], "desktop");
    assert_eq!(source["campaign"], bands()["campaign"]);
    assert!(cadence.get("placeholder").is_none(), "{cadence}");
    // One charged card has no desktop band (n 2): its gallery is extrapolated and says so.
    let one = source["edge"]["gallery.last_settled.1"]
        .as_str()
        .unwrap_or("");
    assert!(one.contains("extrapolated"), "{source}");
    // Every EDGE value the table serves is labelled with its reason.
    for value in [
        "deal.not_before",
        "deal.first_landing_after_start",
        "third.second_lands_after_first_turn",
        "strike.after_fourth_turn",
        "strike.hold",
        "third.arc",
    ] {
        assert!(
            source["edge"][value]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "{value} unlabelled: {source}"
        );
    }
    // Normal and EDGE's Turbo (LB-09), never Ultra.
    let rates = cadence["rates"]
        .as_object()
        .map(|r| r.keys().cloned().collect::<Vec<_>>());
    assert_eq!(rates, Some(vec!["normal".to_owned(), "turbo".to_owned()]));
}

#[test]
fn the_table_has_normal_and_turbo_and_refuses_ultra() {
    let mut server = server(4);
    for (rate, ok) in [
        (Rate::Turbo, true),
        (Rate::Ultra, false),
        (Rate::Normal, true),
    ] {
        let reply = server.execute("test", Command::SetRate { rate }).to_json();
        assert_eq!(reply["ok"].is_object(), ok, "{rate:?}: {reply}");
        if !ok {
            assert_eq!(reply["refused"]["rule"], "rate_unavailable", "{reply}");
        }
    }
}

#[test]
fn every_served_normal_number_lies_inside_its_measured_row() {
    let c = served();
    let rows: [(&[&str], &str, &str); 25] = [
        (&["bets_closed", "hud_out"], "hud_out_start", "all"),
        (&["bets_closed", "at"], "hud_out_end", "all"),
        (&["gallery", "first"], "lightning_first", "all"),
        (&["gallery", "settle"], "lightning_settle_duration", "all"),
        // One card has no row of its own (n 2): it is checked against `all` (Q66).
        (
            &["gallery", "last_settled", "1"],
            "lightning_last_settled",
            "all",
        ),
        (
            &["gallery", "last_settled", "2"],
            "lightning_last_settled",
            "lightning2",
        ),
        (
            &["gallery", "last_settled", "3"],
            "lightning_last_settled",
            "lightning3",
        ),
        (
            &["gallery", "last_settled", "4"],
            "lightning_last_settled",
            "lightning4",
        ),
        (
            &["gallery", "last_settled", "5"],
            "lightning_last_settled",
            "lightning5",
        ),
        (&["deal", "not_before"], "cam_dealing_start", "all"),
        (&["deal", "camera"], "cam_dealing_duration", "all"),
        (&["deal", "landing_interval"], "deal_card_interval", "all"),
        (
            &["turns", "first_after_fourth_landing"],
            "reveal_p1_after_land_b2",
            "all",
        ),
        (&["turns", "interval"], "reveal_interval", "all"),
        (
            &["third", "lands_after_fourth_turn"],
            "third_after_reveal_b2",
            "all",
        ),
        (
            &["result_after_last_turn", "unmatched"],
            "result_after_last_reveal",
            "unmatched",
        ),
        (
            &["result_after_last_turn", "matched"],
            "result_after_last_reveal",
            "matched",
        ),
        (&["after_result", "credit"], "credit_after_result", "all"),
        (
            &["after_result", "camera_return", "at"],
            "cam_return_start_after_result",
            "all",
        ),
        (
            &["after_result", "camera_return", "duration"],
            "cam_return_duration",
            "all",
        ),
        (&["after_result", "gather"], "gather_after_result", "all"),
        (&["after_result", "banner_gone"], "banner_hold", "all"),
        (
            &["after_result", "rebet"],
            "rebet_label_after_result",
            "all",
        ),
        (&["after_result", "hud_in"], "hud_in_after_result", "all"),
        (
            &["after_result", "bets_open"],
            "bets_open_after_result",
            "all",
        ),
    ];
    for (path, beat, branch) in rows {
        within(ms(&c, path), beat, branch, &path.join("."));
    }
    // Configured values where the bundle has them (Q64).
    assert!((ms(&c, &["deal", "camera"]) - 2000.0).abs() < 0.5);
    assert!((ms(&c, &["after_result", "camera_return", "duration"]) - 1500.0).abs() < 0.5);
    // A short gallery holds the deal by no more than the measured deal_after_lightning.
    let one = ms(&c, &["gallery", "last_settled", "1"]);
    within(
        ms(&c, &["deal", "not_before"]) - one,
        "deal_after_lightning",
        "all",
        "the hold",
    );
}

/// Every coup shape: 1–5 charged cards, 4–6 table cards, no match, a match among the first
/// four, a matching third card, or both.
fn shapes() -> Vec<Shape> {
    let mut out = Vec::new();
    for charged in 1..=5 {
        for thirds in [
            vec![],
            vec![false],
            vec![false, false],
            vec![true],
            vec![false, true],
            vec![true, false],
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

/// A composed coup's beats against the rows of its branch: the absolute beats against `all`,
/// the Result and the cycle against their table-card, match and `all` rows (F7), and the
/// strike after the first four against the strike rows (a third card's arc is EDGE's, F8).
fn check(shape: &Shape, t: &Timeline, what: &str) {
    let f = |ms: u64| f64::from(u32::try_from(ms).unwrap_or(u32::MAX));
    let cards = format!("cards{}", shape.cards());
    let matched = if shape.matched() {
        "matched"
    } else {
        "unmatched"
    };
    let charged = format!("lightning{}", shape.charged);
    within(f(t.charged), "lightning_first", "all", what);
    within(
        f(t.last_settled),
        "lightning_last_settled",
        if shape.charged == 1 { "all" } else { &charged },
        what,
    );
    within(
        f(t.deal),
        "cam_dealing_start",
        if shape.charged == 1 { "all" } else { &charged },
        what,
    );
    within(
        f(t.deal + NORMAL.camera_to_dealing),
        "cam_dealing_end",
        "all",
        what,
    );
    within(
        f(t.deal - t.last_settled),
        "deal_after_lightning",
        "all",
        what,
    );
    for (beat, at) in ["land_p1", "land_b1", "land_p2", "land_b2"]
        .iter()
        .zip(t.landings)
    {
        within(f(at), beat, "all", what);
    }
    for (beat, at) in ["reveal_p1", "reveal_p2", "reveal_b1", "reveal_b2"]
        .iter()
        .zip(t.turns)
    {
        within(f(at), beat, "all", what);
    }
    let third_rows = [
        ("land_third_player", "reveal_third_player"),
        ("land_third_banker", "reveal_third_banker"),
    ];
    if let Some((lands, _)) = t.thirds.first() {
        within(f(lands - t.turns[3]), "third_after_reveal_b2", "all", what);
    }
    for ((land, turn), (lands, turns)) in third_rows.iter().zip(&t.thirds) {
        within(f(*lands), land, "all", what);
        within(f(*turns), turn, "all", what);
    }
    if shape.first_four_match {
        let strike = f(t.strikes[0]);
        for branch in ["all", "matched", cards.as_str()] {
            within(strike, "strike", branch, what);
        }
    }
    for branch in ["all", matched, cards.as_str()] {
        within(f(t.result), "result_banner", branch, what);
        within(f(t.bets_open), "cycle", branch, what);
    }
    // The charged-card branches mix table-card counts on few rounds (n 8 for two cards, 5 for
    // five): their cycle is checked at the median table-card count, unmatched.
    if shape.cards() == 5 && !shape.matched() && shape.charged > 1 {
        within(f(t.bets_open), "cycle", &charged, what);
    }
}

#[test]
fn every_composed_coup_lies_inside_the_rows_of_its_branch() {
    for shape in shapes() {
        let t = NORMAL.timeline(&shape);
        check(&shape, &t, &format!("{shape:?}"));
        assert_eq!(t.thirds.len(), shape.thirds.len());
        assert_eq!(
            t.strikes.len(),
            usize::from(shape.first_four_match) + shape.thirds.iter().filter(|m| **m).count()
        );
    }
}

/// The (spot, index) and offset after the Commit of each `kind` event of a commit's reply.
fn stamps(events: &[Value], kind: &str, at: u64) -> Vec<((String, u64), u64)> {
    events
        .iter()
        .filter(|e| e["kind"] == kind)
        .map(|e| {
            let place = (
                e["spot"].as_str().unwrap_or_default().to_owned(),
                e["index"].as_u64().unwrap_or(9),
            );
            (place, e["reveal_at"].as_u64().unwrap_or_default() - at)
        })
        .collect()
}

#[test]
fn every_dealt_coup_is_stamped_at_the_beats_of_its_shape() {
    let mut server = server(7);
    let (mut thirds, mut matched, mut counts) = (0, 0, std::collections::BTreeSet::new());
    for coup in 0..12 {
        let placed = server
            .execute(
                "test",
                Command::Place {
                    target: "player".into(),
                    chips: 1,
                },
            )
            .to_json();
        assert!(placed["ok"].is_object(), "coup {coup}: {placed}");
        let reply = server
            .execute("test", Command::Commit { quote_id: None })
            .to_json();
        let events = reply["events"].as_array().cloned().unwrap_or_default();
        let at = events
            .iter()
            .find(|e| e["kind"] == "committed")
            .and_then(|e| e["at"].as_u64())
            .unwrap_or_else(|| unreachable!("coup {coup}: {reply}"));
        let outcome = events
            .iter()
            .find(|e| e["kind"] == "outcome_determined")
            .cloned()
            .unwrap_or_else(|| unreachable!("coup {coup}: {reply}"));
        // The coup's shape, from its public outcome alone.
        let o = &outcome["outcome"];
        let arcs: Vec<(String, u64)> = o["arcs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                (
                    a["spot"].as_str().unwrap_or_default().to_owned(),
                    a["index"].as_u64().unwrap_or(9),
                )
            })
            .collect();
        let arcs_at = |spot: &str, index: u64| arcs.iter().any(|(s, i)| s == spot && *i == index);
        let shape = Shape {
            charged: o["charged"].as_array().map_or(0, Vec::len),
            first_four_match: (0..2).any(|i| arcs_at("player", i) || arcs_at("banker", i)),
            thirds: ["player", "banker"]
                .into_iter()
                .filter(|spot| o[*spot].as_array().map_or(0, Vec::len) == 3)
                .map(|spot| arcs_at(spot, 2))
                .collect(),
        };
        // The stamps, read back into the coup's beats.
        let dealt = stamps(&events, "dealt", at);
        let turned = stamps(&events, "turned", at);
        let charged_at = events
            .iter()
            .find(|e| {
                e["kind"] == "game_state"
                    && e["state"]["charged"]
                        .as_array()
                        .is_some_and(|c| !c.is_empty())
            })
            .and_then(|e| e["reveal_at"].as_u64())
            .map(|r| r - at);
        let result = outcome["reveal_at"].as_u64().unwrap_or_default() - at;
        let expected = NORMAL.timeline(&shape);
        let stamped = Timeline {
            charged: charged_at.unwrap_or_default(),
            landings: [0, 1, 2, 3].map(|i| dealt[i].1),
            turns: [0, 1, 2, 3].map(|i| turned[i].1),
            thirds: dealt[4..]
                .iter()
                .zip(&turned[4..])
                .map(|(d, t)| (d.1, t.1))
                .collect(),
            result,
            bets_open: result + NORMAL.bets_open,
            ..expected.clone()
        };
        assert_eq!(stamped, expected, "coup {coup} {shape:?}");
        check(&shape, &stamped, &format!("coup {coup} {shape:?}"));
        thirds += shape.thirds.len();
        matched += usize::from(shape.matched());
        counts.insert(shape.charged);
    }
    assert!(
        thirds > 0 && matched > 0 && counts.len() >= 3,
        "{thirds} {matched} {counts:?}"
    );
}

/// The browser's planner tests read the served cadence from a fixture; it is the served table
/// exactly (`LB_BLESS_CADENCE=1` rewrites it).
#[test]
fn the_web_fixture_is_the_served_cadence() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/lightning-baccarat/fixtures/cadence.json");
    let cadence = served();
    if std::env::var_os("LB_BLESS_CADENCE").is_some() {
        let text = serde_json::to_string_pretty(&cadence).unwrap_or_default() + "\n";
        std::fs::write(&path, text).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let fixture: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    assert_eq!(
        fixture,
        cadence,
        "{} differs from the served cadence",
        path.display()
    );
}
