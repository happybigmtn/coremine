//! Gilt Ball's Playback Rates (MB-40; spec "Cadence (server)"): the round's committed rate
//! reaches the table-drawn module (S2's `play_at_rate`), so a Turbo round's Result is stamped
//! inside Turbo's rows of the baseline (the reference's Fast) and a Normal round's inside
//! Normal's. The expected bands are read here from `cadence-bands.json` through the file
//! system, independently of the server's own reading of it.
mod support;

use serde_json::{json, Value};
use std::path::Path;
use support::{serve_with, state_dir, Client};

const GAME: &str = "mega-ball";

fn baseline(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../games/mega-ball/validation/rea-baseline")
        .join(name);
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| unreachable!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| unreachable!("{name}: {e}"))
}

/// A derived row's `(lo, hi)` in the fixture profile `profile` (`normal`, or `fast` for Turbo).
fn derived(profile: &str, row: &str) -> (u64, u64) {
    let bands = baseline("cadence-bands.json");
    let found = bands["profiles"][profile]["beats"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["beat"] == row))
        .cloned()
        .unwrap_or_else(|| unreachable!("{profile} has no row {row}"));
    let end = |end: &str| {
        found["derived_ms"][end]
            .as_u64()
            .unwrap_or_else(|| unreachable!("{profile}.{row} is derived: {found}"))
    };
    (end("lo"), end("hi"))
}

/// The Result's band after the Commit for `gilt` gilt balls (spec "Cadence (server)"): EDGE's
/// adapted PLAY → first ball (`first`) plus ball 1 → ball 20, ball 20 → gilt number, the
/// second gilt ball when there is one, and gilt → result tile.
fn result_band(profile: &str, first: u64, gilt: usize) -> (u64, u64) {
    let mut rows = vec![
        "ball_1_to_ball_20",
        "mega_number_after_last_ball",
        "result_tile_in_after_mega_number",
    ];
    if gilt == 2 {
        rows.push("second_number_after_first_number");
    }
    rows.iter()
        .map(|row| derived(profile, row))
        .fold((first, first), |(lo, hi), (a, b)| (lo + a, hi + b))
}

fn event<'a>(reply: &'a Value, kind: &str) -> &'a Value {
    reply["events"]
        .as_array()
        .and_then(|events| events.iter().find(|e| e["kind"] == kind))
        .unwrap_or_else(|| unreachable!("no {kind} in {reply}"))
}

/// Buys one 0.01 card and draws it: the commit reply.
fn draw_one(client: &mut Client) -> Value {
    client.call("select_chip", &json!({"value": 1}));
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(bought["ok"].is_object(), "{bought}");
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    committed
}

/// The committed rate, the Result's offset from the Commit, the gilt count, and the offset the
/// draw facts' `game_state` carries.
fn paced(reply: &Value) -> (Value, u64, usize, u64) {
    let committed = event(reply, "committed");
    let at = committed["at"].as_u64().unwrap_or_default();
    let outcome = event(reply, "outcome_determined");
    let reveal = outcome["reveal_at"].as_u64().unwrap_or_default();
    let facts = event(reply, "game_state")["reveal_at"]
        .as_u64()
        .unwrap_or_default();
    let gilt = outcome["outcome"]["gilt"].as_array().map_or(0, Vec::len);
    (committed["rate"].clone(), reveal - at, gilt, facts - at)
}

/// The served adapted PLAY → first ball at `rate` (desktop; the layouts share timings).
fn first_ball(table: &Value, rate: &str) -> u64 {
    let backend = table["backend"].as_str().unwrap_or_default();
    table["cadence"]["rates"][rate][backend]["desktop"]["beats"]["play_to_first_ball"]["lo"]
        .as_u64()
        .unwrap_or_else(|| unreachable!("{rate} serves no play_to_first_ball on {backend}"))
}

#[test]
fn a_turbo_commit_over_mcp_reveals_inside_turbos_rows_and_normal_inside_normals() {
    let dir = state_dir("mega-ball-rates");
    let server = serve_with(&dir, &["--funded-local"]);
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    let table = opened["state"]["table"].clone();

    let normal = draw_one(&mut client);
    let (rate, offset, gilt, facts) = paced(&normal);
    assert_eq!(rate, "normal");
    let (lo, hi) = result_band("normal", first_ball(&table, "normal"), gilt);
    assert!(
        (lo..=hi).contains(&offset),
        "Normal {gilt} gilt: {offset} outside {lo}..{hi}"
    );
    assert_eq!(facts, offset, "the facts share the Result's stamp");

    let set = client.call("set_rate", &json!({"rate": "turbo"}));
    assert_eq!(set["ok"]["rate"], "turbo", "{set}");
    let turbo = draw_one(&mut client);
    let (rate, offset, gilt, facts) = paced(&turbo);
    assert_eq!(rate, "turbo");
    let (lo, hi) = result_band("fast", first_ball(&table, "turbo"), gilt);
    assert!(
        (lo..=hi).contains(&offset),
        "Turbo {gilt} gilt: {offset} outside {lo}..{hi}"
    );
    assert_eq!(facts, offset, "the facts share the Result's stamp");
}

/// A configured row's value in fixture profile `profile`, or `None` when the row is not
/// configured (derived, reported, unmeasured or `not_applicable`).
fn configured(profile: &str, row: &str) -> Option<u64> {
    let bands = baseline("cadence-bands.json");
    bands["profiles"][profile]["beats"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["beat"] == row))
        .filter(|r| r["source"] == "configured")
        .and_then(|r| r["configured_ms"].as_u64())
}

/// Turbo is served in the shell's shape (`rates.turbo.<backend>.<layout>`): the Fast profile's
/// configured rows under EDGE's names, its ball clock, the gilt close-up the bundle configures
/// for it, no camera move the reference does not make at Fast, and Ultra absent.
#[test]
fn turbo_serves_the_fast_profiles_rows_for_every_layout_in_the_shells_shape() {
    let dir = state_dir("mega-ball-rates-served");
    let server = serve_with(&dir, &["--funded-local"]);
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    let table = &opened["state"]["table"];
    let backend = table["backend"].as_str().unwrap_or_default();
    assert_eq!(backend, "local");
    let rates = &table["cadence"]["rates"];
    assert!(rates.get("ultra").is_none(), "Ultra is MB-14's");
    let facts = baseline("bundle-facts.json");
    for (rate, profile) in [("normal", "normal"), ("turbo", "fast")] {
        for device in ["desktop", "small", "portrait"] {
            let served = &rates[rate][backend][device];
            let beats = &served["beats"];
            for (edge, row) in [
                ("ball_interval", "interval_balls_2_to_16"),
                ("ball_interval_20", "interval_ball_20"),
                ("last_ball_to_dial", "powerball_phase_after_last_ball"),
                ("dial_spin", "reel_spin"),
                ("camera_home", "camera_resolve_duration"),
                ("result_hold", "bets_reopen_after_result"),
                ("camera_push_in", "camera_draw_duration"),
                ("camera_to_dial", "camera_mega_multiplier_duration"),
            ] {
                match configured(profile, row) {
                    Some(ms) => assert_eq!(beats[edge]["lo"], ms, "{rate} {device} {edge}"),
                    None => assert!(beats.get(edge).is_none(), "{rate} {device} {edge}"),
                }
            }
            assert_eq!(
                served["ball_intervals"],
                facts["ball_draw_delays"][format!("{profile}_ms")],
                "{rate} {device}"
            );
            let close_up = &beats["gilt_close_up"];
            assert_eq!(
                close_up["lo"], facts["timing_table"]["powerBallPosition"][profile],
                "{rate} {device}: {close_up}"
            );
            assert_eq!(close_up["source"], "configured");
        }
    }
    // Turbo's ball clock is not Normal's (the shell's planner reads it per rate).
    assert_ne!(
        rates["normal"][backend]["desktop"]["ball_intervals"],
        rates["turbo"][backend]["desktop"]["ball_intervals"]
    );
}

/// The browser's unit tests read the served cadence from this file; it is the server's, byte
/// for byte as JSON (`EDGE_MB_WRITE_FIXTURE=1` rewrites it from the server).
const BROWSER_FIXTURE: &str = "../../web/src/games/mega-ball/draw/fixtures/dev/cadence.served.json";

#[test]
fn the_browsers_cadence_fixture_is_the_served_cadence() {
    let dir = state_dir("mega-ball-rates-fixture");
    let server = serve_with(&dir, &["--funded-local"]);
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    let served = &opened["state"]["table"]["cadence"];
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(BROWSER_FIXTURE);
    if std::env::var_os("EDGE_MB_WRITE_FIXTURE").is_some() {
        let text = serde_json::to_string_pretty(served).unwrap_or_default() + "\n";
        std::fs::write(&path, text).unwrap_or_else(|e| unreachable!("{}: {e}", path.display()));
    }
    let fixture: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null);
    assert!(
        fixture == *served,
        "{BROWSER_FIXTURE} drifted from the served cadence"
    );
}

// MB-09: Turbo at Gilt Ball's table, over MCP.

/// The Result's served offset is still ahead of the wall clock when `set_rate` arrives: the
/// draw is revealing.
fn revealing(reply: &Value) -> bool {
    let at = event(reply, "outcome_determined")["reveal_at"]
        .as_u64()
        .unwrap_or_default();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    at > now
}

/// A rate chosen while a draw is revealing applies to the next draw; the draw on screen keeps
/// the rate it was committed at (story 51; grill Q139).
#[test]
fn a_rate_chosen_during_a_draw_applies_to_the_next_draw() {
    let dir = state_dir("mega-ball-rates-mid-draw");
    let server = serve_with(&dir, &["--funded-local"]);
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    let table = opened["state"]["table"].clone();

    let first = draw_one(&mut client);
    assert!(revealing(&first), "the first draw is still revealing");
    let set = client.call("set_rate", &json!({"rate": "turbo"}));
    assert_eq!(set["ok"]["rate"], "turbo", "{set}");
    assert_eq!(
        set["state"]["rate"], "turbo",
        "the session's next rate: {set}"
    );
    let kinds: Vec<&str> = set["events"]
        .as_array()
        .map(|e| e.iter().filter_map(|e| e["kind"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(
        kinds,
        ["rate_changed"],
        "nothing of the revealing draw is re-stamped"
    );
    let (rate, ..) = paced(&first);
    assert_eq!(rate, "normal", "the draw revealing keeps its rate");

    let second = draw_one(&mut client);
    let (rate, offset, gilt, _) = paced(&second);
    assert_eq!(rate, "turbo");
    let (lo, hi) = result_band("fast", first_ball(&table, "turbo"), gilt);
    assert!((lo..=hi).contains(&offset), "{offset} outside {lo}..{hi}");

    // And back: Normal from the draw after.
    client.call("set_rate", &json!({"rate": "normal"}));
    let (rate, ..) = paced(&draw_one(&mut client));
    assert_eq!(rate, "normal");
}

/// A fixed development seed file beside `dir`.
fn seed_file(dir: &Path, byte: u8) -> std::path::PathBuf {
    let path = dir.with_extension("seed");
    std::fs::write(&path, format!("{byte:02x}").repeat(32))
        .unwrap_or_else(|e| unreachable!("seed file: {e}"));
    path
}

/// Buys one 0.01 card, quotes the book through the real `quote` command and commits on the
/// returned `quote_id`: the quote's terms and the commit reply.
fn quoted_draw(client: &mut Client) -> (Value, Value) {
    client.call("select_chip", &json!({"value": 1}));
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(bought["ok"].is_object(), "{bought}");
    let quoted = client.call("quote", &json!({}));
    let quote = quoted["ok"]["quote"].clone();
    assert!(quote["quote_id"].is_string(), "{quoted}");
    assert_eq!(quote["admissibility"], json!({"ok": true}), "{quoted}");
    for term in ["stake", "fees", "max_profit", "minimum_stake"] {
        assert!(quote[term].is_i64(), "{term}: {quoted}");
    }
    // Exact rationals, as strings.
    for term in ["expected_cost", "credit"] {
        assert!(quote[term].is_string(), "{term}: {quoted}");
    }
    let committed = client.call("commit", &json!({"quote_id": quote["quote_id"]}));
    assert!(committed["ok"].is_object(), "{committed}");
    (quote, committed)
}

/// What a draw costs, draws and pays, without its times: every term the `quote` command
/// returned (its id, stake, fees, expected cost, credit, maximum profit, minimum stake,
/// admissibility with any live limit, eligibility, unpriced shape and shape limits), the
/// outcome and returns, the settlement and the credit.
fn economics(quote: &Value, committed: &Value) -> Value {
    let pick = |kind: &str, keys: &[&str]| {
        let e = event(committed, kind);
        keys.iter()
            .map(|k| ((*k).to_owned(), e[*k].clone()))
            .collect::<serde_json::Map<_, _>>()
    };
    json!({
        "quote": quote.clone(),
        "accepted": pick("accepted", &["book_id"]),
        "outcome": pick("outcome_determined", &["outcome", "returns"]),
        "settled": pick("settled", &["gross", "net"]),
        "credited": pick("credited", &["balance"]),
        "balance": committed["state"]["balance"].clone(),
    })
}

/// Quotes, outcomes, settlement and credits are the same at Normal and Turbo on one seed: the
/// rate paces the reveal and nothing else (spec "Cadence (server)"; F10).
#[test]
fn quotes_outcomes_settlement_and_credits_are_identical_at_both_rates_on_one_seed() {
    let mut runs = Vec::new();
    for rate in ["normal", "turbo"] {
        let dir = state_dir(&format!("mega-ball-rates-seed-{rate}"));
        let seed = seed_file(&dir, 0x09);
        let server = serve_with(
            &dir,
            &[
                "--funded-local",
                "--seed-file",
                seed.to_str().unwrap_or_default(),
            ],
        );
        let mut client = Client::connect(&server);
        client.call("open_table", &json!({"game": GAME}));
        let set = client.call("set_rate", &json!({"rate": rate}));
        assert_eq!(set["ok"]["rate"], rate, "{set}");
        let mut draws = Vec::new();
        for _ in 0..3 {
            let (quote, committed) = quoted_draw(&mut client);
            assert_eq!(event(&committed, "committed")["rate"], rate);
            draws.push(economics(&quote, &committed));
        }
        runs.push(draws);
    }
    assert_eq!(
        runs[0], runs[1],
        "the rate changed what a draw costs, draws or pays"
    );
}

/// At Turbo the Result is stamped inside Fast's band for each gilt count, one and two. A second
/// gilt ball is one round in 25 and the house admits few draws an hour (A2), so each seed draws
/// once; the seeds are fixed, so the rounds drawn are the same each run (seed 01 draws one gilt
/// ball and 04 two, on 2026-10-23's rules).
#[test]
fn turbo_stamps_the_result_inside_fasts_band_for_one_and_two_gilt_balls() {
    let mut seen = [None, None];
    for byte in 1..=u8::MAX {
        let dir = state_dir(&format!("mega-ball-rates-gilt-{byte:02x}"));
        let seed = seed_file(&dir, byte);
        let server = serve_with(
            &dir,
            &[
                "--funded-local",
                "--seed-file",
                seed.to_str().unwrap_or_default(),
            ],
        );
        let mut client = Client::connect(&server);
        let opened = client.call("open_table", &json!({"game": GAME}));
        let first = first_ball(&opened["state"]["table"], "turbo");
        client.call("set_rate", &json!({"rate": "turbo"}));
        let (rate, offset, gilt, facts) = paced(&draw_one(&mut client));
        assert_eq!(rate, "turbo");
        let (lo, hi) = result_band("fast", first, gilt);
        assert!(
            (lo..=hi).contains(&offset),
            "seed {byte:02x}, Turbo {gilt} gilt: {offset} outside {lo}..{hi}"
        );
        assert_eq!(facts, offset);
        seen[gilt - 1].get_or_insert(byte);
        let _ = std::fs::remove_dir_all(&dir);
        if seen.iter().all(Option::is_some) {
            break;
        }
    }
    assert!(
        seen.iter().all(Option::is_some),
        "both gilt counts drawn: {seen:?}"
    );
}
