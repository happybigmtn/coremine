//! Blackjack's Normal cadence on the server (BJ-08; spec "Cadence (server)", grill Q149-Q160):
//! the cadence table `TableInfo.cadence` carries, and the `reveal_at` offsets of each stage,
//! computed from the cards it actually deals (grill Q160).
//!
//! The beats are the reference's code-derived bands
//! (`games/blackjack/validation/rea-20261021/cadence-bands.json`, each band's middle, as the
//! default presentation package's are) and EDGE's own beats the reference does not time
//! (`source: "edge"`). Card flights come from EDGE's table geometry
//! (`artifacts/blackjack-table.json`, BJ-07): a 50 ms shoe nudge, then the distance from the
//! shoe's notch to the card's place in its hand's slot at 2.5 m/s, the dealer's cards 1.2 ×.
//!
//! [`stamp`] walks a stage's finished steps in order with the round plan's clock (BJ-07,
//! `web/src/games/blackjack/plan.ts`): what a step's `reveal_at` marks is the plan's contract.
//! A card's stamp starts its nudge; a `game_state`'s is the last card's landing (its totals
//! show); a `turned`'s and an `outcome`'s is the camera's arrival, after the pauses that
//! prepare it; a new shoe's starts its crossfade. Steps the seam gives no stamp (`stake_added`,
//! `offered`, `settled`, `credited`) still move the clock: the added stake's chip, the camera
//! to the seat or the insurance pose before an offer. A shared fixture
//! (`web/src/games/blackjack/fixtures/server-stages.json`) holds both sides to the same times.
//!
//! Turbo (BJ-11) is the reference's Fast rule ([`TURBO`]); Ultra is never offered. Every stage of
//! a round is stamped at the rate its `committed` event carries: the seam hands the module that
//! rate at the deal (`play_round`) and none at a decision (seam Q96), so a rate chosen mid-hand
//! applies from the next round (grill Q118's fallback). Nothing here decides a card or a payout,
//! and no command waits for or is refused for pace: the stamps are presentation only.
use crate::{protocol::Rate, seat::Step};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::OnceLock;

/// The REA campaign the reference beats come from, and its table.
const BANDS: &str = "games/blackjack/validation/rea-20261021/cadence-bands.json";
/// EDGE's table geometry the flights are measured on.
const GEOMETRY: &str = "crates/edge-table-server/artifacts/blackjack-table.json";

/// How a beat was timed: a constant in the reference's code, a formula over its geometry, or a
/// sum of other beats (each with the campaign's tolerance), or EDGE's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Constant,
    Formula,
    Derived,
    Structure,
    Edge,
}

impl Kind {
    /// The campaign's name of the kind.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Constant => "code-constant",
            Self::Formula => "code-formula+assumed-shoe",
            Self::Derived => "derived-sum",
            Self::Structure => "code-structure",
            Self::Edge => "edge",
        }
    }

    /// The tolerance a test widens the band by (spec: 50, 100 and 250 ms).
    #[must_use]
    pub const fn tolerance_ms(self) -> u64 {
        match self {
            Self::Constant => 50,
            Self::Formula => 100,
            Self::Derived => 250,
            Self::Structure | Self::Edge => 0,
        }
    }
}

/// One beat of the cadence table: its name, EDGE's duration at Normal and at Turbo (`None`:
/// untimed, waits for the player, or a sum of other beats), the reference's band at each
/// (`normal_ms` and `fast_ms`: Turbo is its Fast rule) and how it was timed.
#[derive(Clone, Copy, Debug)]
pub struct Beat {
    pub name: &'static str,
    pub ms: Option<u64>,
    pub band: Option<(u64, u64)>,
    pub turbo_ms: Option<u64>,
    pub turbo_band: Option<(u64, u64)>,
    pub kind: Kind,
}

impl Beat {
    /// The beat's duration at `rate` (Turbo's, else Normal's).
    #[must_use]
    pub const fn ms_at(&self, rate: Rate) -> Option<u64> {
        match rate {
            Rate::Turbo => self.turbo_ms,
            _ => self.ms,
        }
    }

    /// The reference's band at `rate`.
    #[must_use]
    pub const fn band_at(&self, rate: Rate) -> Option<(u64, u64)> {
        match rate {
            Rate::Turbo => self.turbo_band,
            _ => self.band,
        }
    }
}

/// A reference band, ms: [low, high].
type Span = (u64, u64);

/// A reference constant: (Normal, Turbo) and the band at each.
const fn beat(
    name: &'static str,
    (ms, turbo_ms): (u64, u64),
    (band, turbo_band): ((u64, u64), (u64, u64)),
    kind: Kind,
) -> Beat {
    Beat {
        name,
        ms: Some(ms),
        band: Some(band),
        turbo_ms: Some(turbo_ms),
        turbo_band: Some(turbo_band),
        kind,
    }
}

/// A reference constant the code fixes exactly, at Normal and at Turbo.
const fn fixed(name: &'static str, ms: u64, turbo_ms: u64) -> Beat {
    beat(
        name,
        (ms, turbo_ms),
        ((ms, ms), (turbo_ms, turbo_ms)),
        Kind::Constant,
    )
}

const fn edge(name: &'static str, ms: u64, turbo_ms: u64) -> Beat {
    Beat {
        name,
        ms: Some(ms),
        band: None,
        turbo_ms: Some(turbo_ms),
        turbo_band: None,
        kind: Kind::Edge,
    }
}

const fn reference(
    name: &'static str,
    bands: Option<((u64, u64), (u64, u64))>,
    kind: Kind,
) -> Beat {
    let (band, turbo_band) = match bands {
        Some((band, turbo)) => (Some(band), Some(turbo)),
        None => (None, None),
    };
    Beat {
        name,
        ms: None,
        band,
        turbo_ms: None,
        turbo_band,
        kind,
    }
}

pub const SHOE_NUDGE_MS: u64 = 50;
pub const CAMERA_TO_SEAT_MS: u64 = 1_000;
pub const CAMERA_TO_INSURANCE_MS: u64 = 1_250;
pub const CHECK_LINE_MS: u64 = 2_000;
pub const SPLIT_LIFT_MS: u64 = 50;
pub const SPLIT_PLACE_MS: u64 = 140;
pub const SPLIT_SLIDE_MS: u64 = 140;
pub const PRE_REVEAL_PAUSE_MS: u64 = 1_000;
pub const CAMERA_TO_DEALER_MS: u64 = 1_000;
pub const HOLE_TURN_MS: u64 = 350;
pub const POST_TURN_PAUSE_MS: u64 = 500;
pub const CAMERA_TO_PAYOUT_MS: u64 = 1_250;
pub const PAYOUT_STACK_MS: u64 = 480;
pub const CHIP_FROM_RACK_MS: u64 = 600;
pub const POST_PAYOUT_HOLD_MS: u64 = 700;
pub const RESULT_HOLD_MS: u64 = 1_000;
pub const CARDS_GATHER_MS: u64 = 350;
pub const CARDS_GATHER_STAGGER_MS: u64 = 500;
pub const STACK_FLIP_MS: u64 = 400;
pub const STACK_TO_HOLDER_MS: u64 = 600;
pub const POST_COLLECT_WAIT_MS: u64 = 500;
pub const SIDE_MARKERS_MS: u64 = 600;
pub const NEW_SHOE_CROSSFADE_MS: u64 = 400;
pub const HOLE_EDGE_ON_MS: u64 = 120;

/// What the stamps time a stage by at one Playback Rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    pub shoe_nudge: u64,
    pub camera_to_seat: u64,
    pub camera_to_insurance: u64,
    pub check_line: u64,
    pub split_lift: u64,
    pub split_place: u64,
    pub split_slide: u64,
    pub pre_reveal_pause: u64,
    pub camera_to_dealer: u64,
    pub hole_turn: u64,
    pub post_turn_pause: u64,
    pub camera_to_payout: u64,
    pub chip_from_rack: u64,
    pub side_markers: u64,
    pub new_shoe_crossfade: u64,
    /// Whether a player's card and the hole card fly at twice the speed (the dealer's face-up
    /// cards never do: `cadence-bands.json`, offset 213741).
    pub fast_flights: bool,
}

/// Normal: the reference's Normal beats (BJ-08).
pub const NORMAL: Pace = Pace {
    shoe_nudge: SHOE_NUDGE_MS,
    camera_to_seat: CAMERA_TO_SEAT_MS,
    camera_to_insurance: CAMERA_TO_INSURANCE_MS,
    check_line: CHECK_LINE_MS,
    split_lift: SPLIT_LIFT_MS,
    split_place: SPLIT_PLACE_MS,
    split_slide: SPLIT_SLIDE_MS,
    pre_reveal_pause: PRE_REVEAL_PAUSE_MS,
    camera_to_dealer: CAMERA_TO_DEALER_MS,
    hole_turn: HOLE_TURN_MS,
    post_turn_pause: POST_TURN_PAUSE_MS,
    camera_to_payout: CAMERA_TO_PAYOUT_MS,
    chip_from_rack: CHIP_FROM_RACK_MS,
    side_markers: SIDE_MARKERS_MS,
    new_shoe_crossfade: NEW_SHOE_CROSSFADE_MS,
    fast_flights: false,
};

/// Turbo (BJ-11): the reference's Fast rule (REA §1). Camera moves and card and chip tweens
/// halved; the 1000 ms and 500 ms reveal pauses skipped; the shoe nudge unchanged; EDGE's own
/// beats halved.
pub const TURBO: Pace = Pace {
    shoe_nudge: SHOE_NUDGE_MS,
    camera_to_seat: CAMERA_TO_SEAT_MS / 2,
    camera_to_insurance: CAMERA_TO_INSURANCE_MS / 2,
    check_line: CHECK_LINE_MS / 2,
    split_lift: SPLIT_LIFT_MS / 2,
    split_place: SPLIT_PLACE_MS / 2,
    split_slide: SPLIT_SLIDE_MS / 2,
    pre_reveal_pause: 0,
    camera_to_dealer: CAMERA_TO_DEALER_MS / 2,
    hole_turn: HOLE_TURN_MS / 2,
    post_turn_pause: 0,
    camera_to_payout: CAMERA_TO_PAYOUT_MS / 2,
    chip_from_rack: CHIP_FROM_RACK_MS / 2,
    side_markers: SIDE_MARKERS_MS / 2,
    new_shoe_crossfade: NEW_SHOE_CROSSFADE_MS / 2,
    fast_flights: true,
};

/// The pace of `rate`: Turbo's, else Normal's (Ultra is never offered at this table).
#[must_use]
pub const fn pace(rate: Rate) -> &'static Pace {
    match rate {
        Rate::Turbo => &TURBO,
        _ => &NORMAL,
    }
}

/// The table's beats in round order, flights excepted (see [`flight_beats`]). The reference's
/// `even_money_chip_hold` is not one: EDGE offers no even money (grill Q29-Q30).
pub const BEATS: [Beat; 32] = [
    fixed("camera_betting_to_dealing", 0, 0),
    fixed("shoe_nudge_per_card", NORMAL.shoe_nudge, TURBO.shoe_nudge),
    reference(
        "opening_deal_total_centre_seat_only",
        Some(((1_142, 1_494), (761, 985))),
        Kind::Derived,
    ),
    reference(
        "opening_deal_total_five_seats",
        Some(((3_756, 4_748), (2_269, 2_813))),
        Kind::Derived,
    ),
    edge("side_bet_markers", NORMAL.side_markers, TURBO.side_markers),
    fixed(
        "camera_to_seat",
        NORMAL.camera_to_seat,
        TURBO.camera_to_seat,
    ),
    fixed(
        "camera_seat_to_insurance",
        NORMAL.camera_to_insurance,
        TURBO.camera_to_insurance,
    ),
    fixed(
        "dealer_peek_message_hold",
        NORMAL.check_line,
        TURBO.check_line,
    ),
    reference("decision_window", None, Kind::Structure),
    fixed("split_lift_card", NORMAL.split_lift, TURBO.split_lift),
    fixed("split_place_card", NORMAL.split_place, TURBO.split_place),
    fixed("split_hand_slide", NORMAL.split_slide, TURBO.split_slide),
    fixed(
        "pre_reveal_pause",
        NORMAL.pre_reveal_pause,
        TURBO.pre_reveal_pause,
    ),
    fixed(
        "camera_to_dealer",
        NORMAL.camera_to_dealer,
        TURBO.camera_to_dealer,
    ),
    fixed("hole_card_flip", NORMAL.hole_turn, TURBO.hole_turn),
    edge("hole_edge_on_hold", HOLE_EDGE_ON_MS, HOLE_EDGE_ON_MS / 2),
    fixed(
        "post_flip_pause",
        NORMAL.post_turn_pause,
        TURBO.post_turn_pause,
    ),
    fixed(
        "camera_dealer_to_payout",
        NORMAL.camera_to_payout,
        TURBO.camera_to_payout,
    ),
    fixed("payout_stack_to_hand", PAYOUT_STACK_MS, PAYOUT_STACK_MS / 2),
    fixed(
        "chip_from_rack",
        NORMAL.chip_from_rack,
        TURBO.chip_from_rack,
    ),
    // Fast pays every stack at once and holds 60 ms.
    fixed("post_payout_hold", POST_PAYOUT_HOLD_MS, 60),
    fixed("result_hold", RESULT_HOLD_MS, RESULT_HOLD_MS),
    beat(
        "cards_gather",
        (CARDS_GATHER_MS, CARDS_GATHER_MS / 2),
        ((350, 850), (175, 675)),
        Kind::Constant,
    ),
    // The reference's random delay is not speed-scaled.
    edge(
        "cards_gather_stagger",
        CARDS_GATHER_STAGGER_MS,
        CARDS_GATHER_STAGGER_MS,
    ),
    fixed("stack_flip", STACK_FLIP_MS, STACK_FLIP_MS / 2),
    fixed(
        "stack_to_holder",
        STACK_TO_HOLDER_MS,
        STACK_TO_HOLDER_MS / 2,
    ),
    fixed(
        "post_collect_wait",
        POST_COLLECT_WAIT_MS,
        POST_COLLECT_WAIT_MS,
    ),
    fixed("camera_payout_to_betting", 0, 0),
    reference("betting_window", None, Kind::Structure),
    edge(
        "new_shoe_crossfade",
        NORMAL.new_shoe_crossfade,
        TURBO.new_shoe_crossfade,
    ),
    edge("halo_fade", 250, 250),
    edge("reduced_crossfade", 150, 150),
];

/// The flight beats on EDGE's geometry, with the reference's bands at each rate: each spot's
/// first card (`card_flight_seat0` is spot 1), the dealer's up card and hole card, and a
/// dealer's draw (its nudge included, as the reference's `dealer_draw_each` is).
#[must_use]
pub fn flight_beats() -> Vec<Beat> {
    const SEATS: [(&str, Span, Span); 5] = [
        ("card_flight_seat0", (134, 214), (67, 107)),
        ("card_flight_seat1", (211, 291), (106, 146)),
        ("card_flight_seat2", (292, 372), (146, 186)),
        ("card_flight_seat3", (359, 439), (179, 219)),
        ("card_flight_seat4", (403, 483), (202, 242)),
    ];
    let g = geometry();
    let formula = |name, place, dealer, fast: bool, bands| {
        beat(
            name,
            (
                flight_ms(place, dealer, &NORMAL),
                flight_ms(place, dealer, if fast { &TURBO } else { &NORMAL }),
            ),
            bands,
            Kind::Formula,
        )
    };
    let mut beats: Vec<Beat> = SEATS
        .iter()
        .zip(1..)
        .map(|(&(name, band, turbo), spot)| {
            let place = hand_layout(&hand_slot(spot, 0, 1), 1, false)[0];
            formula(name, place, false, true, (band, turbo))
        })
        .collect();
    let up = dealer_layout(1, false)[0];
    let hole = dealer_layout(2, true)[1];
    let draw = dealer_layout(3, false)[2];
    // The dealer's face-up cards keep their pace; the hole card flies at the Fast rule's.
    beats.push(formula(
        "card_flight_dealer_up",
        up,
        true,
        false,
        ((179, 275), (179, 275)),
    ));
    beats.push(formula(
        "card_flight_dealer_hole",
        hole,
        true,
        true,
        ((179, 275), (90, 138)),
    ));
    let each = g.flight.nudge_ms + flight_ms(draw, true, &NORMAL);
    beats.push(beat(
        "dealer_draw_each",
        (each, each),
        ((229, 325), (229, 325)),
        Kind::Formula,
    ));
    beats
}

fn beat_json(beat: &Beat, rate: Rate) -> Value {
    json!({
        "beat": beat.name,
        "ms": beat.ms_at(rate),
        "band": beat.band_at(rate).map(|(lo, hi)| [lo, hi]),
        "kind": beat.kind.name(),
        "tolerance_ms": beat.kind.tolerance_ms(),
        "source": if beat.kind == Kind::Edge { "edge" } else { "reference" },
    })
}

/// The cadence table `TableInfo.cadence` carries on `backend`: Normal's beats and Turbo's (the
/// reference's Fast rule); Ultra is never offered.
#[must_use]
pub fn table(backend: &str) -> Value {
    let g = geometry();
    let flights = flight_beats();
    let beats = |rate: Rate| -> Vec<Value> {
        BEATS
            .iter()
            .chain(flights.iter())
            .map(|beat| beat_json(beat, rate))
            .collect()
    };
    json!({
        "units": "ms",
        "source": {
            "campaign": "games-blackjack-rea 2026-10-21/22 (derived from client code, no live capture)",
            "table": BANDS,
            "geometry": GEOMETRY,
            "tolerance_ms": {"code-constant": 50, "code-formula": 100, "derived-sum": 250},
            "edge": "beats the reference does not time are EDGE's own (source: edge)",
            "turbo": "the reference's Fast rule (fast_ms): camera moves and card and chip tweens \
                      halved, the reveal pauses skipped, payouts together with a 60 ms hold; the \
                      result hold, the collect wait, the shoe nudge and the dealer's face-up \
                      flights unchanged",
        },
        "anchors": "each stage's reveal_at from its anchor (committed.at for the deal, \
                    decided.at for an answer or a decision): a card's starts its shoe nudge, a \
                    game_state's is its last card's landing, a turned's or outcome's is the \
                    camera's arrival, a new shoe's starts its crossfade; every stage of a round \
                    at the rate its committed event carries",
        "flight": {
            "speed_m_s": g.flight.speed_m_s,
            "dealer_factor": g.flight.dealer_factor,
            "nudge_ms": g.flight.nudge_ms,
        },
        "rates": {
            "normal": { backend: { "beats": beats(Rate::Normal) } },
            "turbo": { backend: { "beats": beats(Rate::Turbo) } },
        },
    })
}

// ---------------------------------------------------------------------------------------------
// The geometry: the artifact the default presentation package reads too, and the plan's card
// places (`web/src/games/blackjack/board.ts`: `handSlot`, `handLayout`, `dealerLayout`).

type Vec3 = [f64; 3];

#[derive(Deserialize)]
struct Geometry {
    felt_y: f64,
    card: CardSize,
    fan: Fans,
    spots: Vec<Spot>,
    dealer: Dealer,
    shoe: Shoe,
    flight: Flight,
}

#[derive(Deserialize)]
struct CardSize {
    width: f64,
    length: f64,
    layer_m: f64,
}

#[derive(Deserialize)]
struct Fans {
    player: Fan,
    dealer: Fan,
}

#[derive(Deserialize)]
struct Fan {
    dx: f64,
    dz: f64,
    standard_cards: u32,
}

#[derive(Deserialize)]
struct Spot {
    yaw_deg: f64,
    hand_band: Band,
}

#[derive(Deserialize)]
struct Band {
    centre: Vec3,
    width: f64,
    depth: f64,
}

#[derive(Deserialize)]
struct Row {
    width: f64,
}

#[derive(Deserialize)]
struct Dealer {
    first_card: Vec3,
    row: Row,
    hole_tuck: f64,
}

#[derive(Deserialize)]
struct Shoe {
    notch: Vec3,
}

#[derive(Deserialize)]
struct Flight {
    speed_m_s: f64,
    dealer_factor: f64,
    nudge_ms: u64,
}

/// How high a card lies above the felt: the default package's `choreography.cardLie`
/// (`presentation/half-moon.ts`); the shared fixture holds the two equal.
const CARD_LIE_M: f64 = 0.001;

fn geometry() -> &'static Geometry {
    static GEOMETRY: OnceLock<Geometry> = OnceLock::new();
    GEOMETRY.get_or_init(|| {
        serde_json::from_str(include_str!("../../../artifacts/blackjack-table.json"))
            .unwrap_or_else(|error| unreachable!("blackjack-table.json is the geometry: {error}"))
    })
}

/// A hand's slot: its centre, width, depth and turn.
struct Slot {
    centre: Vec3,
    width: f64,
    depth: f64,
    yaw_deg: f64,
}

/// The point `x` to the right of and `z` toward the dealer from `origin`, turned `yaw_deg`.
fn local(origin: Vec3, yaw_deg: f64, x: f64, z: f64, y: f64) -> Vec3 {
    let rad = yaw_deg * std::f64::consts::PI / 180.0;
    let right = [rad.cos(), -rad.sin()];
    let deep = [-rad.sin(), -rad.cos()];
    [
        origin[0] + x * right[0] + z * deep[0],
        y,
        origin[2] + x * right[1] + z * deep[1],
    ]
}

/// A small count as a float.
fn real(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn lie(layer: f64) -> f64 {
    let g = geometry();
    g.felt_y + CARD_LIE_M + layer * g.card.layer_m
}

/// The slot of the `index`-th of `count` hands at `spot` (1-5): the spot's hand band cut into
/// `count` equal slots.
fn hand_slot(spot: usize, index: usize, count: usize) -> Slot {
    let g = geometry();
    let Some(s) = spot.checked_sub(1).and_then(|at| g.spots.get(at)) else {
        return Slot {
            centre: g.dealer.first_card,
            width: g.card.width,
            depth: g.card.length,
            yaw_deg: 0.0,
        };
    };
    let band = &s.hand_band;
    let width = band.width / real(count.max(1));
    let offset = -band.width / 2.0 + (real(index) + 0.5) * width;
    Slot {
        centre: local(band.centre, s.yaw_deg, offset, 0.0, band.centre[1]),
        width,
        depth: band.depth,
        yaw_deg: s.yaw_deg,
    }
}

/// `n` cards' places in `slot` by the fan rule; a doubled hand's third card lies across it.
fn hand_layout(slot: &Slot, n: usize, doubled: bool) -> Vec<Vec3> {
    let g = geometry();
    let (cw, cl) = (g.card.width, g.card.length);
    let fan = &g.fan.player;
    let x0 = -(f64::from(fan.standard_cards - 1) * fan.dx).min(slot.width - cw) / 2.0;
    let z0 = -slot.depth / 2.0 + cl / 2.0;
    let steps = real(n.saturating_sub(1).max(1));
    let dx = fan.dx.min((slot.width / 2.0 - cw / 2.0 - x0) / steps);
    let dz = fan.dz.min((slot.depth - cl) / steps);
    (0..n)
        .map(|i| {
            let at = real(i);
            let turned = doubled && i == 2;
            let x = if turned { 0.0 } else { x0 + at * dx };
            let z = if turned {
                (z0 + at * dz).min(slot.depth / 2.0 - cw / 2.0)
            } else {
                z0 + at * dz
            };
            local(slot.centre, slot.yaw_deg, x, z, lie(at))
        })
        .collect()
}

/// The dealer's `n` cards; with `hole_down`, the second lies tucked under the up card.
fn dealer_layout(n: usize, hole_down: bool) -> Vec<Vec3> {
    let g = geometry();
    let cw = g.card.width;
    let width = g.dealer.row.width;
    let centre = local(
        g.dealer.first_card,
        0.0,
        width / 2.0 - cw / 2.0,
        0.0,
        g.dealer.first_card[1],
    );
    let x0 = -width / 2.0 + cw / 2.0;
    let dx = g
        .fan
        .dealer
        .dx
        .min((width - cw) / real(n.saturating_sub(1).max(1)));
    (0..n)
        .map(|i| {
            let tucked = hole_down && i == 1;
            let x = if tucked {
                x0 + g.dealer.hole_tuck * cw
            } else {
                x0 + real(i) * dx
            };
            let layer = if tucked { -1.0 } else { real(i) };
            local(centre, 0.0, x, 0.0, lie(layer))
        })
        .collect()
}

/// A card's flight from the shoe's notch to `landing` at `pace`, ms: distance / speed, the
/// dealer's 1.2 ×, halved when the pace flies fast (a caller passes Normal's pace for the
/// dealer's face-up cards), rounded as the plan rounds it.
fn flight_ms(landing: Vec3, dealer: bool, pace: &Pace) -> u64 {
    let g = geometry();
    let [x, y, z] = g.shoe.notch;
    let distance = (landing[0] - x).hypot(landing[1] - y).hypot(landing[2] - z);
    let factor = if dealer { g.flight.dealer_factor } else { 1.0 };
    let ms = (factor * distance * 1000.0) / g.flight.speed_m_s;
    whole_ms(if pace.fast_flights { ms / 2.0 } else { ms })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a flight is a few hundred non-negative milliseconds"
)]
fn whole_ms(ms: f64) -> u64 {
    ms.round().clamp(0.0, 60_000.0) as u64
}

// ---------------------------------------------------------------------------------------------
// The felt and the stage clock.

/// Where the camera stands (the plan's named poses).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pose {
    #[default]
    Betting,
    Dealer,
    Seat(usize),
}

#[derive(Clone, Debug)]
struct Hand {
    id: String,
    cards: usize,
    doubled: bool,
}

/// The felt as the stamps leave it between stages: each spot's hands in play order with their
/// card counts, the dealer's row, the camera, the shoe shown, whether the side results showed.
#[derive(Clone, Debug, Default)]
pub struct Felt {
    spots: Vec<(usize, Vec<Hand>)>,
    dealer: usize,
    hole_down: bool,
    camera: Pose,
    shoe: u32,
    sides_shown: bool,
}

/// What a stage is: the deal (`sides`: the committed book stakes a side bet, whose results
/// show at the round's first game state), the insurance answer (the check line plays), or a
/// hand's decision (`split`: its first card to a new hand is the moved one; `double`: the
/// added stake doubles the hand).
#[derive(Clone, Debug)]
pub enum Stage {
    Deal {
        sides: bool,
    },
    Insurance,
    Decision {
        hand: String,
        split: bool,
        double: bool,
    },
}

fn spot_of(id: &str) -> usize {
    id.strip_prefix("hand-")
        .and_then(|rest| rest.split('/').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

impl Felt {
    /// A new round's felt: nothing dealt, the camera at the betting pose, `shoe` shown.
    #[must_use]
    pub fn new_round(shoe: u32) -> Self {
        Self {
            shoe,
            ..Self::default()
        }
    }

    /// The camera's pose now.
    #[must_use]
    pub const fn camera(&self) -> Pose {
        self.camera
    }

    fn hands(&mut self, spot: usize) -> &mut Vec<Hand> {
        let at = if let Some(at) = self.spots.iter().position(|(s, _)| *s == spot) {
            at
        } else {
            self.spots.push((spot, Vec::new()));
            self.spots.len() - 1
        };
        &mut self.spots[at].1
    }

    fn has(&self, id: &str) -> bool {
        self.spots
            .iter()
            .any(|(_, hands)| hands.iter().any(|hand| hand.id == id))
    }

    /// A card reached hand `id` at `index`: where it lies now.
    fn deal_to(&mut self, id: &str, index: usize) -> Vec3 {
        let spot = spot_of(id);
        let hands = self.hands(spot);
        let at = if let Some(at) = hands.iter().position(|hand| hand.id == id) {
            at
        } else {
            hands.push(Hand {
                id: id.into(),
                cards: 0,
                doubled: false,
            });
            hands.len() - 1
        };
        let count = hands.len();
        let hand = &mut hands[at];
        hand.cards = hand.cards.max(index + 1);
        let places = hand_layout(&hand_slot(spot, at, count), hand.cards, hand.doubled);
        places
            .get(index)
            .copied()
            .unwrap_or(geometry().dealer.first_card)
    }

    /// A split moved the second card of `parent` to the new hand `id`, placed after it.
    fn split(&mut self, parent: &str, id: &str) {
        let hands = self.hands(spot_of(parent));
        let at = hands.iter().position(|hand| hand.id == parent);
        if let Some(at) = at {
            hands[at].cards = hands[at].cards.saturating_sub(1);
        }
        let new = Hand {
            id: id.into(),
            cards: 1,
            doubled: false,
        };
        match at {
            Some(at) => hands.insert(at + 1, new),
            None => hands.push(new),
        }
    }

    fn double(&mut self, id: &str) {
        for (_, hands) in &mut self.spots {
            for hand in hands.iter_mut().filter(|hand| hand.id == id) {
                hand.doubled = true;
            }
        }
    }

    /// A card reached `spot` (`dealer` or a hand) at `index`, face down when `hole`: its flight
    /// at `pace`. The dealer's face-up cards keep Normal's pace at every rate.
    fn flight(&mut self, spot: &str, index: usize, hole: bool, pace: &Pace) -> u64 {
        if spot == "dealer" {
            let place = self.deal_dealer(index, hole);
            flight_ms(place, true, if hole { pace } else { &NORMAL })
        } else {
            flight_ms(self.deal_to(spot, index), false, pace)
        }
    }

    /// A card reached the dealer at `index` (face down: the hole card): where it lies now.
    fn deal_dealer(&mut self, index: usize, face_down: bool) -> Vec3 {
        self.dealer = self.dealer.max(index + 1);
        if face_down {
            self.hole_down = true;
        }
        dealer_layout(self.dealer, self.hole_down)
            .get(index)
            .copied()
            .unwrap_or(geometry().dealer.first_card)
    }
}

/// The pose an offer brings the camera to: the insurance question's shared pose, or the seat of
/// the hand in turn.
fn offer_pose(offers: &[crate::decide::Offer]) -> Pose {
    let insurance = offers
        .iter()
        .any(|offer| offer.action == "insurance" || offer.action == "no_insurance");
    match offers.iter().find_map(|offer| offer.target.as_deref()) {
        Some(hand) if !insurance => Pose::Seat(spot_of(hand)),
        _ => Pose::Betting,
    }
}

/// Stamps `steps`, one stage's finished steps in order, with their offsets from the stage's
/// anchor at `pace` on `felt` (the felt as the last stage left it), which it moves on.
pub fn stamp(steps: &mut [Step], felt: &mut Felt, stage: &Stage, pace: &Pace) {
    let mut cursor = 0;
    let mut checked = !matches!(stage, Stage::Insurance);
    let mut moved = false;
    let travel = |felt: &mut Felt, to: Pose, ms: u64| -> u64 {
        if felt.camera == to {
            0
        } else {
            felt.camera = to;
            ms
        }
    };
    for step in steps.iter_mut() {
        // The check line holds after any insurance stake moves, before what follows it.
        let beat = match step {
            Step::Shoe { view, .. } => view.shoe != felt.shoe,
            Step::Dealt { .. }
            | Step::Turned { .. }
            | Step::GameState { .. }
            | Step::Offered { .. }
            | Step::Outcome { .. }
            | Step::Settled { .. }
            | Step::Credited { .. } => true,
            _ => false,
        };
        if !checked && beat {
            checked = true;
            cursor += pace.check_line;
        }
        match step {
            Step::StakeAdded { .. } => {
                if let Stage::Decision {
                    hand, double: true, ..
                } = stage
                {
                    felt.double(hand);
                }
                cursor += pace.chip_from_rack;
            }
            Step::Dealt {
                spot,
                index,
                card,
                offset_ms,
            } => {
                *offset_ms = cursor;
                let index = usize::try_from(*index).unwrap_or(usize::MAX);
                if let Stage::Decision {
                    hand, split: true, ..
                } = stage
                {
                    if !moved && !felt.has(spot) {
                        moved = true;
                        felt.split(hand, spot);
                        cursor += pace.split_lift + pace.split_place + pace.split_slide;
                        continue;
                    }
                }
                cursor += pace.shoe_nudge + felt.flight(spot, index, card.is_none(), pace);
            }
            Step::Turned { offset_ms, .. } => {
                let camera = travel(felt, Pose::Dealer, pace.camera_to_dealer);
                *offset_ms = cursor + pace.pre_reveal_pause + camera;
                felt.hole_down = false;
                cursor = *offset_ms + pace.hole_turn + pace.post_turn_pause;
            }
            Step::Shoe { view, offset_ms } => {
                *offset_ms = Some(cursor);
                if view.shoe != felt.shoe {
                    felt.shoe = view.shoe;
                    cursor += pace.new_shoe_crossfade;
                }
            }
            Step::GameState { offset_ms, .. } => {
                *offset_ms = Some(cursor);
                if matches!(stage, Stage::Deal { sides: true }) && !felt.sides_shown {
                    felt.sides_shown = true;
                    cursor += pace.side_markers;
                }
            }
            Step::Offered { offers } => {
                let pose = offer_pose(offers);
                let ms = if pose == Pose::Betting {
                    pace.camera_to_insurance
                } else {
                    pace.camera_to_seat
                };
                cursor += travel(felt, pose, ms);
            }
            Step::Outcome { offset_ms, .. } => {
                cursor += travel(felt, Pose::Betting, pace.camera_to_payout);
                *offset_ms = cursor;
            }
            _ => {}
        }
    }
}
