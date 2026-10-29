//! Touchstone's Turbo (GW-09; spec "Timing per the REA bands": Turbo, Ultra; grill Q87, Q138,
//! Q139, Q141, F19, F22). With no reference rate, Turbo is EDGE's design: each beat lies within
//! ±100 ms of Q138's composed table, a coup runs about 5.4 to 8.0 s, and the binding assertions
//! are order: assay cards before faces, Player before Banker, thirds after, tarnish before credit.
use edge_table_server::games::golden_wealth_baccarat::cadence::{self, Branch, Schedule};
use edge_table_server::protocol::Rate;

/// EDGE's band around each designed beat (F19).
const BAND: u64 = 100;

fn turbo(cards: usize, branch: Branch) -> Schedule {
    cadence::schedule_at(Rate::Turbo, cards, branch)
        .unwrap_or_else(|| unreachable!("Turbo has a schedule"))
}

fn near(got: u64, designed: u64, what: &str) {
    assert!(
        got.abs_diff(designed) <= BAND,
        "{what}: {got} ms, designed {designed} ms ± {BAND}"
    );
}

/// Q138's credit after the result, by branch.
const fn credit_after(branch: Branch) -> u64 {
    match branch {
        Branch::Plain => 1_000,
        Branch::LosingMatch => 1_700,
        Branch::Tie => 1_650,
        Branch::Boosted => 2_400,
    }
}

#[test]
fn every_turbo_beat_lies_within_edges_band_of_the_composed_table() {
    for cards in 4..=6 {
        for branch in Branch::ALL {
            let s = turbo(cards, branch);
            let what = |beat: &str| format!("{cards} cards, {}: {beat}", branch.band());
            near(s.hud_out.end(), 400, &what("bets close"));
            near(s.touchstone_wake, 400, &what("stone wakes"));
            near(
                s.assay[0] - s.touchstone_wake,
                300,
                &what("wakes over 0.3 s"),
            );
            near(s.assay[0], 700, &what("first assay card"));
            near(s.assay[4], 1_100, &what("fifth assay card"));
            near(s.camera_to_deal.at, 1_500, &what("camera leaves"));
            near(s.camera_to_deal.duration, 800, &what("camera flight"));
            for (k, at) in s.slides.iter().enumerate() {
                near(*at, 1_600 + 250 * k as u64, &what("landing"));
            }
            let designed = [2_700, 2_700, 3_200, 3_200, 3_800, 4_400];
            assert_eq!(s.faces.len(), cards, "{}", what("one face per card"));
            for (face, at) in s.faces.iter().zip(designed) {
                near(*face, at, &what("face"));
            }
            let last = designed[cards - 1];
            near(s.result, last + 300, &what("result"));
            near(s.tarnish.duration, 300, &what("tarnish"));
            near(s.credit - s.result, credit_after(branch), &what("credit"));
            near(
                s.bets_open - s.credit,
                850,
                &what("bets open after the credit"),
            );
            if branch == Branch::Boosted {
                near(s.count_up.duration, 1_200, &what("count-up"));
            }
        }
    }
}

#[test]
fn a_turbo_coup_runs_about_five_point_four_to_eight_seconds() {
    near(
        turbo(4, Branch::Plain).bets_open,
        5_400,
        "four cards, plain",
    );
    near(
        turbo(6, Branch::Boosted).bets_open,
        8_000,
        "six cards, boosted",
    );
    for cards in 4..=6 {
        for branch in Branch::ALL {
            let open = turbo(cards, branch).bets_open;
            assert!(
                (5_300..=8_100).contains(&open),
                "{cards} cards, {}: {open} ms",
                branch.band()
            );
        }
    }
}

#[test]
fn turbo_keeps_every_beat_in_the_binding_order() {
    for cards in 4..=6 {
        for branch in Branch::ALL {
            let s = turbo(cards, branch);
            let what = format!("{cards} cards, {}", branch.band());
            // Bets close, then the stone, then five assay cards in turn.
            assert!(s.hud_out.end() <= s.touchstone_wake, "{what}");
            assert!(s.touchstone_wake < s.assay[0], "{what}");
            assert!(s.assay.windows(2).all(|p| p[0] < p[1]), "{what}: assay");
            // Assay cards before faces.
            assert!(s.assay[4] < s.slides[0], "{what}: assay before landings");
            assert!(s.slides[3] < s.faces[0], "{what}: landings before faces");
            // Player before Banker; thirds after.
            assert!(s.faces[1] < s.faces[2], "{what}: Player before Banker");
            assert!(
                s.faces[0] <= s.faces[1] && s.faces[2] <= s.faces[3],
                "{what}"
            );
            for third in &s.faces[4..] {
                assert!(*third > s.faces[3], "{what}: thirds after");
            }
            assert!(s.faces.windows(2).all(|p| p[0] <= p[1]), "{what}");
            // The result after the last face; tarnish after it and before the credit.
            assert!(s.result > s.faces[cards - 1], "{what}");
            assert!(s.tarnish.at >= s.result, "{what}: tarnish after the result");
            assert!(s.tarnish.end() < s.credit, "{what}: tarnish before credit");
            assert_eq!(s.count_up.end(), s.credit, "{what}: count-up lands");
            assert!(s.count_up.at >= s.result, "{what}");
            // After the credit: the stone clears, the camera returns, the gather, bets open.
            assert!(s.credit < s.touchstone_clear, "{what}");
            assert!(s.touchstone_clear < s.gather, "{what}");
            assert!(s.camera_return.end() < s.bets_open, "{what}");
            assert!(s.gather < s.rebet && s.rebet < s.bets_open, "{what}");
            assert!(s.bets_open < s.hud_in.at, "{what}");
        }
    }
}

#[test]
fn ultra_has_no_schedule_and_normal_is_unchanged() {
    for cards in 4..=6 {
        for branch in Branch::ALL {
            assert!(cadence::schedule_at(Rate::Ultra, cards, branch).is_none());
            assert_eq!(
                cadence::schedule_at(Rate::Normal, cards, branch),
                Some(cadence::schedule(cards, branch))
            );
        }
    }
}

#[test]
fn the_served_turbo_table_names_edges_design_and_its_bands() {
    let t = cadence::table();
    let turbo = &t["rates"]["turbo"];
    assert_eq!(turbo["source"], "EDGE design, no reference rate");
    assert_eq!(turbo["band_ms"], 100);
    let local = &turbo["local"];
    assert_eq!(local["assay"]["first"].as_f64(), Some(0.7));
    assert_eq!(local["assay"]["interval"].as_f64(), Some(0.1));
    assert_eq!(local["camera_to_deal"]["at"].as_f64(), Some(1.5));
    assert_eq!(local["faces"]["banker_1"].as_f64(), Some(3.2));
    let after = &local["after_result"];
    for (band, credit) in [
        ("plain_win", 1.0),
        ("losing_match", 1.7),
        ("tie", 1.65),
        ("boosted_win", 2.4),
    ] {
        assert_eq!(after[band]["credit"].as_f64(), Some(credit), "{band}");
        let open = after[band]["bets_open"].as_f64().unwrap_or(0.0);
        assert!((open - credit - 0.85).abs() < 1e-9, "{band}: {open}");
    }
    assert!(t["rates"]["ultra"].is_null(), "no Ultra at a shared shoe");
    assert_eq!(
        t["unavailable"]["ultra"],
        "Runs unavailable · rounds share a shoe"
    );
}

#[test]
fn the_profile_has_normal_and_turbo_and_refuses_ultra_with_the_runs_reason() {
    use edge_table_server::games::golden_wealth_baccarat::profile::PROFILE;
    assert!(PROFILE.has_rate(Rate::Normal));
    assert!(PROFILE.has_rate(Rate::Turbo));
    assert!(!PROFILE.has_rate(Rate::Ultra));
    assert_eq!(PROFILE.rate_refusal(Rate::Turbo), None);
    assert_eq!(
        PROFILE.rate_refusal(Rate::Ultra),
        Some("Runs unavailable · rounds share a shoe")
    );
}

mod rate_changes_nothing_but_time {
    //! Q87: a Playback Rate changes when a coup is revealed, never its quote, outcome,
    //! settlements or credit. Two seats on one seed play the same random books, one at Normal and
    //! one at Turbo, through GW-01's book and settle path; everything but the schedule is equal.
    use edge_table_server::game::GameCommand;
    use edge_table_server::games::golden_wealth_baccarat::{
        boosted::book::Book,
        cadence::{self, Coup},
        profile::PROFILE,
    };
    use edge_table_server::protocol::Rate;
    use rand::{rngs::StdRng, Rng, SeedableRng};

    const TARGETS: [&str; 5] = ["player", "banker", "tie", "player_pair", "banker_pair"];
    const SPENDABLE: i64 = 5_000_000;

    /// A random book of one to six placements, any chip, any target; refusals are part of it.
    fn commands(rng: &mut StdRng) -> Vec<GameCommand> {
        let chips = PROFILE.rules.chips;
        (0..rng.random_range(1..=6))
            .flat_map(|_| {
                [
                    GameCommand::SelectChip {
                        value: chips[rng.random_range(0..chips.len())],
                    },
                    GameCommand::Place {
                        target: TARGETS[rng.random_range(0..TARGETS.len())].into(),
                        chips: rng.random_range(1..=3),
                    },
                ]
            })
            .collect()
    }

    /// One seat's coup at `rate`: the book's edits, then the coup, then the ledger's credit.
    fn play(
        seat: &mut Book,
        spendable: &mut i64,
        rate: Rate,
        edits: &[GameCommand],
    ) -> (Vec<bool>, Option<Coup>, i64) {
        let accepted = edits.iter().map(|c| seat.command(c).is_ok()).collect();
        let coup = cadence::coup(seat, rate).ok();
        if let Some(c) = &coup {
            *spendable += c.gross - c.total_bet - c.fees;
            seat.observe_spendable(*spendable);
        }
        (accepted, coup, seat.balance())
    }

    #[test]
    fn identical_quotes_outcomes_settlements_and_credits_at_normal_and_turbo() {
        let mut coups = 0;
        let mut branches = std::collections::BTreeSet::new();
        for seed in 0..40_u64 {
            let mut rng = StdRng::seed_from_u64(seed);
            let shoe = rng.random::<u64>();
            let (mut normal, mut turbo) = (
                Book::new(shoe, PROFILE.rules, SPENDABLE),
                Book::new(shoe, PROFILE.rules, SPENDABLE),
            );
            let (mut at_normal, mut at_turbo) = (SPENDABLE, SPENDABLE);
            for round in 0..12 {
                let edits = commands(&mut rng);
                let (a, n, nb) = play(&mut normal, &mut at_normal, Rate::Normal, &edits);
                let (b, t, tb) = play(&mut turbo, &mut at_turbo, Rate::Turbo, &edits);
                let what = format!("seed {seed}, coup {round}");
                assert_eq!(a, b, "{what}: the same edits accepted");
                assert_eq!(nb, tb, "{what}: the same credited balance");
                assert_eq!(n.is_some(), t.is_some(), "{what}: both commit or neither");
                let (Some(n), Some(t)) = (n, t) else {
                    continue; // every placement refused: an empty book commits nothing
                };
                assert_eq!(n.book, t.book, "{what}: book");
                assert_eq!(
                    (n.total_bet, n.fees),
                    (t.total_bet, t.fees),
                    "{what}: quote"
                );
                assert_eq!(n.round, t.round, "{what}: outcome");
                assert_eq!(n.settlements, t.settlements, "{what}: settlements");
                assert_eq!(n.gross, t.gross, "{what}: credit");
                assert_eq!(n.branch, t.branch, "{what}: branch");
                assert_eq!(n.schedule.faces.len(), t.schedule.faces.len(), "{what}");
                // Only time moves: Turbo's coup is shorter, its beats the same in kind.
                assert!(t.schedule.bets_open < n.schedule.bets_open, "{what}");
                branches.insert(n.branch.band());
                coups += 1;
            }
        }
        assert!(coups > 400, "only {coups} coups committed");
        assert_eq!(branches.len(), 4, "every branch played: {branches:?}");
    }

    /// The profile stamps a drawn coup's steps at the rate the commit captured (the table-drawn
    /// play's beats, GW-09): at Turbo, Turbo's laid schedule for that coup; at Normal, Normal's.
    #[test]
    fn the_profile_stamps_a_drawn_coup_at_the_rate_it_is_given() {
        use edge_table_server::games::golden_wealth_baccarat::boosted::roster;
        let mut stamped = 0;
        for seed in 0..20_u64 {
            let mut rng = StdRng::seed_from_u64(seed);
            for rate in [Rate::Normal, Rate::Turbo] {
                let mut seat = Book::new(seed, PROFILE.rules, SPENDABLE);
                let edits = commands(&mut rng);
                let mut spendable = SPENDABLE;
                let (_, Some(coup), _) = play(&mut seat, &mut spendable, rate, &edits) else {
                    continue;
                };
                let stakes = coup
                    .book
                    .iter()
                    .filter_map(|(id, stake)| roster::bet(id).map(|bet| (bet, *stake)))
                    .collect();
                let at = (PROFILE.beats)(rate, &coup.round, &stakes);
                let what = format!("seed {seed} at {rate:?}");
                assert_eq!(at.charged, coup.schedule.assay[0], "{what}: assay");
                assert_eq!(at.slides, coup.schedule.slides, "{what}: slides");
                assert_eq!(at.faces, coup.schedule.faces, "{what}: faces");
                assert_eq!(at.result, coup.schedule.result, "{what}: result");
                stamped += 1;
            }
        }
        assert!(stamped > 20, "only {stamped} coups stamped");
        // Turbo's first assay card is EDGE's 0.7 s (Q138), Normal's is not.
        let turbo = cadence::schedule_at(Rate::Turbo, 4, cadence::Branch::Plain);
        assert_eq!(turbo.map(|s| s.assay[0]), Some(700));
    }

    #[test]
    fn ultra_plays_no_coup_and_leaves_the_book() {
        let mut seat = Book::new(3, PROFILE.rules, SPENDABLE);
        let place = GameCommand::Place {
            target: "player".into(),
            chips: 1,
        };
        assert!(seat.command(&place).is_ok());
        let before = (seat.public_book(), seat.balance(), seat.closed());
        let Err(refusal) = cadence::coup(&mut seat, Rate::Ultra) else {
            unreachable!("Ultra refused")
        };
        assert_eq!(refusal.rule, "rate_unavailable");
        assert_eq!(refusal.reason, "Runs unavailable · rounds share a shoe");
        assert_eq!(before, (seat.public_book(), seat.balance(), seat.closed()));
    }
}
