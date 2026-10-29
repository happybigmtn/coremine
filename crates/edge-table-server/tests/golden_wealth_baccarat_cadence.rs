//! Touchstone's Normal cadence (GW-07; spec "Timing per the REA bands"; grill Q92–Q111, F9, F10,
//! C12, C13): every number the table serves at Normal lies inside its desktop row of the REA
//! baseline, widened by the row's tolerance (50 ms DOM and websocket, 100 ms video, 150 ms audio),
//! for all twelve card-count × branch combinations. Only `cycle` rows with n < 5 are advisory: they
//! are reported, not asserted (Q109); every per-beat row binds at any n. Each desktop row is either
//! checked here or named in [`NOT_SERVED`] with the reason.
use edge_table_server::games::golden_wealth_baccarat::cadence::{self, Branch, Schedule};
use serde_json::Value;
use std::collections::BTreeSet;

const BANDS: &str = include_str!(
    "../../../games/golden-wealth-baccarat/validation/rea-baseline/cadence-bands.json"
);

/// Branches with no desktop `face_last_to_result` row, and why: their hold before the result is
/// derived, and bound only through the result rows (GW-R1).
const UNMEASURED_FACE_TO_RESULT: [(&str, &str); 1] = [(
    "losing_match",
    "none of the three desktop losing-match rounds reconciles its face detections with its card count",
)];

/// Desktop rows the server does not serve, and why.
const NOT_SERVED: [(&str, &str); 14] = [
    (
        "input_to_commit",
        "the player's DEAL input before the commit, not a server beat",
    ),
    (
        "server_result",
        "the reference server's reply latency, not a presentation beat",
    ),
    ("deal_tap_sound", "sound cue, GW-10"),
    ("hud_cue_sound", "sound cue, GW-10"),
    ("golden_reveal_sound_dur", "sound cue length, GW-10"),
    (
        "card_slide_1_sound",
        "checked as the first slide; the sound itself is GW-10",
    ),
    ("card_flip_1_sound", "sound cue, GW-10"),
    ("flip_sound_to_face", "sound cue lead, GW-10"),
    (
        "result_sound",
        "sound cue, GW-10 (the boosted bed is a labelled adaptation)",
    ),
    ("result_sound_dur", "sound cue length, GW-10"),
    ("credit_sound", "sound cue, GW-10"),
    ("cam_return_sound", "sound cue, GW-10"),
    ("bets_open_sound", "sound cue, GW-10"),
    (
        "golden_sound_to_first_card",
        "checked as wake-to-first-card; the sound itself is GW-10",
    ),
];

struct Rows {
    beats: Vec<Value>,
    checked: BTreeSet<String>,
    advisories: Vec<String>,
}

impl Rows {
    fn desktop() -> Self {
        let bands: Value =
            serde_json::from_str(BANDS).unwrap_or_else(|e| unreachable!("bands: {e}"));
        Self {
            beats: bands["devices"]["desktop"]["beats"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
            checked: BTreeSet::new(),
            advisories: Vec::new(),
        }
    }

    fn find(&self, beat: &str, branch: &str) -> Option<&Value> {
        self.beats
            .iter()
            .find(|r| r["beat"] == beat && r["branch"] == branch)
    }

    fn row(&self, beat: &str, branch: &str) -> &Value {
        self.find(beat, branch)
            .unwrap_or_else(|| unreachable!("no desktop row {beat}/{branch}"))
    }

    /// The row's [min − tolerance, max + tolerance] in ms, and its n.
    fn band(&self, beat: &str, branch: &str) -> (f64, f64, u64) {
        let row = self.row(beat, branch);
        let n = |v: &Value| v.as_f64().unwrap_or_else(|| unreachable!("{v}"));
        let tol = n(&row["tolerance_ms"]);
        (
            n(&row["observed"]["min"]) - tol,
            n(&row["observed"]["max"]) + tol,
            row["observed"]["n"].as_u64().unwrap_or(0),
        )
    }

    /// Asserts `value` (ms) inside the row `beat`/`branch`.
    fn bind(&mut self, beat: &str, branch: &str, value: u64, what: &str) {
        let (lo, hi, _) = self.band(beat, branch);
        #[expect(clippy::cast_precision_loss, reason = "seconds of milliseconds")]
        let v = value as f64;
        assert!(
            v >= lo && v <= hi,
            "{what}: {value} ms outside {beat}/{branch} [{lo}, {hi}]"
        );
        self.checked.insert(beat.to_owned());
    }

    /// Reports `value` against a `cycle` row: asserted when n ≥ 5, reported when n < 5 (Q109).
    fn cycle(&mut self, branch: &str, value: u64, what: &str) {
        let (lo, hi, n) = self.band("cycle", branch);
        #[expect(clippy::cast_precision_loss, reason = "seconds of milliseconds")]
        let v = value as f64;
        let inside = v >= lo && v <= hi;
        if n < 5 {
            self.advisories.push(format!(
                "advisory cycle/{branch} (n = {n}): {what} {value} ms {} [{lo}, {hi}]",
                if inside { "inside" } else { "outside" }
            ));
        } else {
            assert!(
                inside,
                "{what}: {value} ms outside cycle/{branch} [{lo}, {hi}]"
            );
        }
        self.checked.insert("cycle".to_owned());
    }
}

fn check(rows: &mut Rows, cards: usize, branch: Branch) {
    let s: Schedule = cadence::schedule(cards, branch);
    let what = |beat: &str| format!("{cards} cards, {}: {beat}", branch.band());
    before_the_faces(rows, &s, &what);
    from_the_faces(rows, &s, cards, branch, &what);
}

/// Bets close, the touchstone, the assay cards, the deal flight and the slides.
fn before_the_faces(rows: &mut Rows, s: &Schedule, what: &dyn Fn(&str) -> String) {
    // Bets close.
    rows.bind("hud_out_start", "all", s.hud_out.at, &what("HUD out"));
    rows.bind("hud_out_end", "all", s.hud_out.end(), &what("HUD out end"));
    rows.bind(
        "fee_banner_out_start",
        "all",
        s.fee_line_out.at,
        &what("fee line out"),
    );
    rows.bind(
        "fee_banner_out_end",
        "all",
        s.fee_line_out.end(),
        &what("fee line out end"),
    );
    rows.bind(
        "roads_out_end",
        "all",
        s.roads_out_end,
        &what("roads out end"),
    );

    // The touchstone and the five assay cards.
    rows.bind(
        "golden_reveal_sound_start",
        "all",
        s.touchstone_wake,
        &what("touchstone wakes"),
    );
    assert_eq!(s.assay.len(), 5, "{}", what("five assay cards"));
    for (k, at) in s.assay.iter().enumerate() {
        rows.bind(
            &format!("golden_in_{}", k + 1),
            "all",
            *at,
            &what("assay card"),
        );
    }
    rows.bind("golden_first", "all", s.assay[0], &what("first assay card"));
    rows.bind("golden_all", "all", s.assay[4], &what("fifth assay card"));
    for pair in s.assay.windows(2) {
        rows.bind(
            "golden_interval",
            "all",
            pair[1] - pair[0],
            &what("assay interval"),
        );
    }
    rows.bind(
        "golden_sound_to_first_card",
        "all",
        s.assay[0] - s.touchstone_wake,
        &what("wake to first assay card"),
    );

    // The deal flight and the slides.
    rows.bind(
        "cam_to_deal_start",
        "all",
        s.camera_to_deal.at,
        &what("camera leaves"),
    );
    rows.bind(
        "cam_to_deal_dur",
        "all",
        s.camera_to_deal.duration,
        &what("camera flight"),
    );
    rows.bind(
        "cam_to_deal_end",
        "all",
        s.camera_to_deal.end(),
        &what("camera lands"),
    );
    rows.bind(
        "golden_all_to_cam",
        "all",
        s.camera_to_deal.at - s.assay[4],
        &what("fifth assay card to camera"),
    );
    assert_eq!(s.slides.len(), 4, "{}", what("four slides"));
    rows.bind(
        "card_slide_1_sound",
        "all",
        s.slides[0],
        &what("first slide"),
    );
    rows.checked.insert("card_slide_1_sound".into());
    for pair in s.slides.windows(2) {
        rows.bind(
            "card_slide_interval",
            "all",
            pair[1] - pair[0],
            &what("slide interval"),
        );
    }
}

/// The faces, the result and every beat after it.
fn from_the_faces(
    rows: &mut Rows,
    s: &Schedule,
    cards: usize,
    branch: Branch,
    what: &dyn Fn(&str) -> String,
) {
    let b = branch.band();
    // Faces: the four initial ones inside face_1…face_4 of every card count (C13); third cards
    // are derived and bound only through the result rows and face_last_to_result.
    assert_eq!(s.faces.len(), cards, "{}", what("one face per card"));
    rows.bind("face_1", "all", s.faces[0], &what("Player 1 face"));
    rows.bind("face_2", "all", s.faces[1], &what("Player 2 face"));
    for count in ["cards_4", "cards_5", "cards_6"] {
        rows.bind("face_3", count, s.faces[2], &what("Banker 1 face"));
        rows.bind("face_4", count, s.faces[3], &what("Banker 2 face"));
    }
    assert!(
        s.faces.windows(2).all(|p| p[0] < p[1]),
        "{}",
        what("faces in turn order")
    );
    let last = *s.faces.last().unwrap_or(&0);
    rows.bind(
        "result",
        &format!("cards_{cards}"),
        s.result,
        &what("result"),
    );
    if rows.find("face_last_to_result", b).is_some() {
        rows.bind(
            "face_last_to_result",
            b,
            s.result - last,
            &what("last face to result"),
        );
    } else {
        assert!(
            UNMEASURED_FACE_TO_RESULT.iter().any(|(u, _)| *u == b),
            "{}",
            what("no face_last_to_result row and not named unmeasured")
        );
        assert!(
            s.result > last,
            "{}",
            what("the result after the last face")
        );
    }

    after_the_result(rows, s, b, what);
}
/// The beats after the result, per branch.
fn after_the_result(rows: &mut Rows, s: &Schedule, b: &str, what: &dyn Fn(&str) -> String) {
    // After the result.
    let after = |at: u64| at - s.result;
    rows.bind(
        "last_win_title",
        "all",
        after(s.last_win),
        &what("LAST WIN"),
    );
    rows.bind(
        "golden_out",
        b,
        after(s.touchstone_clear),
        &what("touchstone clear"),
    );
    rows.bind("credit", b, after(s.credit), &what("credit"));
    rows.bind(
        "result_banner_dur",
        b,
        after(s.slip_out),
        &what("result slip out"),
    );
    rows.bind(
        "cam_to_table_start",
        b,
        after(s.camera_return.at),
        &what("camera returns"),
    );
    rows.bind(
        "cam_to_table_after_credit",
        "all",
        s.camera_return.at - s.credit,
        &what("credit to camera return"),
    );
    rows.bind(
        "cam_to_table_dur",
        "all",
        s.camera_return.duration,
        &what("return flight"),
    );
    rows.bind("felt_clear", b, after(s.gather), &what("gather"));
    rows.bind("rebet_label", b, after(s.rebet), &what("REBET"));
    rows.bind("bets_open", b, after(s.bets_open), &what("bets open"));
    rows.bind(
        "bets_open_after_credit",
        "all",
        s.bets_open - s.credit,
        &what("credit to bets open"),
    );
    rows.bind(
        "hud_in_start",
        "all",
        s.hud_in.at - s.bets_open,
        &what("HUD back"),
    );
    rows.bind(
        "hud_in_dur",
        "all",
        s.hud_in.duration,
        &what("HUD back over"),
    );
    rows.bind(
        "fee_banner_in",
        "all",
        s.fee_line_in - s.bets_open,
        &what("fee line back"),
    );
    rows.cycle(b, s.bets_open, &what("commit to bets open"));

    // EDGE beats without a row of their own, ordered inside the rows above (Q107, Q108).
    assert_eq!(
        s.tarnish.at,
        s.result + 600,
        "{}",
        what("tarnish 0.6 s after the result")
    );
    assert_eq!(s.tarnish.duration, 500, "{}", what("tarnish over 0.5 s"));
    assert!(
        s.tarnish.end() < s.credit,
        "{}",
        what("tarnish before the credit")
    );
    assert_eq!(
        s.count_up.end(),
        s.credit,
        "{}",
        what("count-up lands at the credit")
    );
    assert!(
        s.count_up.at >= s.result,
        "{}",
        what("count-up after the result")
    );
}

#[test]
fn every_served_normal_number_lies_inside_its_desktop_row_for_all_twelve_combinations() {
    let mut rows = Rows::desktop();
    let mut combinations = 0;
    for cards in 4..=6 {
        for branch in Branch::ALL {
            check(&mut rows, cards, branch);
            combinations += 1;
        }
    }
    assert_eq!(combinations, 12);
    for line in &rows.advisories {
        #[expect(
            clippy::print_stdout,
            reason = "advisory cycle rows are reported, not asserted (Q109)"
        )]
        {
            println!("{line}");
        }
    }
    let skipped: BTreeSet<&str> = NOT_SERVED.iter().map(|(beat, _)| *beat).collect();
    let unbound: Vec<String> = rows
        .beats
        .iter()
        .filter_map(|r| r["beat"].as_str())
        .filter(|beat| !rows.checked.contains(*beat) && !skipped.contains(beat))
        .map(str::to_owned)
        .collect();
    assert!(
        unbound.is_empty(),
        "desktop rows neither bound nor named: {unbound:?}"
    );
}

#[test]
fn the_six_card_tie_and_four_card_losing_match_cycles_are_the_reported_advisories() {
    let mut rows = Rows::desktop();
    for cards in 4..=6 {
        for branch in Branch::ALL {
            check(&mut rows, cards, branch);
        }
    }
    let outside: Vec<&String> = rows
        .advisories
        .iter()
        .filter(|l| l.contains("outside"))
        .collect();
    assert!(
        outside
            .iter()
            .any(|l| l.contains("cycle/tie") && l.starts_with("advisory") && l.contains("6 cards")),
        "{outside:?}"
    );
    assert!(
        outside
            .iter()
            .any(|l| l.contains("cycle/losing_match") && l.contains("4 cards")),
        "{outside:?}"
    );
}

#[test]
fn the_composed_results_are_the_grill_logs_worked_examples() {
    // Q99, on the bands GW-R1 re-froze from reconciled face detections: a four-card plain coup
    // resolves at 9.66 s, a four-card tie at 9.35 + 1.38 = 10.73 s, a six-card losing match at
    // 11.28 + 0.23 = 11.51 s.
    assert_eq!(cadence::schedule(4, Branch::Plain).result, 9_660);
    assert_eq!(cadence::schedule(4, Branch::Tie).result, 10_730);
    assert_eq!(cadence::schedule(6, Branch::LosingMatch).result, 11_510);
    // Q96, Q98: the touchstone and the faces: the reconciled desktop medians (7463.5, 8063,
    // 8584, 9346.5 ms) and the thirds, 10.12 and 11.40 s less the plain 0.12 s.
    let s = cadence::schedule(6, Branch::Plain);
    assert_eq!(s.assay, [2_960, 3_315, 3_670, 4_025, 4_380]);
    assert_eq!(s.faces, [7_460, 8_060, 8_580, 9_350, 10_000, 11_280]);
}

#[test]
fn the_served_table_names_its_source_device_derived_beats_and_advisory_rows() {
    let t = cadence::table();
    assert_eq!(
        t["source"]["bands"],
        "games/golden-wealth-baccarat/validation/rea-baseline/cadence-bands.json"
    );
    assert_eq!(t["source"]["device"], "desktop 1440x900");
    let derived = t["source"]["derived"].to_string();
    assert!(derived.contains("third"), "{derived}");
    for (branch, _) in UNMEASURED_FACE_TO_RESULT {
        assert!(
            derived.contains(&format!("after_result.{branch}.last_face_to_result")),
            "{derived}"
        );
    }
    let advisory = t["source"]["advisory"].to_string();
    assert!(
        advisory.contains("cycle/losing_match") && advisory.contains("cycle/tie"),
        "{advisory}"
    );
    assert_eq!(t["units"], "seconds");
}

#[test]
fn the_served_table_carries_the_schedules_numbers() {
    let t = cadence::table();
    let normal = &t["rates"]["normal"]["local"];
    let secs = |ms: u64| {
        #[expect(clippy::cast_precision_loss, reason = "seconds of milliseconds")]
        let s = ms as f64 / 1000.0;
        s
    };
    for cards in 4..=6 {
        for branch in Branch::ALL {
            let s = cadence::schedule(cards, branch);
            let b = branch.band();
            let after = &normal["after_result"][b];
            let close = |v: &Value, ms: u64, what: &str| {
                let got = v.as_f64().unwrap_or_else(|| unreachable!("{what}: {v}"));
                assert!(
                    (got - secs(ms)).abs() < 1e-9,
                    "{what}: served {got}, schedule {ms} ms"
                );
            };
            close(
                &after["touchstone_clear"],
                s.touchstone_clear - s.result,
                "clear",
            );
            close(&after["credit"], s.credit - s.result, "credit");
            close(&after["gather"], s.gather - s.result, "gather");
            close(&after["rebet"], s.rebet - s.result, "rebet");
            close(&after["bets_open"], s.bets_open - s.result, "bets open");
            close(&normal["assay"]["first"], s.assay[0], "first assay card");
            close(&normal["touchstone_wake"], s.touchstone_wake, "wake");
        }
    }
    for (cards, median) in [("cards_4", 9.66), ("cards_5", 10.12), ("cards_6", 11.40)] {
        assert_eq!(
            normal["result"]["rows"][cards].as_f64(),
            Some(median),
            "{cards}"
        );
    }
    assert_eq!(
        t["rates"]["turbo"]["source"], "EDGE design, no reference rate",
        "Turbo is EDGE's (GW-09)"
    );
    assert!(t["rates"]["ultra"].is_null(), "no Ultra at a shared shoe");
}

mod branch_rule {
    //! The branch is a profile function of the drawn coup and the committed book (Q101, C11).
    use craps_terminal::baccarat::rules::{Card, Hand, Winner};
    use craps_terminal::boosted_baccarat::rules::{Bet, LightningCard, Round};
    use edge_table_server::games::golden_wealth_baccarat::{cadence::Branch, profile};
    use std::collections::BTreeMap;

    const fn c(rank: u8, suit: u8) -> Card {
        Card { rank, suit }
    }

    /// Player 9 (4♠ 5♥) over Banker 0 (K♦ Q♣), naturally; or a 6–6 tie (6♠ K♥ / 3♦ 3♣).
    fn coup(winner: Winner, assay: &[Card]) -> Round {
        let (player, banker) = match winner {
            Winner::Player => (vec![c(4, 0), c(5, 1)], vec![c(13, 2), c(12, 3)]),
            Winner::Banker => (vec![c(13, 2), c(12, 3)], vec![c(4, 0), c(5, 1)]),
            Winner::Tie => (vec![c(6, 0), c(13, 1)], vec![c(3, 2), c(3, 3)]),
        };
        Round {
            hand: Hand {
                player,
                banker,
                winner,
                natural: winner != Winner::Tie,
            },
            lightning: assay
                .iter()
                .map(|card| LightningCard {
                    card: *card,
                    multiplier: 3,
                })
                .collect(),
        }
    }

    fn book(bets: &[Bet]) -> BTreeMap<Bet, i64> {
        bets.iter().map(|bet| (*bet, 1_000)).collect()
    }

    const NOWHERE: Card = c(1, 0);

    #[test]
    fn a_win_with_no_match_anywhere_is_plain() {
        let round = coup(Winner::Player, &[NOWHERE]);
        assert_eq!(
            profile::branch(&round, &book(&[Bet::Player])),
            Branch::Plain
        );
    }

    #[test]
    fn a_match_on_the_losing_hand_is_a_losing_match() {
        let round = coup(Winner::Player, &[c(13, 2)]);
        assert_eq!(
            profile::branch(&round, &book(&[Bet::Player])),
            Branch::LosingMatch
        );
        assert_eq!(
            profile::branch(&round, &book(&[Bet::Banker])),
            Branch::LosingMatch
        );
    }

    #[test]
    fn a_backed_winning_hand_with_a_match_is_boosted() {
        let round = coup(Winner::Player, &[c(5, 1)]);
        assert_eq!(
            profile::branch(&round, &book(&[Bet::Player])),
            Branch::Boosted
        );
        // Banker wins with the match in its hand.
        let round = coup(Winner::Banker, &[c(5, 1)]);
        assert_eq!(
            profile::branch(&round, &book(&[Bet::Banker, Bet::Player])),
            Branch::Boosted
        );
    }

    #[test]
    fn an_unbacked_hallmark_on_the_winning_hand_takes_the_plain_branch() {
        let round = coup(Winner::Player, &[c(5, 1)]);
        assert_eq!(
            profile::branch(&round, &book(&[Bet::Banker])),
            Branch::Plain
        );
    }

    #[test]
    fn a_winning_pair_with_a_match_is_boosted() {
        // Player 8 from 9♠ 9♥, a pair, over Banker 0; the book holds only the Player Pair.
        let mut round = coup(Winner::Player, &[c(9, 1)]);
        round.hand.player = vec![c(9, 0), c(9, 1)];
        assert_eq!(
            profile::branch(&round, &book(&[Bet::PlayerPair])),
            Branch::Boosted
        );
        // The tie's Banker holds 3♦ 3♣, a pair: a multiplied Banker Pair wins, but the coup
        // ties and no Tie stake is multiplied, so the tie's rhythm holds (Q101's order).
        let tie = coup(Winner::Tie, &[c(3, 3)]);
        assert_eq!(
            profile::branch(&tie, &book(&[Bet::BankerPair])),
            Branch::Tie
        );
    }

    #[test]
    fn a_tie_is_a_tie_unless_a_tie_stake_is_multiplied() {
        let matched = coup(Winner::Tie, &[c(6, 0)]);
        let plain = coup(Winner::Tie, &[NOWHERE]);
        assert_eq!(
            profile::branch(&matched, &book(&[Bet::Player, Bet::Banker])),
            Branch::Tie
        );
        assert_eq!(profile::branch(&plain, &book(&[Bet::Tie])), Branch::Tie);
        assert_eq!(
            profile::branch(&matched, &book(&[Bet::Tie])),
            Branch::Boosted
        );
    }

    /// Seed 1's third coup (the planner's `losing_hand_unbacked_pair`): Player K♣ K♠ 3♣ loses to
    /// Banker 6♠ 10♠ with K♠ marked ×8. The losing hand's only match raises its winning Player
    /// Pair, so nothing tarnishes (grill Q-H6): unbacked it is plain, backed it is boosted.
    #[test]
    fn a_losing_hand_match_that_raises_a_winning_pair_is_not_a_losing_match() {
        use craps_terminal::boosted_baccarat::rules::Table;
        use craps_terminal::golden_wealth_baccarat::rules::RULES;
        let mut table = Table::new(1, &RULES);
        let round = (0..3).map(|_| table.next_round()).last();
        let Some(round) = round else { unreachable!() };
        assert_eq!(round.hand.player[..2], [c(13, 3), c(13, 0)]);
        assert_eq!(round.hand.winner, Winner::Banker);
        assert_eq!(
            profile::branch(&round, &book(&[Bet::Player, Bet::Banker])),
            Branch::Plain
        );
        assert_eq!(
            profile::branch(&round, &book(&[Bet::Player, Bet::PlayerPair])),
            Branch::Boosted
        );
        // Constructed: Banker K♦ K♣ (a pair, 0) loses to Player 9; K♦ marked; nothing backed but
        // the losing main.
        let mut pair = coup(Winner::Player, &[c(13, 2)]);
        pair.hand.banker = vec![c(13, 2), c(13, 3)];
        assert_eq!(profile::branch(&pair, &book(&[Bet::Banker])), Branch::Plain);
    }

    /// The same coup with its losing third card 3♣ also marked: that match raises no winning
    /// target and tarnishes, so the coup is a losing match (grill Q-H6).
    #[test]
    fn a_losing_hand_match_that_raises_no_winning_target_is_a_losing_match() {
        use craps_terminal::boosted_baccarat::rules::Table;
        use craps_terminal::golden_wealth_baccarat::rules::RULES;
        let mut table = Table::new(1, &RULES);
        let round = (0..3).map(|_| table.next_round()).last();
        let Some(mut round) = round else {
            unreachable!()
        };
        assert_eq!(round.hand.player[2], c(3, 3));
        round.lightning[0].card = c(3, 3);
        assert_eq!(
            profile::branch(&round, &book(&[Bet::Player, Bet::Banker])),
            Branch::LosingMatch
        );
    }
}
