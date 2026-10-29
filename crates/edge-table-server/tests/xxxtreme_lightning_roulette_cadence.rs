//! Stormglass Roulette's cadence (XLR-07; spec "Cadence and the Result stamp", ADRs 0002 and
//! 0004): the strike timeline the table publishes, the branch-aware Result stamp, and Normal
//! and Turbo. Worked values come from the spec's reveal-plan table and the grill log
//! (Q62–Q67); bands come from the research's `cadence-bands.json`.
#![expect(
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "whole milliseconds of a few seconds, compared exactly as the bands write them"
)]
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    quote::{types::QuoteRequest, validate::ValidateBook},
    run_draw::NativeRound,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    favourites::BookFacts,
    game::{Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext, TargetQuote},
    games::xxxtreme_lightning_roulette::{
        cadence::{self, Plan},
        module::Stormglass,
    },
    protocol::{PublicBook, Rate, Refusal, TableInfo},
    seat::Step,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::{cell::RefCell, path::Path, rc::Rc};

fn plan(forks: usize, restrikes: usize) -> Plan {
    Plan { forks, restrikes }
}

#[test]
fn the_board_rises_where_the_grill_worked_it_out() {
    // Q62–Q63: strikes only 5.18 s; forks max(8.25 + 0.35(n − 1), 8.60) s; a restrike 8.08 s;
    // forks and a restrike 11.15 + 0.35(n − 1) s. To the millisecond, 8.25 s is 8,251 ms, so
    // two forks board at 8,601 ms, just past the floor.
    assert_eq!(cadence::planned(plan(0, 0)).board_ms, 5_181);
    assert_eq!(cadence::planned(plan(1, 0)).board_ms, 8_600);
    assert_eq!(cadence::planned(plan(2, 0)).board_ms, 8_601);
    assert_eq!(cadence::planned(plan(3, 0)).board_ms, 8_951);
    assert_eq!(cadence::planned(plan(5, 0)).board_ms, 9_651);
    assert_eq!(cadence::planned(plan(0, 1)).board_ms, 8_082);
    assert_eq!(cadence::planned(plan(1, 1)).board_ms, 11_152);
    assert_eq!(cadence::planned(plan(5, 1)).board_ms, 12_552);
}

#[test]
fn the_timeline_total_is_the_bundles_planned_end() {
    // `tools/analyse.py` `planned`: strikes only 3,402 ms; each fork adds 350 ms after
    // 4,852 ms; a restrike alone 5,103 ms; one fork and a restrike 6,553 ms.
    assert_eq!(cadence::planned(plan(0, 0)).total_ms, 3_402);
    assert_eq!(cadence::planned(plan(1, 0)).total_ms, 4_852);
    assert_eq!(cadence::planned(plan(5, 0)).total_ms, 6_252);
    assert_eq!(cadence::planned(plan(0, 1)).total_ms, 5_103);
    assert_eq!(cadence::planned(plan(1, 1)).total_ms, 6_553);
}

#[test]
fn the_result_model_is_c_plus_t_plus_the_allowance() {
    // Spec reveal-plan table: strikes 16.00 / 11.85 s; forks 18.35–19.75 / 14.20–15.60 s
    // before the clamp; restrike 18.60 / 14.45 s; both 20.05–21.45 / 15.90–17.30 s.
    let model = |p, rate| cadence::result_model_ms(p, rate).unwrap_or_default();
    assert_eq!(model(plan(0, 0), Rate::Normal), 16_002);
    assert_eq!(model(plan(0, 0), Rate::Turbo), 11_852);
    assert_eq!(model(plan(1, 0), Rate::Normal), 18_352);
    assert_eq!(model(plan(5, 0), Rate::Normal), 19_752);
    assert_eq!(model(plan(5, 0), Rate::Turbo), 15_602);
    assert_eq!(model(plan(0, 1), Rate::Normal), 18_603);
    assert_eq!(model(plan(0, 1), Rate::Turbo), 14_453);
    assert_eq!(model(plan(1, 1), Rate::Normal), 20_053);
    assert_eq!(model(plan(5, 1), Rate::Normal), 21_453);
    assert_eq!(model(plan(5, 1), Rate::Turbo), 17_303);
    assert_eq!(cadence::result_model_ms(plan(0, 0), Rate::Ultra), None);
}

const BANDS_TEXT: &str = include_str!(
    "../../../games/xxxtreme-lightning-roulette/validation/rea-baseline/cadence-bands.json"
);

fn bands() -> Value {
    serde_json::from_str(BANDS_TEXT).unwrap_or_else(|e| unreachable!("cadence-bands.json: {e}"))
}

/// One Playback Rate, its key in the served table and its profile in the bands.
const RATES: [(Rate, &str, &str); 2] = [
    (Rate::Normal, "normal", "normal"),
    (Rate::Turbo, "turbo", "fast"),
];

/// The branch names: served, and in the bands.
const BRANCHES: [(&str, &str); 3] = [
    ("strikes", "base"),
    ("forks", "chain"),
    ("restrike", "double"),
];

fn number(value: &Value) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| unreachable!("not a number: {value}"))
}

/// The bands' row `beat` of `branch` for `device` in `profile`.
fn band(profile: &str, device: &str, beat: &str, branch: &str) -> Value {
    bands()["profiles"][profile][device]["beats"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["beat"] == beat && row["branch"] == branch)
                .cloned()
        })
        .unwrap_or_else(|| unreachable!("no band {profile}/{device}/{beat}/{branch}"))
}

/// A served value in seconds as whole milliseconds.
fn served_ms(value: &Value) -> f64 {
    (number(value) * 1000.0).round()
}

/// The served value is the band's median within the band's tolerance.
fn near_median(served: &Value, row: &Value, what: &str) {
    let tol = number(&row["tolerance_ms"]);
    let median = number(&row["observed"]["median"]);
    let value = served_ms(served);
    assert!(
        (value - median).abs() <= tol,
        "{what}: served {value} ms, band median {median} ± {tol}"
    );
}

/// The served value falls inside the band's row widened by its tolerance.
fn inside(served_ms: f64, row: &Value, what: &str) {
    let tol = number(&row["tolerance_ms"]);
    let (lo, hi) = (
        number(&row["observed"]["min"]) - tol,
        number(&row["observed"]["max"]) + tol,
    );
    assert!(
        (lo..=hi).contains(&served_ms),
        "{what}: {served_ms} ms outside [{lo}, {hi}]"
    );
}

/// The served row is the band's row: its min, median and max (to the millisecond), its
/// sample size and its tolerance.
fn same_row(served: &Value, row: &Value, what: &str) {
    for key in ["min", "median", "max"] {
        assert_eq!(
            served_ms(&served[key]),
            number(&row["observed"][key]).round(),
            "{what} {key}"
        );
    }
    assert_eq!(served["n"], row["observed"]["n"], "{what} n");
    assert_eq!(
        served_ms(&served["tolerance"]),
        number(&row["tolerance_ms"]),
        "{what} tolerance"
    );
}

fn served() -> Value {
    cadence::table()
}

#[test]
fn the_table_names_its_campaign_profiles_and_samples() {
    let table = served();
    let bands = bands();
    assert_eq!(table["source"]["campaign"], bands["campaign"]);
    assert_eq!(table["source"]["campaign"], cadence::CAMPAIGN);
    assert_eq!(table["source"]["table"], cadence::BANDS);
    assert_eq!(
        table["source"]["profiles"],
        json!({"normal": "normal", "turbo": "fast"})
    );
    for (_, rate, profile) in RATES {
        let desktop = &bands["profiles"][profile]["desktop"];
        let samples = &table["source"]["samples"][rate];
        assert_eq!(samples["rounds"], desktop["rounds"], "{rate}");
        assert_eq!(
            samples["sessions"].as_u64(),
            desktop["sessions"].as_array().map(|s| s.len() as u64),
            "{rate}"
        );
    }
    assert_eq!(
        table["rates"]["ultra"]["local"],
        json!({"pending": "CM-51"})
    );
}

#[test]
fn the_rows_per_branch_are_the_bands_rows() {
    let table = served();
    for (_, rate, profile) in RATES {
        let local = &table["rates"][rate]["local"];
        for (branch, band_branch) in BRANCHES {
            same_row(
                &local["result"][branch],
                &band(profile, "desktop", "result", band_branch),
                &format!("{rate} result {branch}"),
            );
            same_row(
                &local["board_rise"][branch],
                &band(profile, "desktop", "tombstones_rise_start", band_branch),
                &format!("{rate} board {branch}"),
            );
            same_row(
                &local["ball"]["first_impact"][branch],
                &band(profile, "desktop", "first_ball_impact_sound", band_branch),
                &format!("{rate} first impact {branch}"),
            );
        }
    }
}

#[test]
#[expect(clippy::too_many_lines, reason = "one row per served beat")]
fn every_served_beat_is_its_bands_median_within_tolerance() {
    let table = served();
    for (_, rate, profile) in RATES {
        let local = &table["rates"][rate]["local"];
        let desk = |beat: &str, branch: &str| band(profile, "desktop", beat, branch);
        let pairs: [(&Value, Value, &str); 17] = [
            (&local["credit"], desk("credit", "all"), "credit"),
            (
                &local["result_sound"],
                desk("result_sound_rel_result", "all"),
                "result sound",
            ),
            (
                &local["ball"]["last_impact_before_result"],
                desk("last_ball_impact_rel_result", "all"),
                "last impact",
            ),
            (
                &local["rebet_pills"]["in"],
                desk("rebet_in_start", "all"),
                "pills in",
            ),
            (
                &local["rebet_pills"]["in_duration"],
                desk("rebet_in_duration", "all"),
                "pills in duration",
            ),
            (
                &local["rebet_pills"]["hold"],
                desk("rebet_hold", "all"),
                "pills hold",
            ),
            (
                &local["rebet_pills"]["out"],
                desk("rebet_out_start", "all"),
                "pills out",
            ),
            (
                &local["rebet_pills"]["out_end"],
                desk("rebet_out_end", "all"),
                "pills out end",
            ),
            (
                &local["winning_chips_collected"],
                desk("win_chip_sound_rel_result", "all"),
                "winning chips",
            ),
            (
                &local["camera_to_grid"]["win"]["at"],
                desk("cam_back_start", "win"),
                "camera to grid win",
            ),
            (
                &local["camera_to_grid"]["win"]["duration"],
                desk("cam_back_duration", "win"),
                "camera to grid win duration",
            ),
            (
                &local["camera_to_grid"]["loss"]["at"],
                desk("cam_back_start", "loss"),
                "camera to grid loss",
            ),
            (
                &local["camera_to_grid"]["loss"]["duration"],
                desk("cam_back_duration", "loss"),
                "camera to grid loss duration",
            ),
            (
                &local["bets_open"]["win"],
                desk("bets_open", "win"),
                "bets open win",
            ),
            (
                &local["bets_open"]["loss"],
                desk("bets_open", "loss"),
                "bets open loss",
            ),
            (
                &local["tile"]["out"]["win"],
                desk("bets_open", "win"),
                "tile out win",
            ),
            (
                &local["tile"]["out"]["loss"],
                desk("bets_open", "loss"),
                "tile out loss",
            ),
        ];
        for (served, row, what) in pairs {
            near_median(served, &row, &format!("{rate} {what}"));
        }
        assert_eq!(local["tile"]["in"], 0.0, "the tile is the Result");

        // Phones: the board-to-wheel flight and the payout overview, where captured.
        for device in ["portrait", "landscape"] {
            let phone = &local["phone"][device];
            if bands()["profiles"][profile][device].is_null() {
                assert!(phone["pending"].is_string(), "{rate} {device}: {phone}");
                continue;
            }
            let row = |beat: &str, branch: &str| band(profile, device, beat, branch);
            near_median(
                &phone["board_to_wheel"]["at"],
                &row("cam_out_start", "all"),
                device,
            );
            near_median(
                &phone["board_to_wheel"]["duration"],
                &row("cam_out_duration", "all"),
                device,
            );
            near_median(
                &phone["payout_overview"]["at"],
                &row("cam_payout_start", "win"),
                device,
            );
            near_median(
                &phone["payout_overview"]["duration"],
                &row("cam_payout_duration", "win"),
                device,
            );
        }

        // The configured losing-chip fade.
        assert_eq!(
            served_ms(&local["losing_chips"]["at"]),
            number(&bands()["configured"]["rounds_s"][profile]["losingChipsFadeOutDelay"]) * 1000.0,
            "{rate} losing chips"
        );
    }
}

#[test]
fn the_strike_beats_are_shared_by_every_rate_and_inside_both_profiles() {
    let table = served();
    let normal = &table["rates"]["normal"]["local"];
    let turbo = &table["rates"]["turbo"]["local"];
    for key in [
        "timeline",
        "charge",
        "camera_to_overview",
        "launch_after_board",
    ] {
        assert_eq!(
            normal[key], turbo[key],
            "{key} is the same at every rate (ADR 0004)"
        );
    }
    near_median(
        &normal["charge"]["sound"],
        &band("normal", "desktop", "lightning_charging_sound", "all"),
        "charge sound",
    );
    near_median(
        &normal["charge"]["visible"],
        &band("normal", "desktop", "gather_visible", "all"),
        "charge visible",
    );
    near_median(
        &normal["camera_to_overview"]["at"],
        &band("normal", "desktop", "cam_out_start", "all"),
        "camera out",
    );
    near_median(
        &normal["camera_to_overview"]["duration"],
        &band("normal", "desktop", "cam_out_duration", "all"),
        "camera out duration",
    );
    let end = served_ms(&normal["camera_to_overview"]["at"])
        + served_ms(&normal["camera_to_overview"]["duration"]);
    near_median(
        &json!(end / 1000.0),
        &band("normal", "desktop", "cam_out_end", "all"),
        "camera at the overview",
    );
    for (_, rate, profile) in RATES {
        let local = &table["rates"][rate]["local"];
        let row = |beat: &str| band(profile, "desktop", beat, "all");
        inside(
            served_ms(&local["charge"]["sound"]),
            &row("lightning_charging_sound"),
            rate,
        );
        inside(
            served_ms(&local["charge"]["visible"]),
            &row("gather_visible"),
            rate,
        );
        inside(
            served_ms(&local["camera_to_overview"]["at"]),
            &row("cam_out_start"),
            rate,
        );
        inside(end, &row("cam_out_end"), rate);
    }
}

#[test]
fn the_timeline_is_the_bundles_configured_table_with_the_fitted_holds() {
    let bands = bands();
    let configured = &bands["configured"]["xxxtreme_lightning_timeline_ms"];
    let timeline = &served()["rates"]["normal"]["local"]["timeline"];
    // Every event that names a bundle key carries the bundle's values.
    let mut events: Vec<Value> = Vec::new();
    for block in [
        &timeline["opening"],
        &timeline["forks"]["lead"],
        &timeline["forks"]["each"],
        &timeline["restrike"],
    ] {
        events.extend(block.as_array().cloned().unwrap_or_default());
    }
    let mut checked = 0;
    for event in &events {
        let keys: Vec<&str> = event["bundle"]
            .as_str()
            .unwrap_or_default()
            .split('/')
            .filter(|k| !k.is_empty())
            .collect();
        for key in keys {
            let value = number(&configured[key]);
            let served = if key.ends_with("Delay") && !key.starts_with("beforeChain") {
                number(&event["delay_ms"])
            } else {
                number(&event["duration_ms"])
            };
            assert_eq!(served, value, "{key} in {event}");
            checked += 1;
        }
    }
    assert_eq!(
        checked, 18,
        "every bundle key the research's sequence reads"
    );
    assert_eq!(
        timeline["board"]["delay_ms"],
        configured["tombstoneDelayWhenNoDoubles"]
    );
    assert_eq!(
        timeline["board"]["delay_after_restrike_ms"],
        configured["tombstoneDelayWithDoubles"]
    );

    // The origin and the holds are the residuals' medians (Normal desktop), within the
    // video tolerance; the fork floor is the earliest fork board of the sample.
    let residual = |branch: &str| {
        number(&bands["profiles"]["normal"]["desktop"]["tombstone_minus_planned"][branch]["median"])
    };
    let tol = number(&bands["tolerance_ms"]["desktop"]["video"]);
    let close = |served: &Value, fitted: f64, what: &str| {
        assert!(
            (number(served) - fitted).abs() <= tol,
            "{what}: {served} vs {fitted}"
        );
    };
    close(&timeline["origin_ms"], residual("base"), "origin");
    close(
        &timeline["holds_ms"]["after_forks"],
        residual("chain") - residual("base"),
        "fork hold",
    );
    close(
        &timeline["holds_ms"]["after_restrike"],
        residual("double") - residual("base"),
        "restrike hold",
    );
    let earliest = ["normal", "fast"]
        .iter()
        .map(|p| number(&band(p, "desktop", "tombstones_rise_start", "chain")["observed"]["min"]))
        .fold(f64::INFINITY, f64::min);
    close(&timeline["fork_board_floor_ms"], earliest, "fork floor");
}

#[test]
fn c_is_the_strikes_only_median_less_the_timeline_total() {
    let total = f64::from(u32::try_from(cadence::planned(plan(0, 0)).total_ms).unwrap_or(0));
    for (_, rate, profile) in RATES {
        let c = served_ms(&served()["rates"][rate]["local"]["result_model"]["c"]);
        let row = band(profile, "desktop", "result", "base");
        let fitted = number(&row["observed"]["median"]) - total;
        assert!(
            (c - fitted).abs() <= number(&row["tolerance_ms"]),
            "{rate}: C {c} vs {fitted}"
        );
    }
}

/// Round IDs as the ledger writes them, for the jitter.
fn rounds() -> impl Iterator<Item = String> {
    (0..300).map(|i| {
        format!(
            "{:032x}",
            u128::from(i as u32).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        )
    })
}

#[test]
fn the_board_and_the_result_land_inside_their_rows_for_every_spin_of_the_law() {
    for (rate, name, profile) in RATES {
        for restrikes in 0..=1 {
            for forks in 0..=5 {
                let p = plan(forks, restrikes);
                assert!(p.within_law());
                let branch = BRANCHES[match (forks, restrikes) {
                    (_, 1..) => 2,
                    (1.., 0) => 1,
                    _ => 0,
                }]
                .1;
                let what = format!("{name} {forks} forks {restrikes} restrikes");
                let board = cadence::planned(p).board_ms;
                inside(
                    board as f64,
                    &band(profile, "desktop", "tombstones_rise_start", branch),
                    &what,
                );
                let floor = served_ms(
                    &served()["rates"][name]["local"]["result_model"]["post_strike_floor"],
                );
                let result = band(profile, "desktop", "result", branch);
                for round in rounds() {
                    let at = cadence::reveal_after_ms(&round, rate, Some(p));
                    inside(at as f64, &result, &what);
                    assert!(
                        at as f64 >= board as f64 + floor,
                        "{what}: {at} after board {board}"
                    );
                }
            }
        }
    }
}

#[test]
fn turbo_is_exactly_4_15_s_before_normal_before_jitter() {
    for restrikes in 0..=3 {
        for forks in 0..=9 {
            let p = plan(forks, restrikes);
            let normal = cadence::result_model_ms(p, Rate::Normal).unwrap_or_default();
            let turbo = cadence::result_model_ms(p, Rate::Turbo).unwrap_or_default();
            assert_eq!(normal - turbo, 4_150, "{forks} forks {restrikes} restrikes");
            // The strikes are the same at both rates (ADR 0004).
            assert_eq!(cadence::planned(p), cadence::planned(p));
        }
    }
}

#[test]
fn beyond_the_law_the_model_and_the_floors_apply() {
    for (rate, name, _) in RATES {
        let floor =
            served_ms(&served()["rates"][name]["local"]["result_model"]["post_strike_floor"])
                as u64;
        for (forks, restrikes) in [(6, 0), (7, 0), (9, 0), (0, 2), (3, 2), (5, 3), (9, 3)] {
            let p = plan(forks, restrikes);
            assert!(!p.within_law());
            let model = cadence::result_model_ms(p, rate).unwrap_or_default();
            let board = cadence::planned(p).board_ms;
            let mut seen_low = false;
            for round in rounds() {
                let at = cadence::reveal_after_ms(&round, rate, Some(p));
                assert!(at >= board + floor, "{name} {forks}/{restrikes}: floor");
                assert!(
                    at.abs_diff(model) <= 300 || at == board + floor,
                    "{name} {forks}/{restrikes}: {at} vs model {model}"
                );
                seen_low |= at < model;
            }
            // No row clamp: the jitter reaches below the model unless the floor binds.
            assert!(
                seen_low || model < board + floor + 300,
                "{name} {forks}/{restrikes}"
            );
        }
    }
}

#[test]
fn without_a_recorded_plan_the_stamp_is_the_strikes_only_result() {
    let table = Stormglass::new();
    let rows: Vec<Value> = RATES
        .iter()
        .map(|(_, _, profile)| band(profile, "desktop", "result", "base"))
        .collect();
    for round in rounds() {
        for ((rate, _, _), row) in RATES.iter().zip(&rows) {
            let at = table.reveal_after_ms(&round, *rate);
            assert_eq!(
                at,
                cadence::reveal_after_ms(&round, *rate, Some(plan(0, 0)))
            );
            inside(at as f64, row, "no plan");
        }
        assert_eq!(table.reveal_after_ms(&round, Rate::Ultra), 0);
    }
    assert!(table.has_rate(Rate::Normal) && table.has_rate(Rate::Turbo));
    assert!(!table.has_rate(Rate::Ultra), "Ultra arrives with XLR-22");
}

const GAME: &str = "xxxtreme-lightning-roulette";

/// Every call the core makes through the game module seam, in order.
type Calls = Rc<RefCell<Vec<String>>>;

/// Stormglass behind the seam, recording every seam method the core calls (all of
/// `GameModule`) before delegating it.
struct Recording {
    inner: Stormglass,
    calls: Calls,
}

impl Recording {
    fn note(&self, call: impl Into<String>) {
        self.calls.borrow_mut().push(call.into());
    }
}

impl GameModule for Recording {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.note("open");
        self.inner.open(context)
    }
    fn draws(&self) -> Draws {
        self.note("draws");
        self.inner.draws()
    }
    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        self.note("play");
        self.inner.play()
    }
    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        self.note("command");
        self.inner.command(command)
    }
    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        self.note("target_quote");
        self.inner.target_quote(target)
    }
    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        self.note("quote_request");
        self.inner.quote_request()
    }
    fn rules(&self) -> &dyn ValidateBook {
        self.note("rules");
        self.inner.rules()
    }
    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        self.note("commit");
        self.inner.commit()
    }
    fn release(&mut self) {
        self.note("release");
        self.inner.release();
    }
    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        self.note("outcome");
        self.inner.outcome(outcome)
    }
    fn run_outcome(&self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        self.note("run_outcome");
        self.inner.run_outcome(outcome)
    }
    fn run_hold_ms(&self, rate: Rate) -> u64 {
        self.note("run_hold_ms");
        self.inner.run_hold_ms(rate)
    }
    fn credited(&mut self, available: i64) {
        self.note("credited");
        self.inner.credited(available);
    }
    fn reveal_after_ms(&self, round: &str, rate: Rate) -> u64 {
        let at = self.inner.reveal_after_ms(round, rate);
        self.note(format!("reveal_after_ms {round:?} {rate:?} = {at}"));
        at
    }
    fn previous_book(&self) -> PublicBook {
        self.note("previous_book");
        self.inner.previous_book()
    }
    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        self.note("describe_book");
        self.inner.describe_book(book)
    }
    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        self.note("statistics");
        self.inner.statistics(history)
    }
    fn has_rate(&self, rate: Rate) -> bool {
        self.note("has_rate");
        self.inner.has_rate(rate)
    }
}

/// The Result stamps in `calls`, each with the call the core made just before it. A Run's
/// budget sizes its slot with `reveal_after_ms("", rate)` before any round is drawn (CM-50):
/// an estimate for tables that commit Runs, not a Result stamp, so it is left out.
fn stamps(calls: &[String]) -> Vec<(&str, &str)> {
    calls
        .iter()
        .enumerate()
        .filter(|(_, call)| {
            call.starts_with("reveal_after_ms") && !call.starts_with("reveal_after_ms \"\"")
        })
        .map(|(at, call)| {
            let before = at.checked_sub(1).map_or("nothing", |b| calls[b].as_str());
            (call.as_str(), before)
        })
        .collect()
}

/// Every Result stamp follows an `outcome()` of the same table with no other seam call
/// between them.
fn assert_outcome_just_before_every_stamp(calls: &[String]) {
    let stamps = stamps(calls);
    assert!(!stamps.is_empty(), "the core stamped no Result: {calls:?}");
    for (stamp, before) in stamps {
        assert_eq!(
            before, "outcome",
            "{stamp} was not called just after outcome(): {calls:?}"
        );
    }
}

/// Plays `spins` spins of one red chip at Stormglass at each of `rates` through the Table
/// Server's command API on the local ledger, and returns the seam calls the core made.
fn served_calls(rates: &[Rate], spins: usize) -> Vec<String> {
    let calls: Calls = Rc::default();
    let mut games = GameRegistry::standard();
    let listing = games
        .listing(GAME)
        .cloned()
        .unwrap_or_else(|| unreachable!("{GAME} is listed"));
    let recorded = Rc::clone(&calls);
    games.register(listing, move || {
        Box::new(Recording {
            inner: Stormglass::new(),
            calls: Rc::clone(&recorded),
        })
    });
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [9; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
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
    let mut run = |command| {
        let reply = server.execute("test", command).to_json();
        assert!(reply.get("refused").is_none(), "{reply}");
        reply
    };
    run(Command::OpenTable { game: GAME.into() });
    for rate in rates {
        run(Command::SetRate { rate: *rate });
        for _ in 0..spins {
            run(Command::Place {
                target: "red".into(),
                chips: 1,
            });
            let spun = run(Command::Commit { quote_id: None });
            let kinds: Vec<&str> = spun["events"]
                .as_array()
                .unwrap_or_else(|| unreachable!("{spun}"))
                .iter()
                .filter_map(|event| event["kind"].as_str())
                .collect();
            assert!(
                kinds.contains(&"outcome_determined"),
                "a spin reveals: {spun}"
            );
        }
    }
    calls.take()
}

#[test]
fn the_core_calls_outcome_immediately_before_every_reveal_stamp() {
    // SR-1 is pending: the module reads the plan `outcome()` recorded, so every call of the
    // seam's `reveal_after_ms` for a round must follow an `outcome()` of the same table with
    // no other seam call between them (ADR 0002, grill Q18–Q19). Observed at runtime: the
    // Table Server plays real spins at Normal and Turbo through a module that records the
    // order of the core's calls.
    let (rates, spins) = ([Rate::Normal, Rate::Turbo], 4);
    let calls = served_calls(&rates, spins);
    assert_eq!(
        stamps(&calls).len(),
        rates.len() * spins,
        "one Result stamp a spin: {calls:?}"
    );
    assert_outcome_just_before_every_stamp(&calls);
}

#[test]
#[should_panic(expected = "was not called just after outcome()")]
fn a_stamp_before_its_outcome_is_caught() {
    // The order check itself: a core that stamped the reveal first would fail it.
    let reordered: Vec<String> = [
        "open",
        "command",
        "commit",
        "reveal_after_ms \"b1\" Normal = 5180",
        "outcome",
        "credited",
    ]
    .map(String::from)
    .to_vec();
    assert_outcome_just_before_every_stamp(&reordered);
}

#[test]
fn the_timeline_fixture_equals_its_generator() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/xxxtreme-lightning-roulette/timeline.json"
    );
    let generated = cadence::timeline_fixture_json().unwrap_or_else(|e| unreachable!("json: {e}"));
    if std::env::var_os("XLR_WRITE_FIXTURES").is_some() {
        let dir = Path::new(path).parent().unwrap_or_else(|| unreachable!());
        std::fs::create_dir_all(dir).unwrap_or_else(|e| unreachable!("dir: {e}"));
        std::fs::write(path, &generated).unwrap_or_else(|e| unreachable!("write: {e}"));
        return;
    }
    let file = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        file == generated,
        "{path} is stale: rerun with XLR_WRITE_FIXTURES=1"
    );
    let fixture: Value = serde_json::from_str(&file).unwrap_or_default();
    let spins = fixture["spins"].as_array().cloned().unwrap_or_default();
    assert_eq!(spins.len(), 40, "0–9 forks × 0–3 restrikes");
    // Worked spot checks, independent of the generator: a strikes-only board at 5,181 ms and
    // a three-fork, one-restrike Result model at 12.60 + 7.253 + 0.90 s.
    let find = |f: u64, r: u64| {
        spins
            .iter()
            .find(|s| s["forks"] == f && s["restrikes"] == r)
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(find(0, 0)["board_ms"], 5_181);
    assert_eq!(find(3, 1)["result_model_ms"]["normal"], 20_753);
    assert_eq!(find(3, 1)["result_model_ms"]["turbo"], 16_603);
    let first = &find(1, 0)["events"];
    assert_eq!(
        first[0],
        json!({"event": "camera_focus", "start_ms": 1_780, "end_ms": 1_780})
    );
    // The strike lands at 3.03 s for 500 ms; the fork warning at 4.18 s (spec).
    assert_eq!(first[2]["start_ms"], 3_030);
    assert_eq!(first[2]["end_ms"], 3_530);
    assert_eq!(first[6]["event"], "fork_warning");
    assert_eq!(first[6]["start_ms"], 4_181);
}

/// The roulette kit's ball planner (S11) runs backward from the Result on this table's flat
/// and 3D wheels; its bands are served with the rest of the cadence, never written in the
/// browser. They are CM-36's measured wheel, the same bands American Roulette serves (its
/// pinned browser fixture is the copy read here); `leave_track` is not among them because here
/// the ball leaves the track a solved interval before each spin's own Result (XLR-14 checks
/// the whole run against this reference's motion).
#[test]
fn the_ball_planner_bands_are_the_kits_measured_wheel() {
    let american: Value = serde_json::from_str(include_str!(
        "../../../web/src/games/american-roulette/fixtures/cadence.json"
    ))
    .unwrap_or_else(|e| unreachable!("american fixture: {e}"));
    let table = served();
    for rate in ["normal", "turbo"] {
        let planner = &table["rates"][rate]["local"]["ball"]["planner"];
        let measured = &american["rates"][rate]["local"]["ball"];
        for band in [
            "ring_before_result",
            "descent",
            "rest_before_result",
            "revolutions",
            "speed_at_leave",
            "decay",
        ] {
            assert_eq!(planner[band], measured[band], "{rate} {band}");
        }
        assert!(planner["leave_track"].is_null(), "{rate}: {planner}");
    }
}

#[test]
fn the_browsers_test_fixture_is_the_served_table() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../web/src/games/xxxtreme-lightning-roulette/fixtures/cadence.json"
    ))
    .unwrap_or_else(|e| unreachable!("fixture: {e}"));
    assert_eq!(
        served(),
        fixture,
        "web/src/games/xxxtreme-lightning-roulette/fixtures/cadence.json drifted"
    );
}
