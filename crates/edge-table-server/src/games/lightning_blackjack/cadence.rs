//! Leyden Twenty-One's cadence (LJ-07; spec "Timing"; grill log Q156–Q167, F6, F22; ADR 0003).
//!
//! The Normal rate is the reference's, code-derived: every duration is a literal of the shipped
//! bundle as `games/lightning-blackjack/validation/cadence-bands.json` froze it (profile
//! `normal`, device `desktop`, n = 0), never observed. EDGE adds two things of its own, labelled
//! as such: the charge (six jars 90 ms apart, each filling over 450 ms, before the first card)
//! and the order of the discharge (after the payout hold, before the collection, F6). The
//! collection's random 0–500 ms start is replaced by its 250 ms median (Q166), so every stamp is
//! deterministic and a replay reproduces the journal's `reveal_at`.
//!
//! Turbo (LJ-09; grill log Q156) is the reference's own Fast profile, which its client code
//! implements though the reference table does not enable it (bands `playback_rates.in_code`):
//! every duration halved, the two `skipped at Fast` waits skipped (never served), the peek
//! message 1000 ms and the discharge 750 ms, with EDGE's charge halved beside it (45 ms apart,
//! 225 ms each). A hand keeps the rate it was committed at through every decision stage: seam
//! request R4 (a rate from the next anchored stage) was not adopted, so a change applies from
//! the next hand (Q167's fallback).
//!
//! The table is presentation, never a rule: no command is refused for pace. Each stage is timed
//! from its anchor (`committed.at` for the deal, `decided.at` after a decision) by a [`Clock`]
//! that the round's steps advance; a card's stamp is its landing.
use super::geometry::{self, Point};
use crate::protocol::Rate;
use craps_terminal::economy::run_pricing::UnavailableReason;
use serde_json::{json, Value};

/// The bands file the Normal rate reproduces.
pub const SOURCE: &str = "games/lightning-blackjack/validation/cadence-bands.json";

/// One Playback Rate's durations, ms. Field names follow the bands file's rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cadence {
    /// The Playback Rate this cadence is: a hand's committed rate, published in its game state.
    pub rate: Rate,
    /// The bands file's profile this rate reproduces (`normal`, `fast`).
    pub profile: &'static str,
    /// Where the served table says its durations come from.
    pub source: &'static str,
    /// The bands' rows this rate skips entirely: never served as beats, held as no time.
    pub skipped: &'static [&'static str],
    /// EDGE's charge: each jar starts this long after the one before…
    pub charge_stagger_ms: u64,
    /// …and fills over this long.
    pub charge_fill_ms: u64,
    /// A card's nudge out of the shoe before its flight.
    pub shoe_nudge_ms: u64,
    /// A card's speed from the shoe to its slot, metres per second.
    pub card_speed: f64,
    /// A dealer card's flight is this many times a player card's over the same distance.
    pub dealer_factor: f64,
    pub camera_betting_to_seat: u64,
    pub dealer_peek_message: u64,
    pub split_lift_and_place: u64,
    pub wait_after_last_decision: u64,
    pub camera_seat_to_dealer: u64,
    pub hole_card_reveal: u64,
    pub wait_after_hole_before_draws: u64,
    pub camera_dealer_to_payout: u64,
    pub hold_after_chip_payouts: u64,
    /// The discharge (the reference's `lightning_strike` budget).
    pub lightning_strike: u64,
    pub wait_before_collect: u64,
    /// The collection: 350 ms per card after the 250 ms median start, the 400 ms stack flip,
    /// the 600 ms move to the tray and the 500 ms dispose.
    pub collect_cards: u64,
    pub wait_after_collect: u64,
    pub camera_payout_to_betting: u64,
}

/// The reference's Normal profile on desktop, with EDGE's charge.
pub const NORMAL: Cadence = Cadence {
    rate: Rate::Normal,
    profile: "normal",
    source: SOURCE,
    skipped: &[],
    charge_stagger_ms: 90,
    charge_fill_ms: 450,
    shoe_nudge_ms: 50,
    card_speed: 2.5,
    dealer_factor: 1.2,
    camera_betting_to_seat: 1000,
    dealer_peek_message: 2000,
    split_lift_and_place: 190,
    wait_after_last_decision: 1000,
    camera_seat_to_dealer: 1000,
    hole_card_reveal: 350,
    wait_after_hole_before_draws: 500,
    camera_dealer_to_payout: 1250,
    hold_after_chip_payouts: 700,
    lightning_strike: 1500,
    wait_before_collect: 1000,
    collect_cards: 350 + 250 + 400 + 600 + 500,
    wait_after_collect: 500,
    camera_payout_to_betting: 1250,
};

/// The reference's Fast profile on desktop (Turbo), with EDGE's charge halved: every Normal
/// duration halved (the card flight's nudge and its distance term, so twice the speed), the two
/// waits the reference skips at Fast skipped, the peek message 1000 ms, the payout hold the
/// bundle's 60 ms literal and the discharge 750 ms (the bands' `fast` rows).
pub const TURBO: Cadence = Cadence {
    rate: Rate::Turbo,
    profile: "fast",
    source: "reference Fast profile (in code, not offered by the reference table)",
    skipped: &["wait_after_last_decision", "wait_after_hole_before_draws"],
    charge_stagger_ms: 45,
    charge_fill_ms: 225,
    shoe_nudge_ms: 25,
    card_speed: 5.0,
    dealer_factor: 1.2,
    camera_betting_to_seat: 500,
    dealer_peek_message: 1000,
    split_lift_and_place: 95,
    wait_after_last_decision: 0,
    camera_seat_to_dealer: 500,
    hole_card_reveal: 175,
    wait_after_hole_before_draws: 0,
    camera_dealer_to_payout: 625,
    hold_after_chip_payouts: 60,
    lightning_strike: 750,
    wait_before_collect: 500,
    collect_cards: (350 + 250 + 400 + 600 + 500) / 2,
    wait_after_collect: 250,
    camera_payout_to_betting: 625,
};

/// The cadence a hand committed at Playback Rate `rate` plays. The table has Normal and Turbo
/// only ([`has`]); any other rate never reaches a hand, and plays Normal.
#[must_use]
pub const fn of(rate: Rate) -> Cadence {
    match rate {
        Rate::Turbo => TURBO,
        Rate::Normal | Rate::Ultra => NORMAL,
    }
}

/// Whether the table has Playback Rate `rate`: Normal and Turbo, never Ultra (no Runs).
#[must_use]
pub const fn has(rate: Rate) -> bool {
    matches!(rate, Rate::Normal | Rate::Turbo)
}

/// Where a card lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// The `index`th card of the player's hand `hand` (0 or 1), `split` once the hand is split.
    Hand {
        hand: usize,
        index: usize,
        split: bool,
    },
    /// The `index`th dealer card (0 up, 1 hole, then the draws).
    Dealer { index: usize },
}

impl Slot {
    fn point(self) -> Point {
        let table = geometry::artifact();
        match self {
            Self::Hand {
                hand,
                index,
                split: true,
            } => table.split[hand.min(1)].card(index),
            Self::Hand { index, .. } => table.hand.card(index),
            Self::Dealer { index: 0 } => table.dealer.up,
            Self::Dealer { index: 1 } => table.dealer.hole,
            Self::Dealer { index } => table.dealer.draw.card(index - 2),
        }
    }
}

impl Cadence {
    /// The charge, from the offer's publication to the last jar full.
    #[must_use]
    pub const fn charge_ms(&self) -> u64 {
        5 * self.charge_stagger_ms + self.charge_fill_ms
    }

    /// A card's flight from the shoe's mouth to `slot`: the nudge plus distance / speed, a
    /// dealer card's distance term 1.2 times longer (the bands file's formula), rounded to ms.
    #[must_use]
    pub fn flight_ms(&self, slot: Slot) -> u64 {
        let metres = geometry::distance(geometry::artifact().shoe_mouth, slot.point());
        let factor = match slot {
            Slot::Dealer { .. } => self.dealer_factor,
            Slot::Hand { .. } => 1.0,
        };
        let travel = (factor * metres / self.card_speed * 1000.0).round();
        // A table's distances are under two metres: the cast cannot truncate.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a table's distances are under two metres"
        )]
        let travel = travel as u64;
        self.shoe_nudge_ms + travel
    }

    /// From the last decision's landing to the hole card turned face up.
    #[must_use]
    pub const fn last_decision_to_hole_revealed(&self) -> u64 {
        self.wait_after_last_decision + self.camera_seat_to_dealer + self.hole_card_reveal
    }

    /// From the dealer's last card to bets open: `paid` adds the payout hold, `discharged`
    /// the discharge.
    #[must_use]
    pub const fn dealer_done_to_bets_open(&self, paid: bool, discharged: bool) -> u64 {
        self.camera_dealer_to_payout
            + if paid {
                self.hold_after_chip_payouts
            } else {
                0
            }
            + if discharged { self.lightning_strike } else { 0 }
            + self.collection_to_bets_open()
    }

    /// From the payout hold's end (or the discharge's) to bets open.
    #[must_use]
    pub const fn collection_to_bets_open(&self) -> u64 {
        self.wait_before_collect
            + self.collect_cards
            + self.wait_after_collect
            + self.camera_payout_to_betting
    }
}

/// A stage's clock: ms from its anchor, advanced by the stage's beats in order.
#[derive(Debug)]
pub struct Clock {
    cadence: Cadence,
    now: u64,
}

impl Clock {
    #[must_use]
    pub const fn new(cadence: Cadence) -> Self {
        Self { cadence, now: 0 }
    }

    #[must_use]
    pub const fn now(&self) -> u64 {
        self.now
    }

    #[must_use]
    pub const fn cadence(&self) -> &Cadence {
        &self.cadence
    }

    /// Waits `ms`; the time after.
    pub fn hold(&mut self, ms: u64) -> u64 {
        self.now += ms;
        self.now
    }

    /// A card flies to `slot` after the previous one landed; its landing.
    pub fn land(&mut self, slot: Slot) -> u64 {
        let flight = self.cadence.flight_ms(slot);
        self.hold(flight)
    }
}

fn row(name: &str, ms: u64, kind: &str) -> Value {
    json!({"ms": ms, "kind": kind, "row": name})
}

fn flights(cadence: &Cadence, slot: impl Fn(usize) -> Slot, count: usize) -> Value {
    (0..count)
        .map(|index| cadence.flight_ms(slot(index)))
        .collect()
}

/// The most cards a hand of this table can hold (eleven small cards make 21).
const MOST_CARDS: usize = 11;

/// One rate's served table, ms.
fn rate(cadence: &Cadence) -> Value {
    let c = cadence;
    let mut composites = json!({
        "last_decision_to_hole_revealed": c.last_decision_to_hole_revealed(),
        "last_dealer_card_to_bets_open_loss": c.dealer_done_to_bets_open(false, false),
        "last_dealer_card_to_bets_open_win": c.dealer_done_to_bets_open(true, false),
        "last_dealer_card_to_bets_open_win_strike": c.dealer_done_to_bets_open(true, true),
        "stand_no_draw_round_tail_loss":
            c.last_decision_to_hole_revealed() + c.dealer_done_to_bets_open(false, false),
    });
    composites["note"] =
        json!("deterministic sums of the beats below (the collection's start fixed at its median)");
    let mut served = json!({
        "source": c.source,
        "profile": c.profile,
        "device": "desktop",
        "n": 0,
        "basis": "code-derived, not observed",
        "units": "milliseconds",
        "anchors": "each stage from its anchor (committed.at for the deal, decided.at after a \
                    decision); a card's reveal_at is its landing; a turned card's is the start of \
                    its turn",
        "charge": {
            "stagger_ms": c.charge_stagger_ms,
            "fill_ms": c.charge_fill_ms,
            "total_ms": c.charge_ms(),
            "source": "EDGE: the reference's plaque rise was not recovered (grill log Q160)",
        },
        "flights": {
            "nudge_ms": c.shoe_nudge_ms,
            "speed_m_per_s": c.card_speed,
            "dealer_factor": c.dealer_factor,
            "geometry": geometry::FILE,
            "hand": flights(c, |index| Slot::Hand { hand: 0, index, split: false }, MOST_CARDS),
            "split": [
                flights(c, |index| Slot::Hand { hand: 0, index, split: true }, MOST_CARDS),
                flights(c, |index| Slot::Hand { hand: 1, index, split: true }, MOST_CARDS),
            ],
            "dealer": flights(c, |index| Slot::Dealer { index }, MOST_CARDS),
        },
        "beats": {
            "commit_camera_to_dealing": row("commit_camera_to_dealing", 0, "camera"),
            "camera_betting_to_seat": row("camera_betting_to_seat", c.camera_betting_to_seat, "camera"),
            "dealer_peek_message": row("dealer_peek_message", c.dealer_peek_message, "dom"),
            "split_lift_and_place": row("split_lift_and_place", c.split_lift_and_place, "scene"),
            "wait_after_last_decision": row("wait_after_last_decision", c.wait_after_last_decision, "dom"),
            "camera_seat_to_dealer": row("camera_seat_to_dealer", c.camera_seat_to_dealer, "camera"),
            "hole_card_reveal": row("hole_card_reveal", c.hole_card_reveal, "scene"),
            "wait_after_hole_before_draws": row("wait_after_hole_before_draws", c.wait_after_hole_before_draws, "dom"),
            "camera_dealer_to_payout": row("camera_dealer_to_payout", c.camera_dealer_to_payout, "camera"),
            "hold_after_chip_payouts": row("hold_after_chip_payouts", c.hold_after_chip_payouts, "dom"),
            "lightning_strike": {
                "ms": c.lightning_strike, "kind": "scene", "row": "lightning_strike",
                "edge": "the discharge, from the winning jar to the keeper: after the payout \
                         hold and before the collection (EDGE's order, an adaptation of the \
                         reference's inferred collect-then-strike, F6)",
            },
            "wait_before_collect": row("wait_before_collect", c.wait_before_collect, "dom"),
            "collect_cards": {
                "ms": c.collect_cards, "kind": "scene", "row": "collect_cards",
                "edge": "the random start (0-500 ms at Normal) replaced by its median (Q166); the \
                         browser may jitter its own animation by 100 ms either way (F22)",
            },
            "wait_after_collect": row("wait_after_collect", c.wait_after_collect, "dom"),
            "camera_payout_to_betting": row("camera_payout_to_betting", c.camera_payout_to_betting, "camera"),
        },
        "settlement": {
            "anchor": "the dealer's last card landed (the hole card's turn when the dealer draws nothing)",
            "result": c.camera_dealer_to_payout,
            "payout_hold": c.hold_after_chip_payouts,
            "discharge": c.lightning_strike,
            "collect": c.wait_before_collect,
            "collected": c.wait_before_collect + c.collect_cards,
            "bets_open": c.collection_to_bets_open(),
            "note": "result from the anchor; then the payout hold after a payout (wins and pushes), \
                     the discharge when a charge is earned (the earned state stamped at its end), \
                     and from there the collection's start, its end (the between-hands state's \
                     stamp) and bets open",
        },
        "composites": composites,
    });
    // A skipped wait is no beat of this rate: it is named, never served (LJ-09).
    if let Some(beats) = served["beats"].as_object_mut() {
        for name in c.skipped {
            beats.remove(*name);
        }
    }
    if c.source != SOURCE {
        served["bands"] = json!(SOURCE);
    }
    if !c.skipped.is_empty() {
        served["skipped"] = json!(c.skipped);
    }
    served
}

/// `TableInfo.cadence`: Normal and Turbo on the local ledger, Ultra never (the economy's
/// reason), plus the fields the table rides beside its roster.
#[must_use]
pub fn table(fee_rate: &Value, model_id: &str) -> Value {
    json!({
        "source": SOURCE,
        "rates": {
            "normal": {"local": rate(&NORMAL)},
            "turbo": {"local": rate(&TURBO)},
            "ultra": {"unavailable": UnavailableReason::DecisionOrContract.message()},
        },
        "fee_rate": fee_rate,
        "model_id": model_id,
    })
}
