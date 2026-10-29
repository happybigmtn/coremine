//! Gilt Ball's cadence and draw facts on the server (MB-05): the Normal beats the table serves
//! in `TableInfo.cadence` sit inside the reference baseline's rows (`cadence-bands.json`, read
//! here from the file system), the Result of every draw is stamped inside the band for its gilt
//! count, and the compact outcome and the draw facts travel in the stream in the order of grill
//! Q62. The mapping from EDGE beat to fixture row below is the spec's normative table ("Cadence
//! (server)"), written again here so the test does not trust the slot's own copy.
mod support;

use craps_terminal::{
    economy::{
        clock::{ScriptedClock, UnixTime},
        units::Cents,
    },
    mega_ball::rules::{Card, Mega, Round},
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use support::{journal_available, serve_with, state_dir, Client, Server};

const GAME: &str = "mega-ball";
const BASELINE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../games/mega-ball/validation/rea-baseline/"
);
/// The house donation the Gilt Ball journeys run with (CR-MB1, option 1).
const DONATION: i64 = 1_000_000_000;

/// The spec's EDGE beat column against the fixture row it serves, with the label it is served
/// under.
const BEATS: [(&str, &str, &str); 22] = [
    ("outcome_latency", "ws_game_result", "reported"),
    ("first_ball", "ball_1", "unmeasured"),
    ("hud_aside", "panel_hidden", "unmeasured"),
    ("camera_push_in", "camera_draw_duration", "configured"),
    ("ball_interval", "interval_balls_2_to_16", "configured"),
    ("ball_interval_17", "interval_ball_17", "configured"),
    ("ball_interval_18", "interval_ball_18", "configured"),
    ("ball_interval_19", "interval_ball_19", "configured"),
    ("ball_interval_20", "interval_ball_20", "configured"),
    ("first_to_last_ball", "ball_1_to_ball_20", "derived"),
    (
        "last_ball_to_dial",
        "powerball_phase_after_last_ball",
        "configured",
    ),
    (
        "camera_to_dial",
        "camera_mega_multiplier_duration",
        "configured",
    ),
    ("dial_spin", "reel_spin", "configured"),
    (
        "last_ball_to_dial_landed",
        "counter_start_after_last_ball",
        "derived",
    ),
    ("dial_landed_to_gilt_number", "counter_run", "derived"),
    (
        "last_ball_to_gilt_number",
        "mega_number_after_last_ball",
        "derived",
    ),
    (
        "gilt_to_second_dial_landed",
        "second_counter_after_first_number",
        "derived",
    ),
    (
        "gilt_to_second_gilt",
        "second_number_after_first_number",
        "derived",
    ),
    (
        "gilt_to_result",
        "result_tile_in_after_mega_number",
        "derived",
    ),
    ("result_fade", "result_tile_fade_in", "unmeasured"),
    ("camera_home", "camera_resolve_duration", "configured"),
    ("result_hold", "bets_reopen_after_result", "configured"),
];
/// The rest of the table (the array above is at its length).
const MORE_BEATS: [(&str, &str, &str); 2] = [
    ("camera_settle", "camera_bets_opened", "configured"),
    ("first_ball_to_bets_open", "ball_1_to_bets_open", "derived"),
];
const DEVICES: [&str; 3] = ["desktop", "small", "portrait"];

fn read(name: &str) -> Value {
    let text = std::fs::read_to_string(format!("{BASELINE}{name}"))
        .unwrap_or_else(|e| unreachable!("{name}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| unreachable!("{name}: {e}"))
}

/// The baseline's Normal row `name`.
fn row(name: &str) -> Value {
    read("cadence-bands.json")["profiles"]["normal"]["beats"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["beat"] == name).cloned())
        .unwrap_or_else(|| unreachable!("no Normal row {name}"))
}

fn number(v: &Value) -> f64 {
    v.as_f64()
        .unwrap_or_else(|| unreachable!("not a number: {v}"))
}

/// A row's assertable band widened by its tolerance, for configured and derived rows.
fn band(row: &Value) -> Option<(f64, f64)> {
    let tol = number(&row["tolerance_ms"]);
    match row["source"].as_str() {
        Some("configured") => {
            let v = number(&row["configured_ms"]);
            Some((v - tol, v + tol))
        }
        Some("derived") => Some((
            number(&row["derived_ms"]["lo"]) - tol,
            number(&row["derived_ms"]["hi"]) + tol,
        )),
        _ => None,
    }
}

fn server(seed: u8) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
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
    let opened = server.execute("test", Command::OpenTable { game: GAME.into() });
    assert!(opened.outcome.is_ok(), "{:?}", opened.outcome);
    server
}

/// The served `TableInfo.cadence`.
fn served(server: &TableServer) -> Value {
    server
        .snapshot()
        .table
        .as_ref()
        .map(|t| t.cadence.clone())
        .unwrap_or_default()
}

#[test]
fn every_configured_and_derived_normal_beat_sits_in_its_fixture_row() {
    let cadence = served(&server(3));
    for device in DEVICES {
        let beats = &cadence["rates"]["normal"]["local"][device]["beats"];
        for (edge, fixture, label) in BEATS.iter().chain(MORE_BEATS.iter()) {
            let row = row(fixture);
            let beat = &beats[*edge];
            assert_eq!(beat["source"], *label, "{device} {edge}: {beat}");
            match band(&row) {
                Some((lo, hi)) => {
                    for end in ["lo", "hi"] {
                        let v = number(&beat[end]);
                        assert!(
                            v >= lo && v <= hi,
                            "{device} {edge}.{end} = {v} outside [{lo}, {hi}]"
                        );
                    }
                }
                // Reported and unmeasured rows are served with their labels, not asserted.
                None => assert!(beat.is_object(), "{device} {edge} is served"),
            }
        }
    }
    // Turbo is served in the shell's shape since MB-40 (tests/mega_ball_rates.rs checks its
    // rows); Ultra waits for MB-14.
    let rates: Vec<&String> = cadence["rates"]
        .as_object()
        .map(|o| o.keys().collect())
        .unwrap_or_default();
    assert_eq!(rates, ["normal", "turbo"], "{cadence}");
}

/// A server on the development ledger with the journey donation, over MCP.
fn funded(dir: &std::path::Path, options: &[&str]) -> Server {
    let donation = DONATION.to_string();
    let mut all = vec!["--house-donation", donation.as_str()];
    all.extend_from_slice(options);
    serve_with(dir, &all)
}

fn kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .unwrap_or_else(|| unreachable!("events is an array: {events}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn event<'a>(events: &'a Value, kind: &str) -> &'a Value {
    events
        .as_array()
        .and_then(|events| events.iter().find(|e| e["kind"] == kind))
        .unwrap_or_else(|| unreachable!("no {kind} in {events}"))
}

/// The cards of a `state.game.cards` value, as the rule crate's own type, with their IDs: a
/// card is `{id, numbers}` or, before card IDs, a bare layout named by purchase order.
fn held(cards: &Value) -> Vec<(String, Card)> {
    cards
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, card)| {
            let (id, numbers) = match card.get("numbers") {
                Some(numbers) => (card["id"].as_str().unwrap_or_default().to_owned(), numbers),
                None => (format!("card-{}", i + 1), card),
            };
            let numbers: [u8; 25] = serde_json::from_value(numbers.clone())
                .unwrap_or_else(|e| unreachable!("layout {numbers}: {e}"));
            (id, Card { numbers })
        })
        .collect()
}

/// The Result's band after the commit for `gilt` gilt balls, from the baseline's rows and the
/// served PLAY → first ball (spec "Cadence (server)": the adapted offset plus the derived ball 1
/// → result tile).
fn result_band(cadence: &Value, gilt: usize) -> (f64, f64) {
    let first = number(
        &cadence["rates"]["normal"]["local"]["desktop"]["beats"]["play_to_first_ball"]["lo"],
    );
    let mut rows = vec![
        "ball_1_to_ball_20",
        "mega_number_after_last_ball",
        "result_tile_in_after_mega_number",
    ];
    if gilt == 2 {
        rows.push("second_number_after_first_number");
    }
    rows.iter().fold((first, first), |(lo, hi), name| {
        let r = row(name);
        (
            lo + number(&r["derived_ms"]["lo"]),
            hi + number(&r["derived_ms"]["hi"]),
        )
    })
}

/// Buys one card at the lowest price and draws it over MCP: the bought state and the commit.
fn draw(client: &mut Client) -> (Value, Value) {
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 1}));
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(bought["ok"].is_object(), "{bought}");
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    (bought, committed)
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one draw's stream, read in its order"
)]
fn a_draw_streams_the_outcome_then_the_facts_at_the_result_then_the_money() {
    let dir = state_dir("mega-ball-cadence-draw");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    let (bought, committed) = draw(&mut client);
    let events = &committed["events"];
    assert_eq!(
        kinds(events),
        [
            "committed",
            "accepted",
            "outcome_determined",
            "game_state",
            "settled",
            "credited"
        ],
        "grill Q62"
    );

    // The compact outcome.
    let determined = event(events, "outcome_determined");
    let outcome = &determined["outcome"];
    let mut keys: Vec<&String> = outcome
        .as_object()
        .map(|o| o.keys().collect())
        .unwrap_or_default();
    keys.sort();
    assert_eq!(
        keys,
        [
            "balls",
            "best_lines",
            "capped",
            "gilded",
            "gilt",
            "lines",
            "winning_cards"
        ],
        "{outcome}"
    );

    // Rebuilt through the rule crate from the bought cards and the drawn balls.
    let cards = held(&bought["state"]["game"]["cards"]);
    let round = Round {
        cards: cards.iter().map(|(_, card)| card.clone()).collect(),
        stake_cents: 1,
        balls: serde_json::from_value(outcome["balls"].clone()).unwrap_or_default(),
        megas: serde_json::from_value::<Vec<Mega>>(outcome["gilt"].clone()).unwrap_or_default(),
    };
    let credited = round
        .returns()
        .unwrap_or_else(|e| unreachable!("the drawn round: {e}"));
    let returns: serde_json::Map<String, Value> = cards
        .iter()
        .zip(&credited)
        .filter(|(_, gross)| **gross > 0)
        .map(|((id, _), gross)| (id.clone(), json!(gross)))
        .collect();
    assert_eq!(
        determined["returns"],
        Value::Object(returns),
        "returns by card ID, nothing omitted that paid"
    );
    let gross: i64 = credited.iter().sum();
    assert_eq!(event(events, "settled")["gross"], gross);
    let drawn: Vec<u8> = round
        .balls
        .iter()
        .copied()
        .chain(round.megas.iter().map(|m| m.number))
        .collect();
    let lines: Vec<usize> = round
        .cards
        .iter()
        .map(|card| card.lines(&drawn).len())
        .collect();
    assert_eq!(outcome["lines"], lines.iter().sum::<usize>());
    assert_eq!(
        outcome["best_lines"],
        lines.iter().copied().max().unwrap_or(0)
    );
    assert_eq!(
        outcome["winning_cards"],
        credited.iter().filter(|g| **g > 0).count()
    );
    assert_eq!(outcome["capped"], credited != round.uncapped_returns());

    // The Result is inside the band for the gilt count; the facts share its stamp.
    let at = number(&event(events, "committed")["at"]);
    let reveal = number(&determined["reveal_at"]);
    let (lo, hi) = result_band(&committed["state"]["table"]["cadence"], round.megas.len());
    assert!(
        reveal - at >= lo && reveal - at <= hi,
        "Result {} ms after the commit, outside [{lo}, {hi}]",
        reveal - at
    );
    let state = event(events, "game_state");
    assert_eq!(state["reveal_at"], determined["reveal_at"]);

    // The facts, and game state keeps them until the next purchase.
    let facts = &state["state"]["draw"];
    assert_eq!(facts["version"], 1);
    assert_eq!(
        facts["steps"].as_array().map(Vec::len),
        Some(1 + 20 + 2 * round.megas.len()),
        "{facts}"
    );
    let need: Vec<&String> = facts["need"]
        .as_object()
        .map(|o| o.keys().collect())
        .unwrap_or_default();
    let ids: Vec<&String> = cards.iter().map(|(id, _)| id).collect();
    assert_eq!(need, ids);
    let total: i64 = round.uncapped_returns().iter().sum();
    assert_eq!(
        facts["steps"][facts["steps"].as_array().map_or(0, Vec::len) - 1]["total"],
        total
    );
    assert_eq!(facts["capped"], outcome["capped"]);
    assert_eq!(committed["state"]["game"]["draw"], *facts);

    // The money is the economy journal's.
    let journal = journal_available(&dir);
    assert_eq!(event(events, "credited")["balance"], journal);
    assert_eq!(committed["state"]["balance"], journal);

    let again = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(again["ok"].is_object(), "{again}");
    assert!(
        again["state"]["game"].get("draw").is_none(),
        "the next purchase drops the draw: {again}"
    );
}

/// Every figure of the baseline's Normal rows: configured, derived, reported and tolerances.
fn fixture_figures() -> Vec<u64> {
    let mut figures = Vec::new();
    for row in read("cadence-bands.json")["profiles"]["normal"]["beats"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let reported = &row["reported"]["value_ms"];
        let reported = reported
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![reported.clone()]);
        for value in [
            &row["configured_ms"],
            &row["derived_ms"]["lo"],
            &row["derived_ms"]["hi"],
            &row["tolerance_ms"],
        ]
        .into_iter()
        .chain(reported.iter())
        {
            figures.extend(value.as_u64());
        }
    }
    figures
}

#[test]
fn no_figure_of_the_baseline_is_written_in_the_slots_cadence_code() {
    let figures = fixture_figures();
    let slot = concat!(env!("CARGO_MANIFEST_DIR"), "/src/games/mega_ball/");
    for file in ["cadence.rs", "outcome.rs"] {
        let text = std::fs::read_to_string(format!("{slot}{file}")).unwrap_or_default();
        assert!(!text.is_empty(), "{file}");
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or_default();
            let literals = code
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
                .filter(|word| word.starts_with(|c: char| c.is_ascii_digit()))
                .filter_map(|word| word.replace('_', "").split('.').next()?.parse::<u64>().ok());
            for literal in literals {
                assert!(
                    !figures.contains(&literal),
                    "{file}:{}: {literal} is a baseline figure written as code: {line}",
                    n + 1
                );
            }
        }
    }
}

#[test]
fn edges_adaptations_are_labelled_with_their_reasons_and_inside_the_specs_windows() {
    let cadence = served(&server(4));
    let rate = &cadence["rates"]["normal"]["local"]["desktop"];
    let beats = &rate["beats"];
    let rail = &beats["rail_travel"];
    let first = &beats["play_to_first_ball"];
    for beat in [rail, first] {
        assert_eq!(beat["source"], "adapted", "{beat}");
        assert!(
            beat["reason"].as_str().is_some_and(|r| r.len() > 40),
            "{beat}"
        );
        assert_eq!(beat["lo"], beat["hi"], "{beat}");
    }
    // Grill F27: a roll reads between 400 and 1200 ms.
    let rail = number(&rail["lo"]);
    assert!((400.0..=1200.0).contains(&rail), "{rail}");
    // At least the facts' computation ceiling (250 ms, spec "Draw facts") plus the rail plus the
    // HUD stepping aside, and above the reported result latency, its lower bound.
    let first = number(&first["lo"]);
    let aside = number(&beats["play_to_first_ball"]["parts"]["hud_aside"]);
    assert!(aside > 0.0);
    assert!(first >= 250.0 + rail + aside, "{first}");
    let latency = row("ws_game_result")["reported"]["value_ms"][1].clone();
    assert!(first > number(&latency), "{first}");
    assert_eq!(beats["outcome_latency"]["hi"], latency);

    // The configured values beside the beats: the ball clock and the dial's spin keys.
    let facts = read("bundle-facts.json");
    assert_eq!(
        rate["ball_intervals"],
        facts["ball_draw_delays"]["normal_ms"]
    );
    let keys = facts["mega_multiplier_reel"]["spin"]["keys_s"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let served_keys = rate["dial_keys"].as_array().cloned().unwrap_or_default();
    assert_eq!(served_keys.len(), keys.len());
    for (served, key) in served_keys.iter().zip(&keys) {
        assert!(
            (number(&served["at"]) - number(&key[0]) * 1000.0).abs() < 1.0,
            "{served} {key}"
        );
    }
    assert_eq!(
        served_keys[0]["strips"], -3.0,
        "the spin starts three strips before its landing"
    );
    assert_eq!(
        served_keys[keys.len() - 1],
        json!({"at": 3000, "strips": 0.0, "plaques": 0.0})
    );
    assert_eq!(
        cadence["source"]["table"],
        "games/mega-ball/validation/rea-baseline/cadence-bands.json"
    );
    assert_eq!(cadence["source"]["date"], "2026-10-21");
}

/// A fixed development seed written beside `dir`, for journeys that rebuild the ledger.
fn seed_file(dir: &std::path::Path, byte: u8) -> (std::path::PathBuf, [u8; 32]) {
    let seed = [byte; 32];
    let path = dir.with_extension("seed");
    let hex: String = seed.iter().fold(String::new(), |mut hex, b| {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
        hex
    });
    std::fs::write(&path, hex).unwrap_or_else(|e| unreachable!("seed file: {e}"));
    (path, seed)
}

/// The Result's offset after the commit and the round's public book ID.
fn stamp(committed: &Value) -> (u64, String) {
    let events = &committed["events"];
    let at = event(events, "committed")["at"]
        .as_u64()
        .unwrap_or_default();
    let reveal = event(events, "outcome_determined")["reveal_at"]
        .as_u64()
        .unwrap_or_default();
    let book = event(events, "accepted")["book_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    (reveal - at, book)
}

#[test]
fn two_servers_stamp_one_book_id_alike_and_the_stream_folds_and_replays_to_what_was_served() {
    use edge_table_server::{
        protocol::{PublicEvent, Snapshot},
        transcript,
    };
    let mut stamps = Vec::new();
    for name in ["mega-ball-cadence-a", "mega-ball-cadence-b"] {
        let dir = state_dir(name);
        let (seed_path, seed) = seed_file(&dir, 0x6e);
        let server = funded(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let mut client = Client::connect(&server);
        let (_, committed) = draw(&mut client);
        stamps.push(stamp(&committed));
        let served = committed["state"].clone();

        // The fold of the whole stream is the served snapshot, facts included.
        let reply = client.call("events", &json!({"since": 0}));
        let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
            .unwrap_or_else(|e| unreachable!("events decode: {e}"));
        assert_eq!(
            serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
            served
        );
        drop(client);
        drop(server);

        // The transcript replays to the same snapshot and journal.
        let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
        let (header, records) =
            transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
        let clock = ScriptedClock::at(UnixTime(header.genesis));
        let mut ledger = LocalLedger::development(clock.clone(), seed)
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        if let Some(amount) = header.house_donation {
            ledger = ledger
                .with_house_donation(Cents(amount))
                .unwrap_or_else(|e| unreachable!("{e}"));
        }
        let seated = ledger
            .seat_for(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("seat: {e}"));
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
        transcript::replay(&records, &mut replayed, &clock)
            .unwrap_or_else(|e| unreachable!("replay: {e}"));
        assert_eq!(
            journal.envelopes(),
            support::journal(&dir).0,
            "the same journal"
        );
        let snapshot = serde_json::to_value(replayed.snapshot()).unwrap_or_default();
        assert_eq!(snapshot, served, "the same snapshot");
        assert!(snapshot["game"]["draw"]["steps"].is_array(), "{snapshot}");
    }
    assert_eq!(stamps[0], stamps[1], "one book ID, one Result offset");
}

/// Every JSON key and string in `value`.
fn words(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => out.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|v| words(v, out)),
        Value::Object(map) => {
            for (k, v) in map {
                out.push(k.clone());
                words(v, out);
            }
        }
        _ => {}
    }
}

#[test]
fn nothing_served_carries_a_fixture_row_name_or_a_reference_mark() {
    let mut rows = Vec::new();
    let bands = read("cadence-bands.json");
    for profile in bands["profiles"]
        .as_object()
        .map(|p| p.values().cloned().collect::<Vec<_>>())
        .unwrap_or_default()
    {
        for row in profile["beats"].as_array().cloned().unwrap_or_default() {
            rows.extend(row["beat"].as_str().map(str::to_owned));
        }
    }
    assert!(rows.len() > 20);
    let dir = state_dir("mega-ball-cadence-marks");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 1}));
    client.call("place", &json!({"target": "cards", "chips": 1}));
    let committed = client.call("commit", &json!({}));
    let stream = client.call("events", &json!({"since": 0}));
    for (what, value) in [
        ("open_table", &opened),
        ("commit", &committed),
        ("stream", &stream),
    ] {
        let mut found = Vec::new();
        words(value, &mut found);
        for word in &found {
            assert!(
                !rows.contains(word),
                "{what} serves the fixture row name {word}"
            );
            let lower = word.to_lowercase();
            for mark in [
                "powerball",
                "mega_",
                "evolution",
                "first person",
                "rngmegabal",
            ] {
                assert!(
                    !lower.contains(mark),
                    "{what} carries the mark {mark}: {word}"
                );
            }
        }
        let text = value.to_string().to_lowercase();
        assert!(
            !text.contains("evolution") && !text.contains("first person"),
            "{what}"
        );
    }
}

/// ADR 0001's ceiling on the facts' JSON (32 KB); MB-17's survey measured 65–75 KB at 400 cards
/// and CR-MB5 proposes 96 KiB for that book. The ledger admits one card (A6 refuses a book of
/// several: CR-MB1), so the served draw is held to the ADR's own ceiling.
const FACTS_CEILING_BYTES: usize = 32 * 1024;

#[test]
fn the_largest_admitted_draw_keeps_its_facts_under_the_ceiling() {
    let dir = state_dir("mega-ball-cadence-size");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 1}));
    // 400 cards meet the house's A1 first; two already lack an exact joint law (A6).
    for (cards, rule) in [(400, "A1"), (2, "A6")] {
        let refused = client.call("place", &json!({"target": "cards", "chips": cards}));
        assert_eq!(refused["refused"]["rule"], rule, "{cards} cards");
    }
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(
        bought["ok"].is_object(),
        "the largest admitted book is one card: {bought}"
    );
    let committed = client.call("commit", &json!({}));
    let facts = &event(&committed["events"], "game_state")["state"]["draw"];
    let bytes = facts.to_string().len();
    assert!(facts["steps"].is_array());
    assert!(bytes <= FACTS_CEILING_BYTES, "{bytes} bytes");
}

/// The served draw the browser's facts validator reads (`web/.../draw/fixtures/served/`): one
/// card at the lowest price on development seed 0x6e, as the table serves it.
const SERVED_FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../web/src/games/mega-ball/draw/fixtures/served/one-card-seed-6e.json"
);

/// One funded draw on seed 0x6e in the shape of the browser's draw fixtures.
fn served_fixture() -> Value {
    let dir = state_dir("mega-ball-cadence-served");
    let (seed_path, _) = seed_file(&dir, 0x6e);
    let server = funded(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    let (bought, committed) = draw(&mut client);
    let cards: serde_json::Map<String, Value> = held(&bought["state"]["game"]["cards"])
        .into_iter()
        .map(|(id, card)| (id, json!(card.numbers)))
        .collect();
    let determined = event(&committed["events"], "outcome_determined");
    let mut outcome = determined["outcome"].clone();
    outcome["returns"] = determined["returns"].clone();
    json!({
        "name": "one-card-seed-6e",
        "note": "served by the table (MB-29): one card at the lowest price on development seed 0x6e; regenerate with EDGE_MB29_RECORD=1 cargo test --test mega_ball_cadence served and review the diff",
        "price": bought["state"]["game"]["price"],
        "cards": cards,
        "outcome": outcome,
        "facts": event(&committed["events"], "game_state")["state"]["draw"],
    })
}

#[test]
fn the_browsers_served_fixture_is_what_the_table_serves_for_its_seed() {
    let served = served_fixture();
    if std::env::var_os("EDGE_MB29_RECORD").is_some() {
        let text = serde_json::to_string_pretty(&served).unwrap_or_default();
        std::fs::write(SERVED_FIXTURE, text + "\n")
            .unwrap_or_else(|e| unreachable!("{SERVED_FIXTURE}: {e}"));
        return;
    }
    let text = std::fs::read_to_string(SERVED_FIXTURE)
        .unwrap_or_else(|e| unreachable!("{SERVED_FIXTURE}: {e}; record it"));
    let committed: Value =
        serde_json::from_str(&text).unwrap_or_else(|e| unreachable!("{SERVED_FIXTURE}: {e}"));
    assert_eq!(
        committed, served,
        "the committed fixture is the served draw"
    );
    assert!(served["facts"]["steps"].is_array(), "{served}");
}
