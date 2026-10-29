//! LJ-07, the Normal cadence at the Table Server's seam (spec "Timing"; grill log Q156–Q167,
//! F6, F22; ADR 0003; tech-lead review T2).
//!
//! The expectations come from outside the module: the bands file the REA froze
//! (`games/lightning-blackjack/validation/cadence-bands.json`, profile `normal`), the geometry
//! artifact (`artifacts/lightning-blackjack-geometry.json`) with the bands file's flight formula
//! (50 ms + distance / 2.5 m/s, a dealer card's distance term 1.2×), and the spec's EDGE charge
//! (six jars 90 ms apart, each filling over 450 ms). The test asserts
//!
//! 1. every served code-literal Normal beat inside its row's [min − tolerance, max + tolerance];
//! 2. every served card flight equal to the formula and at least 50 ms;
//! 3. the served composites against the bands' composite rows ± 300 ms (the loss and
//!    last-decision-to-hole chains inside, the two win chains at or above min − 300);
//! 4. the journal's `reveal_at` stamps of real hands (a plain loss, a win with its discharge, a
//!    push, insurance, a split, a double, a dealer natural at the opening) chained exactly as
//!    the spec's beats say, from each stage's anchor; each measured composite is printed for
//!    the evidence (`--nocapture`).
mod lightning_blackjack_support;

use craps_terminal::blackjack::rules::{Phase, Table};
use craps_terminal::lightning_blackjack::rules::Lightning;
use edge_table_server::server::{Command, TableServer};
use lightning_blackjack_support::{
    deal, decide, events, ok, pair, place, seed_where, twin, twin_deal, twin_results, twin_stand,
    GAME,
};
use serde_json::{json, Value};

const BANDS: &str =
    include_str!("../../../games/lightning-blackjack/validation/cadence-bands.json");
const GEOMETRY: &str = include_str!("../artifacts/lightning-blackjack-geometry.json");

/// One Playback Rate as the bands file and the spec give it: the bands' profile, the served
/// rate's name, EDGE's charge (grill log Q160) and the flight formula's terms.
#[derive(Clone, Copy, Debug)]
struct Profile {
    /// The bands file's profile (`normal`, `fast`).
    bands: &'static str,
    /// The served rate (`normal`, `turbo`).
    rate: edge_table_server::protocol::Rate,
    /// EDGE's charge: six jars `stagger` ms apart, each filling over `fill` ms.
    stagger: i64,
    fill: i64,
    /// The flight formula: `nudge` ms + distance / `speed` m/s (a dealer card's distance term
    /// 1.2×).
    nudge: f64,
    speed: f64,
}

/// Normal: the bands' `normal` profile, the charge 90 ms apart over 450 ms each.
const NORMAL: Profile = Profile {
    bands: "normal",
    rate: edge_table_server::protocol::Rate::Normal,
    stagger: 90,
    fill: 450,
    nudge: 50.0,
    speed: 2.5,
};

/// Turbo (LJ-09): the bands' `fast` profile (every duration halved, the card flight's nudge
/// 25 ms and its distance term halved), EDGE's charge 45 ms apart over 225 ms each.
const TURBO: Profile = Profile {
    bands: "fast",
    rate: edge_table_server::protocol::Rate::Turbo,
    stagger: 45,
    fill: 225,
    nudge: 25.0,
    speed: 5.0,
};

impl Profile {
    const fn charge_ms(self) -> i64 {
        5 * self.stagger + self.fill
    }

    /// The collection's served duration: its row's median (the random start fixed at its
    /// median, Q166).
    fn collect_ms(self) -> i64 {
        #[expect(clippy::cast_possible_truncation, reason = "whole milliseconds")]
        let ms = number(&row(self, "collect_cards")["median_ms"]) as i64;
        ms
    }
}

fn bands() -> Value {
    serde_json::from_str(BANDS).unwrap_or_else(|e| unreachable!("bands: {e}"))
}

fn number(v: &Value) -> f64 {
    v.as_f64()
        .unwrap_or_else(|| unreachable!("not a number: {v}"))
}

fn row(p: Profile, name: &str) -> Value {
    let row = bands()["profiles"][p.bands]["phases"][name].clone();
    assert!(row.is_object(), "no {} row {name}", p.bands);
    row
}

/// One served flight list's slot for each card index.
type SlotOf = Box<dyn Fn(usize) -> Slot>;

/// Prints a measured value into the test's output (the evidence log keeps it).
fn note(line: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// A row's literal (min = median = max for a code-literal row), ms.
fn literal(p: Profile, name: &str) -> i64 {
    let row = row(p, name);
    assert_eq!(row["min_ms"], row["max_ms"], "{name} is a literal");
    // A literal of the bundle is a whole number of ms.
    #[expect(clippy::cast_possible_truncation, reason = "whole milliseconds")]
    let ms = number(&row["min_ms"]) as i64;
    ms
}

fn tolerance(kind: &str) -> f64 {
    number(&bands()["tolerance_ms"][kind])
}

/// The served table of `p` on the local ledger.
fn served(p: Profile) -> Value {
    let mut pair = pair([0x07; 32]);
    let reply = ok(&mut pair.human, Command::OpenTable { game: GAME.into() });
    let cadence = reply["state"]["table"]["cadence"].clone();
    assert_eq!(
        cadence["source"],
        "games/lightning-blackjack/validation/cadence-bands.json"
    );
    cadence["rates"][p.rate.name()]["local"].clone()
}

#[test]
fn the_served_normal_table_names_its_source_and_says_it_is_code_derived() {
    let normal = served(NORMAL);
    assert_eq!(
        normal["source"],
        "games/lightning-blackjack/validation/cadence-bands.json"
    );
    assert_eq!(normal["profile"], "normal");
    assert_eq!(normal["device"], "desktop");
    assert_eq!(normal["n"], 0);
    assert_eq!(normal["basis"], "code-derived, not observed");
    assert!(normal["charge"]["source"]
        .as_str()
        .is_some_and(|s| s.starts_with("EDGE")));
    assert!(normal["beats"]["lightning_strike"]["edge"]
        .as_str()
        .is_some_and(|s| s.contains("F6")));
}

#[test]
fn every_served_code_literal_normal_beat_lies_in_its_band() {
    let normal = served(NORMAL);
    let beats = normal["beats"].as_object().cloned().unwrap_or_default();
    assert!(
        beats.len() >= 14,
        "the code-literal beats are served: {beats:?}"
    );
    for (name, beat) in beats {
        let band = row(NORMAL, &name);
        let kind = band["kind"].as_str().unwrap_or_default().to_owned();
        let tol = tolerance(&kind);
        let lo = number(&band["min_ms"]) - tol;
        let hi = band["max_ms"]
            .as_f64()
            .map_or(f64::INFINITY, |max| max + tol);
        let ms = number(&beat["ms"]);
        assert!(ms >= lo && ms <= hi, "{name}: {ms} ms outside [{lo}, {hi}]");
        note(&format!(
            "beat {name}: served {ms} ms, band [{lo}, {hi}] ({kind})"
        ));
    }
    // The ticket's named beats (camera 1000/1000/1250/1250, hole 350, holds 1000/500/700/1000,
    // discharge 1500, peek 2000) are among them.
    for name in [
        "camera_betting_to_seat",
        "camera_seat_to_dealer",
        "camera_dealer_to_payout",
        "camera_payout_to_betting",
        "hole_card_reveal",
        "wait_after_last_decision",
        "wait_after_hole_before_draws",
        "hold_after_chip_payouts",
        "wait_before_collect",
        "lightning_strike",
        "dealer_peek_message",
    ] {
        assert_eq!(normal["beats"][name]["ms"], literal(NORMAL, name), "{name}");
    }
    assert_eq!(normal["charge"]["stagger_ms"], 90);
    assert_eq!(normal["charge"]["fill_ms"], 450);
    assert_eq!(normal["charge"]["total_ms"], NORMAL.charge_ms());
}

/// Where a card lands, from the geometry artifact.
#[derive(Clone, Copy, Debug)]
enum Slot {
    Hand {
        hand: usize,
        index: usize,
        split: bool,
    },
    Dealer {
        index: usize,
    },
}

fn point(v: &Value) -> [f64; 3] {
    [number(&v[0]), number(&v[1]), number(&v[2])]
}

fn fan(fan: &Value, index: usize) -> [f64; 3] {
    let (first, step) = (point(&fan["first"]), point(&fan["step"]));
    let k = f64::from(u32::try_from(index).unwrap_or(u32::MAX));
    [
        first[0] + k * step[0],
        first[1] + k * step[1],
        first[2] + k * step[2],
    ]
}

/// The bands file's flight formula over the artifact's distance, ms.
fn flight(p: Profile, slot: Slot) -> i64 {
    let g: Value = serde_json::from_str(GEOMETRY).unwrap_or_else(|e| unreachable!("{e}"));
    let to = match slot {
        Slot::Hand {
            index,
            split: false,
            ..
        } => fan(&g["hand"], index),
        Slot::Hand {
            hand,
            index,
            split: true,
        } => fan(&g["split"][hand], index),
        Slot::Dealer { index: 0 } => point(&g["dealer"]["up"]),
        Slot::Dealer { index: 1 } => point(&g["dealer"]["hole"]),
        Slot::Dealer { index } => fan(&g["dealer"]["draw"], index - 2),
    };
    let from = point(&g["shoe_mouth"]);
    let metres =
        ((to[0] - from[0]).powi(2) + (to[1] - from[1]).powi(2) + (to[2] - from[2]).powi(2)).sqrt();
    let factor = if matches!(slot, Slot::Dealer { .. }) {
        1.2
    } else {
        1.0
    };
    #[expect(clippy::cast_possible_truncation, reason = "whole milliseconds")]
    let ms = (p.nudge + (factor * metres / p.speed * 1000.0).round()) as i64;
    ms
}

#[test]
fn every_served_card_flight_equals_the_geometry_formula_and_is_at_least_50_ms() {
    let flights = served(NORMAL)["flights"].clone();
    let lists: [(&Value, SlotOf); 4] = [
        (
            &flights["hand"],
            Box::new(|index| Slot::Hand {
                hand: 0,
                index,
                split: false,
            }),
        ),
        (
            &flights["split"][0],
            Box::new(|index| Slot::Hand {
                hand: 0,
                index,
                split: true,
            }),
        ),
        (
            &flights["split"][1],
            Box::new(|index| Slot::Hand {
                hand: 1,
                index,
                split: true,
            }),
        ),
        (&flights["dealer"], Box::new(|index| Slot::Dealer { index })),
    ];
    for (list, slot) in lists {
        let list = list.as_array().cloned().unwrap_or_default();
        assert!(list.len() >= 10, "a flight for every slot: {list:?}");
        for (index, ms) in list.iter().enumerate() {
            assert_eq!(
                ms.as_i64(),
                Some(flight(NORMAL, slot(index))),
                "{:?}",
                slot(index)
            );
            assert!(flight(NORMAL, slot(index)) >= 50);
        }
    }
    let row = row(NORMAL, "card_flight_player");
    assert_eq!(row["min_ms"].as_i64(), Some(50), "the bands' lower bound");
}

fn within_composite(p: Profile, name: &str, value: i64) {
    let band = row(p, name);
    let tol = tolerance("composite");
    let lo = number(&band["min_ms"]) - tol;
    #[expect(clippy::cast_precision_loss, reason = "milliseconds well inside f64")]
    let v = value as f64;
    assert!(v >= lo, "{name}: {value} below {lo}");
    if let Some(max) = band["max_ms"].as_f64() {
        assert!(v <= max + tol, "{name}: {value} above {}", max + tol);
    }
    note(&format!(
        "composite {name}: {value} ms (row {}–{}, ± {tol})",
        band["min_ms"], band["max_ms"]
    ));
}

#[test]
fn the_served_composite_chains_lie_in_their_rows() {
    let composites = served(NORMAL)["composites"].clone();
    for name in [
        "last_decision_to_hole_revealed",
        "last_dealer_card_to_bets_open_loss",
        "last_dealer_card_to_bets_open_win",
        "last_dealer_card_to_bets_open_win_strike",
        "stand_no_draw_round_tail_loss",
    ] {
        within_composite(NORMAL, name, composites[name].as_i64().unwrap_or(-1));
    }
}

// ---- The journal's stamps -------------------------------------------------------------

/// One hand's stamps, checked stage by stage against the spec's chain; what it measured.
#[derive(Default, Debug)]
struct Chain {
    split: bool,
    /// The dealer's last card to bets open, by the served settlement offsets (ms), and whether
    /// the hand paid and discharged.
    tail: Option<(i64, bool, bool)>,
    /// The last decision's landing to the hole card turned face up.
    to_hole: Option<i64>,
}

fn anchor(reply: &Value) -> i64 {
    let committed = events(reply, "committed");
    let decided = events(reply, "decided");
    committed
        .first()
        .or_else(|| decided.first())
        .and_then(|e| e["at"].as_i64())
        .unwrap_or_else(|| unreachable!("a stage has an anchor: {reply}"))
}

fn offset(event: &Value, at: i64) -> i64 {
    event["reveal_at"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("stamped: {event}"))
        - at
}

fn slot(chain: &Chain, event: &Value) -> Slot {
    let index = usize::try_from(event["index"].as_u64().unwrap_or(0)).unwrap_or(0);
    match event["spot"].as_str() {
        Some("dealer") => Slot::Dealer { index },
        Some("hand-1/2") => Slot::Hand {
            hand: 1,
            index,
            split: true,
        },
        _ => Slot::Hand {
            hand: 0,
            index,
            split: chain.split,
        },
    }
}

/// Checks one stage's stamps; `peeked` when the stage answers insurance.
#[expect(
    clippy::too_many_lines,
    reason = "one stage's chain read in its served order"
)]
fn check_stage(p: Profile, chain: &mut Chain, reply: &Value, peeked: bool) {
    let at = anchor(reply);
    let all = reply["events"].as_array().cloned().unwrap_or_default();
    let stamped: Vec<&Value> = all.iter().filter(|e| e["reveal_at"].is_i64()).collect();
    let deal = !events(reply, "committed").is_empty();
    let mut now = 0;
    if deal {
        let offer = stamped
            .iter()
            .find(|e| e["kind"] == "game_state" && e["state"]["offer"].is_array())
            .unwrap_or_else(|| unreachable!("the offer: {reply}"));
        assert_eq!(offset(offer, at), 0, "the offer at the anchor (ADR 0003)");
        now = p.charge_ms();
    }
    if !events(reply, "dealt").is_empty()
        && events(reply, "dealt")
            .iter()
            .any(|e| e["spot"] == "hand-1/2")
    {
        chain.split = true;
    }
    let mut cards = events(reply, "dealt")
        .into_iter()
        .filter(|e| e["spot"] != "dealer" || deal)
        .peekable();
    // The player's cards (and the opening's four), serially from the charge's end.
    let mut first_split = chain.split
        && events(reply, "dealt")
            .iter()
            .any(|e| e["spot"] == "hand-1/2" && e["index"] == 0);
    for card in cards.by_ref() {
        if first_split && card["spot"] == "hand-1/2" && card["index"] == 0 {
            now += literal(p, "split_lift_and_place");
            first_split = false;
        } else {
            now += flight(p, slot(chain, card));
        }
        assert_eq!(offset(card, at), now, "{card} lands after the one before");
    }
    let mut in_hand: Vec<&&Value> = stamped
        .iter()
        .filter(|e| {
            e["kind"] == "game_state"
                && e["state"]["hands"].is_array()
                && e["state"]["earned"].is_null()
        })
        .collect();
    if peeked {
        // The peek's result at the start of the check line (LJ-33), then the line's hold.
        let start = in_hand.first().map(|e| offset(e, at));
        assert_eq!(
            start,
            Some(now),
            "the peek's result opens the check line ({reply})"
        );
        in_hand.remove(0);
        now += literal(p, "dealer_peek_message");
    }
    let Some(opening) = in_hand.first() else {
        return;
    };
    assert_eq!(
        offset(opening, at),
        now,
        "the stage's state after its last card ({reply})"
    );
    let Some(turned) = events(reply, "turned").into_iter().next() else {
        return;
    };
    // The dealer's turn: the hold and the camera (the peek's check line stands for the hold),
    // the hole card's turn, the 500 ms hold before any draw, each draw serially.
    let last = now;
    now += if peeked {
        0
    } else {
        literal(p, "wait_after_last_decision")
    } + literal(p, "camera_seat_to_dealer");
    assert_eq!(
        offset(turned, at),
        now,
        "the hole card turns after the hold and the camera"
    );
    now += literal(p, "hole_card_reveal");
    if !peeked {
        chain.to_hole = Some(now - last);
    }
    let draws: Vec<&Value> = events(reply, "dealt")
        .into_iter()
        .filter(|e| e["spot"] == "dealer" && !deal)
        .collect();
    let draws = if deal {
        events(reply, "dealt")
            .into_iter()
            .filter(|e| e["spot"] == "dealer" && e["index"].as_u64() > Some(1))
            .collect()
    } else {
        draws
    };
    if !draws.is_empty() {
        now += literal(p, "wait_after_hole_before_draws");
    }
    for draw in draws {
        now += flight(p, slot(chain, draw));
        assert_eq!(
            offset(draw, at),
            now,
            "{draw}: a dealer draw lands after the one before"
        );
    }
    let done = now;
    // The dealer's completion: the last in-hand state before the Result.
    let result_at = all.iter().position(|e| e["kind"] == "outcome_determined");
    let completed = in_hand
        .iter()
        .rev()
        .find(|e| all.iter().position(|x| std::ptr::eq(x, ***e)) < result_at)
        .unwrap_or_else(|| unreachable!());
    assert_eq!(
        offset(completed, at),
        done,
        "the dealer's completion state at its last card"
    );
    let outcome = events(reply, "outcome_determined")[0];
    now += literal(p, "camera_dealer_to_payout");
    assert_eq!(
        offset(outcome, at),
        now,
        "the Result after the camera to the payout pose"
    );
    let gross = events(reply, "settled")[0]["gross"].as_i64().unwrap_or(0);
    let paid = gross > 0;
    if paid {
        now += literal(p, "hold_after_chip_payouts");
    }
    let earned = stamped
        .iter()
        .find(|e| e["kind"] == "game_state" && !e["state"]["earned"].is_null());
    if let Some(earned) = earned {
        now += literal(p, "lightning_strike");
        assert_eq!(
            offset(earned, at),
            now,
            "the earned charge at the discharge's end (ADR 0003)"
        );
        // After `settled`, before `credited` (settle before motion).
        let index = |kind: &str| all.iter().position(|e| e["kind"] == kind);
        let mine = all.iter().position(|e| std::ptr::eq(e, *earned));
        assert!(index("settled") < mine && mine < index("credited"));
    }
    let between = stamped.last().unwrap_or_else(|| unreachable!());
    assert!(
        between["state"]["betting"].is_object(),
        "the between-hands state is last: {between}"
    );
    now += literal(p, "wait_before_collect") + p.collect_ms();
    assert_eq!(
        offset(between, at),
        now,
        "the between-hands state when the cards are collected"
    );
    now += literal(p, "wait_after_collect") + literal(p, "camera_payout_to_betting");
    chain.tail = Some((now - done, paid, earned.is_some()));
}

/// The scenario a seed's first hand plays, from the twin (the rule crate's own table).
fn hand(predicate: impl Fn(&mut Table, &Lightning) -> bool) -> [u8; 32] {
    seed_where(0x77, |seed| {
        let (mut table, mut lightning) = twin(seed);
        twin_deal(&mut table, &mut lightning, 100);
        predicate(&mut table, &lightning)
    })
}

/// Plays a Main of 1.00 on `seed`, choosing each decision with `choose` from the offers' actions;
/// checks every stage and returns the chain.
fn play(seed: [u8; 32], choose: impl Fn(&[String]) -> &'static str) -> Chain {
    play_at(NORMAL, seed, choose)
}

/// [`play`] at Playback Rate `p`, chosen before the hand is dealt.
fn play_at(p: Profile, seed: [u8; 32], choose: impl Fn(&[String]) -> &'static str) -> Chain {
    play_recorded(p, seed, choose).0
}

/// A reply as the browser package's fixtures hold it: the tool, its events and its state
/// without the table's description.
fn recorded(tool: &str, reply: &Value) -> Value {
    let mut state = reply["state"].clone();
    if let Some(fields) = state.as_object_mut() {
        fields.remove("table");
    }
    json!({"tool": tool, "events": reply["events"], "state": state})
}

/// [`play`], with the hand's `commit` and `decide` replies as the fixtures record them.
fn play_recorded(
    p: Profile,
    seed: [u8; 32],
    choose: impl Fn(&[String]) -> &'static str,
) -> (Chain, Vec<Value>) {
    let mut pair = pair(seed);
    if p.rate != NORMAL.rate {
        ok(&mut pair.human, Command::SetRate { rate: p.rate });
    }
    place(&mut pair.human, 100, 1);
    play_on(p, &mut pair.human, choose)
}

/// Request IDs, unique across the hands one session plays.
static REQUESTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Deals the Main on the table and plays the hand out on `server`.
fn play_on(
    p: Profile,
    server: &mut TableServer,
    choose: impl Fn(&[String]) -> &'static str,
) -> (Chain, Vec<Value>) {
    let mut reply = deal(server);
    assert!(reply["ok"].is_object(), "{reply}");
    let mut replies = vec![recorded("commit", &reply)];
    let mut chain = Chain::default();
    check_stage(p, &mut chain, &reply, false);
    let mut count = 0;
    while reply["state"]["phase"] == "deciding" {
        count += 1;
        assert!(count < 12, "a bounded hand");
        let actions: Vec<String> = server
            .snapshot()
            .offers
            .iter()
            .filter(|o| o.unavailable.is_none())
            .map(|o| o.action.clone())
            .collect();
        let action = choose(&actions);
        let request = REQUESTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        reply = decide(server, action, &format!("lj07-{request}"));
        replies.push(recorded("decide", &reply));
        check_stage(p, &mut chain, &reply, action.ends_with("insurance"));
    }
    (chain, replies)
}

fn stand(actions: &[String]) -> &'static str {
    if actions.iter().any(|a| a == "no_insurance") {
        "no_insurance"
    } else {
        "stand"
    }
}

fn report(name: &str, chain: &Chain) {
    report_at(NORMAL, name, chain);
}

/// [`report`] against the rows of profile `p`.
fn report_at(p: Profile, name: &str, chain: &Chain) {
    if let Some(to_hole) = chain.to_hole {
        within_composite(p, "last_decision_to_hole_revealed", to_hole);
    }
    let (tail, paid, discharged) = chain.tail.unwrap_or_else(|| unreachable!("{name} settles"));
    let row = match (paid, discharged) {
        (_, true) => "last_dealer_card_to_bets_open_win_strike",
        (true, false) => "last_dealer_card_to_bets_open_win",
        (false, false) => "last_dealer_card_to_bets_open_loss",
    };
    note(&format!(
        "hand {name} ({}): measured {row} = {tail} ms",
        p.bands
    ));
    within_composite(p, row, tail);
}

fn plain(table: &Table) -> bool {
    table.phase == Phase::Player && table.dealer[0].rank != 1
}

#[test]
fn a_plain_losing_hand_is_stamped_on_the_normal_chain() {
    let seed = hand(|t, _| {
        if !plain(t) {
            return false;
        }
        twin_stand(t);
        twin_results(t).iter().all(|r| r.gross == 0) && t.dealer.len() > 2
    });
    report("plain loss with draws", &play(seed, stand));
}

#[test]
fn a_winning_hand_discharges_between_the_payout_hold_and_the_collection() {
    let seed = hand(|t, _| {
        if !plain(t) {
            return false;
        }
        twin_stand(t);
        twin_results(t)
            .iter()
            .any(|r| r.hand.is_some() && r.gross > r.stake)
    });
    let chain = play(seed, stand);
    assert!(matches!(chain.tail, Some((_, true, true))), "{chain:?}");
    report("win with discharge", &chain);
}

#[test]
fn a_push_holds_for_its_payout_and_does_not_discharge() {
    let seed = hand(|t, _| {
        if !plain(t) {
            return false;
        }
        twin_stand(t);
        let r: Vec<_> = twin_results(t)
            .into_iter()
            .filter(|r| r.hand.is_some())
            .collect();
        r.len() == 1 && r[0].gross == r[0].stake
    });
    let chain = play(seed, stand);
    assert!(matches!(chain.tail, Some((_, true, false))), "{chain:?}");
    report("push", &chain);
}

#[test]
fn insurance_holds_the_check_line_before_the_first_decision_or_the_reveal() {
    let seed = hand(|t, _| t.phase == Phase::Insurance && t.dealer[1].rank < 10);
    report("insurance declined", &play(seed, stand));
    let natural = hand(|t, _| t.phase == Phase::Insurance && t.dealer[1].rank >= 10);
    report(
        "insurance, dealer natural",
        &play(natural, |a| {
            if a.iter().any(|x| x == "insurance") {
                "insurance"
            } else {
                "stand"
            }
        }),
    );
}

#[test]
fn a_split_lifts_the_card_then_deals_each_hand_serially() {
    let seed = hand(|t, _| {
        plain(t) && {
            let cards = &t.seats[0].hands[0].cards;
            cards[0].rank.min(10) == cards[1].rank.min(10) && cards[0].rank != 1
        }
    });
    let chain = play(seed, |a| {
        if a.iter().any(|x| x == "split") {
            "split"
        } else {
            stand(a)
        }
    });
    assert!(chain.split);
    report("split", &chain);
}

#[test]
fn a_double_lands_its_card_then_the_dealer_turns() {
    let seed = hand(|t, _| plain(t));
    let chain = play(seed, |a| {
        if a.iter().any(|x| x == "double") {
            "double"
        } else {
            stand(a)
        }
    });
    report("double", &chain);
}

#[test]
fn a_dealer_natural_at_the_opening_settles_in_the_deal_stage() {
    let seed = hand(|t, _| {
        t.phase != Phase::Player
            && t.phase != Phase::Insurance
            && t.dealer[0].rank >= 10
            && t.dealer[1].rank == 1
    });
    report("dealer natural at the opening", &play(seed, stand));
}

// ---- Turbo (LJ-09): the reference's Fast profile ---------------------------------------

/// The bands' rows the Fast profile skips entirely (their beat text says "skipped at Fast").
fn fast_skipped() -> Vec<String> {
    bands()["profiles"]["fast"]["phases"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, row)| {
            row["beat"]
                .as_str()
                .is_some_and(|beat| beat.contains("skipped at Fast"))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

#[test]
fn the_served_turbo_table_is_the_reference_fast_profile_with_edges_charge() {
    let turbo = served(TURBO);
    assert_eq!(
        turbo["source"], "reference Fast profile (in code, not offered by the reference table)",
        "{turbo}"
    );
    assert_eq!(
        turbo["bands"],
        "games/lightning-blackjack/validation/cadence-bands.json"
    );
    assert_eq!(turbo["profile"], "fast");
    assert_eq!(turbo["device"], "desktop");
    assert_eq!(turbo["n"], 0);
    assert_eq!(turbo["basis"], "code-derived, not observed");
    // EDGE's charge at Turbo: 45 ms apart, each filling over 225 ms, served exactly.
    assert!(turbo["charge"]["source"]
        .as_str()
        .is_some_and(|s| s.starts_with("EDGE")));
    assert_eq!(turbo["charge"]["stagger_ms"], 45);
    assert_eq!(turbo["charge"]["fill_ms"], 225);
    assert_eq!(turbo["charge"]["total_ms"], TURBO.charge_ms());
}

#[test]
fn every_served_turbo_beat_lies_in_its_fast_row_and_no_skipped_wait_is_served() {
    let turbo = served(TURBO);
    let skipped = fast_skipped();
    assert_eq!(
        skipped,
        ["wait_after_hole_before_draws", "wait_after_last_decision"],
        "the bands' skipped waits"
    );
    let beats = turbo["beats"].as_object().cloned().unwrap_or_default();
    assert!(
        beats.len() >= 12,
        "the code-literal beats are served: {beats:?}"
    );
    for name in &skipped {
        assert!(!beats.contains_key(name), "{name} is skipped at Fast");
    }
    let mut named: Vec<String> = turbo["skipped"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect();
    named.sort();
    assert_eq!(named, skipped, "named as skipped");
    for (name, beat) in beats {
        let band = row(TURBO, &name);
        let kind = band["kind"].as_str().unwrap_or_default().to_owned();
        let tol = tolerance(&kind);
        let lo = number(&band["min_ms"]) - tol;
        let hi = band["max_ms"]
            .as_f64()
            .map_or(f64::INFINITY, |max| max + tol);
        let ms = number(&beat["ms"]);
        assert!(ms >= lo && ms <= hi, "{name}: {ms} ms outside [{lo}, {hi}]");
        note(&format!(
            "turbo beat {name}: served {ms} ms, fast band [{lo}, {hi}] ({kind})"
        ));
    }
    for name in [
        "camera_betting_to_seat",
        "camera_seat_to_dealer",
        "camera_dealer_to_payout",
        "camera_payout_to_betting",
        "hole_card_reveal",
        "hold_after_chip_payouts",
        "wait_before_collect",
        "lightning_strike",
        "dealer_peek_message",
        "split_lift_and_place",
    ] {
        assert_eq!(turbo["beats"][name]["ms"], literal(TURBO, name), "{name}");
    }
    // The ticket's literals: peek message 1000 ms, discharge 750 ms.
    assert_eq!(turbo["beats"]["dealer_peek_message"]["ms"], 1000);
    assert_eq!(turbo["beats"]["lightning_strike"]["ms"], 750);
}

#[test]
fn every_served_turbo_flight_is_the_halved_formula_and_at_least_25_ms() {
    let flights = served(TURBO)["flights"].clone();
    for (list, slot) in [
        (
            &flights["hand"],
            (|index| Slot::Hand {
                hand: 0,
                index,
                split: false,
            }) as fn(usize) -> Slot,
        ),
        (&flights["split"][0], |index| Slot::Hand {
            hand: 0,
            index,
            split: true,
        }),
        (&flights["split"][1], |index| Slot::Hand {
            hand: 1,
            index,
            split: true,
        }),
        (&flights["dealer"], |index| Slot::Dealer { index }),
    ] {
        let list = list.as_array().cloned().unwrap_or_default();
        assert!(list.len() >= 10, "a flight for every slot: {list:?}");
        for (index, ms) in list.iter().enumerate() {
            assert_eq!(
                ms.as_i64(),
                Some(flight(TURBO, slot(index))),
                "{:?}",
                slot(index)
            );
            #[expect(clippy::cast_possible_truncation, reason = "whole milliseconds")]
            let floor = number(&row(TURBO, "card_flight_player")["min_ms"]) as i64;
            assert!(flight(TURBO, slot(index)) >= floor);
        }
    }
}

#[test]
fn the_served_turbo_composite_chains_lie_in_their_fast_rows() {
    let composites = served(TURBO)["composites"].clone();
    for name in [
        "last_decision_to_hole_revealed",
        "last_dealer_card_to_bets_open_loss",
        "last_dealer_card_to_bets_open_win",
        "last_dealer_card_to_bets_open_win_strike",
        "stand_no_draw_round_tail_loss",
    ] {
        within_composite(TURBO, name, composites[name].as_i64().unwrap_or(-1));
    }
}

fn split_or(a: &[String]) -> &'static str {
    if a.iter().any(|x| x == "split") {
        "split"
    } else {
        stand(a)
    }
}

fn double_or(a: &[String]) -> &'static str {
    if a.iter().any(|x| x == "double") {
        "double"
    } else {
        stand(a)
    }
}

#[test]
fn turbo_hands_are_stamped_on_the_fast_chain() {
    let loss = hand(|t, _| {
        plain(t) && {
            twin_stand(t);
            twin_results(t).iter().all(|r| r.gross == 0) && t.dealer.len() > 2
        }
    });
    report_at(TURBO, "plain loss with draws", &play_at(TURBO, loss, stand));
    let win = hand(|t, _| {
        plain(t) && {
            twin_stand(t);
            twin_results(t)
                .iter()
                .any(|r| r.hand.is_some() && r.gross > r.stake)
        }
    });
    let chain = play_at(TURBO, win, stand);
    assert!(matches!(chain.tail, Some((_, true, true))), "{chain:?}");
    report_at(TURBO, "win with discharge", &chain);
    let insurance = hand(|t, _| t.phase == Phase::Insurance && t.dealer[1].rank < 10);
    // LJ-33: the peek finds the dealer's natural under an ace.
    let insured_natural = hand(|t, _| t.phase == Phase::Insurance && t.dealer[1].rank >= 10);
    report_at(
        TURBO,
        "insurance declined",
        &play_at(TURBO, insurance, stand),
    );
    report_at(
        TURBO,
        "insurance declined over a natural",
        &play_at(TURBO, insured_natural, stand),
    );
    let split = hand(|t, _| {
        plain(t) && {
            let cards = &t.seats[0].hands[0].cards;
            cards[0].rank.min(10) == cards[1].rank.min(10) && cards[0].rank != 1
        }
    });
    let chain = play_at(TURBO, split, split_or);
    assert!(chain.split);
    report_at(TURBO, "split", &chain);
    report_at(
        TURBO,
        "double",
        &play_at(TURBO, hand(|t, _| plain(t)), double_or),
    );
}

/// Seam request R4 was not adopted (S4's `decide` takes no rate and `decided` carries none):
/// a rate chosen mid-hand applies from the next hand (grill log Q167's fallback). The hand
/// keeps the rate its `committed` names through every decision stage.
#[test]
fn a_rate_chosen_mid_hand_applies_from_the_next_hand() {
    let seed = hand(|t, _| {
        plain(t)
            && t.decide(craps_terminal::blackjack::rules::Decision::Hit)
                .is_ok()
            && t.phase == Phase::Player
    });
    let mut pair = pair(seed);
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    assert_eq!(events(&dealt, "committed")[0]["rate"], "normal");
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let mut chain = Chain::default();
    check_stage(NORMAL, &mut chain, &dealt, false);
    let changed = ok(&mut pair.human, Command::SetRate { rate: TURBO.rate });
    assert_eq!(events(&changed, "rate_changed")[0]["rate"], "turbo");
    // The hit's card and the stand's dealer turn keep Normal's beats.
    let hit = decide(&mut pair.human, "hit", "lj09-mid-hit");
    check_stage(NORMAL, &mut chain, &hit, false);
    let mut last = hit;
    for round in 0.. {
        if last["state"]["phase"] != "deciding" {
            break;
        }
        assert!(round < 4, "a bounded hand");
        last = decide(&mut pair.human, "stand", &format!("lj09-mid-stand-{round}"));
        check_stage(NORMAL, &mut chain, &last, false);
    }
    report_at(NORMAL, "mid-hand change, this hand", &chain);
    // The next hand is committed at Turbo and stamped on the fast chain.
    ok(&mut pair.human, Command::Rebet);
    let (next, replies) = play_on(TURBO, &mut pair.human, stand);
    assert_eq!(events(&replies[0], "committed")[0]["rate"], "turbo");
    report_at(TURBO, "mid-hand change, next hand", &next);
}

// ---- The browser package's recorded hands ---------------------------------------------

/// The scenarios the package's planner tests read (`web/src/games/lightning-blackjack/
/// fixtures/hands.json`), each a hand's `commit` and `decide` replies from this server.
#[expect(
    clippy::too_many_lines,
    reason = "one recorded hand per scenario, listed in full"
)]
fn record_hands(p: Profile) -> Value {
    let plain_loss = hand(|t, _| {
        plain(t) && {
            twin_stand(t);
            twin_results(t).iter().all(|r| r.gross == 0) && t.dealer.len() > 2
        }
    });
    let win = hand(|t, _| {
        plain(t) && {
            twin_stand(t);
            twin_results(t)
                .iter()
                .any(|r| r.hand.is_some() && r.gross > r.stake)
        }
    });
    let push = hand(|t, _| {
        plain(t) && {
            twin_stand(t);
            let r: Vec<_> = twin_results(t)
                .into_iter()
                .filter(|r| r.hand.is_some())
                .collect();
            r.len() == 1 && r[0].gross == r[0].stake
        }
    });
    let insurance = hand(|t, _| t.phase == Phase::Insurance && t.dealer[1].rank < 10);
    // LJ-33: the peek finds the dealer's natural under an ace.
    let insured_natural = hand(|t, _| t.phase == Phase::Insurance && t.dealer[1].rank >= 10);
    let split = hand(|t, _| {
        plain(t) && {
            let cards = &t.seats[0].hands[0].cards;
            cards[0].rank.min(10) == cards[1].rank.min(10) && cards[0].rank != 1
        }
    });
    let double = hand(|t, _| plain(t));
    let natural = hand(|t, _| {
        t.phase != Phase::Player
            && t.phase != Phase::Insurance
            && t.dealer[0].rank >= 10
            && t.dealer[1].rank == 1
    });
    let mut hands = serde_json::Map::new();
    hands.insert(
        "plain_loss".into(),
        json!(play_recorded(p, plain_loss, stand).1),
    );
    hands.insert("win".into(), json!(play_recorded(p, win, stand).1));
    hands.insert("push".into(), json!(play_recorded(p, push, stand).1));
    hands.insert(
        "insurance".into(),
        json!(play_recorded(p, insurance, stand).1),
    );
    hands.insert(
        "insured_natural".into(),
        json!(play_recorded(p, insured_natural, stand).1),
    );
    hands.insert(
        "split".into(),
        json!(
            play_recorded(p, split, |a| if a.iter().any(|x| x == "split") {
                "split"
            } else {
                stand(a)
            })
            .1
        ),
    );
    hands.insert(
        "double".into(),
        json!(
            play_recorded(p, double, |a| if a.iter().any(|x| x == "double") {
                "double"
            } else {
                stand(a)
            })
            .1
        ),
    );
    hands.insert(
        "dealer_natural".into(),
        json!(play_recorded(p, natural, stand).1),
    );
    // A covered loss: the first hand that spends a kept charge and loses, standing throughout.
    let mut table = pair(win);
    if p.rate != NORMAL.rate {
        ok(&mut table.human, Command::SetRate { rate: p.rate });
    }
    place(&mut table.human, 100, 1);
    let mut covered_loss = None;
    for _ in 0..60 {
        let (_, replies) = play_on(p, &mut table.human, stand);
        let last = replies.last().cloned().unwrap_or_default();
        let consumed = replies[0]["events"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|e| e["kind"] == "game_state" && e["state"]["consumed"].is_object());
        let gross = events(&last, "settled")
            .first()
            .and_then(|e| e["gross"].as_i64());
        if consumed && gross == Some(0) {
            covered_loss = Some(replies);
            break;
        }
        ok(&mut table.human, Command::Rebet);
    }
    hands.insert(
        "covered_loss".into(),
        json!(covered_loss.unwrap_or_else(|| unreachable!("a covered loss within 60 hands"))),
    );
    let mut opened = pair(win);
    let table =
        ok(&mut opened.human, Command::OpenTable { game: GAME.into() })["state"]["table"].clone();
    json!({
        "$comment": format!("Hands from the real Table Server for the package's planner tests (LJ-07, LJ-09), one per scenario of the ticket, played at Playback Rate {}: each hand's commit and decide replies in order. Recorded by tests/lightning_blackjack_cadence.rs ({}=<path>); never edited by hand.", p.rate.name(), recording(p).1),
        "cadence": table["cadence"],
        "hands": hands,
    })
}

/// Wall-clock stamps differ between recordings; everything else is the served hand.
fn without_clock(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(key, _)| !matches!(key.as_str(), "at" | "reveal_at" | "$comment"))
                .map(|(key, field)| (key.clone(), without_clock(field)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_clock).collect()),
        other => other.clone(),
    }
}

/// The package's fixture of profile `p`'s recorded hands and the variable that rerecords it.
fn recording(p: Profile) -> (&'static str, &'static str) {
    if p.rate == NORMAL.rate {
        ("hands.json", "LJ_RECORD_HANDS")
    } else {
        ("hands-turbo.json", "LJ_RECORD_TURBO_HANDS")
    }
}

#[test]
fn the_packages_recorded_hands_are_what_this_server_serves() {
    recorded_hands_match(NORMAL);
}

#[test]
fn the_packages_recorded_turbo_hands_are_what_this_server_serves() {
    recorded_hands_match(TURBO);
}

fn recorded_hands_match(p: Profile) {
    let recorded = record_hands(p);
    let (file, variable) = recording(p);
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/lightning-blackjack/fixtures")
        .join(file);
    if let Ok(path) = std::env::var(variable) {
        std::fs::write(&path, format!("{recorded}"))
            .unwrap_or_else(|e| unreachable!("record {path}: {e}"));
        return;
    }
    let committed: Value = serde_json::from_slice(&std::fs::read(&fixture).unwrap_or_default())
        .unwrap_or_else(|e| unreachable!("{}: {e}", fixture.display()));
    assert_eq!(
        without_clock(&committed),
        without_clock(&recorded),
        "regenerate with {variable}={}",
        fixture.display()
    );
    // The offsets are part of the record: each stamp less its stage's anchor matches.
    for (name, hand) in recorded["hands"].as_object().cloned().unwrap_or_default() {
        let theirs = &committed["hands"][&name];
        for (index, reply) in hand
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            let offsets = |r: &Value| -> Vec<i64> {
                let at = anchor(r);
                r["events"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| e["reveal_at"].as_i64())
                    .map(|t| t - at)
                    .collect()
            };
            assert_eq!(
                offsets(reply),
                offsets(&theirs[index]),
                "{name} reply {index}"
            );
        }
    }
}
