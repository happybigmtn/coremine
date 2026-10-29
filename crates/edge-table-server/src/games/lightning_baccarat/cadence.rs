//! The Normal cadence of this table (LB-07; spec "Timing"; grill Q62–Q72, F7, F8): the
//! reference's measured beats, frozen in `games/lightning-baccarat/validation/cadence-bands.json`
//! (profile `normal`, device `desktop`), as the offsets the module stamps its steps with and
//! the table the browser plans its reveal from.
//!
//! Configured values where the bundle has them (the camera's 2 s flight to the dealing view
//! and 1.5 s return), the desktop rows' medians otherwise (Q64). The coup's shape branches it
//! (Q65): the charged-card count (2–5 measured; 1 extrapolated, Q66), the table-card count
//! (4–6) and a match. A handful of values have no row of their own; each is EDGE's, chosen so
//! every composed coup stays inside the measured rows, and labelled in [`served`]'s `source`.
//! Nothing here decides a rule: the shape is read from the crate's dealt round.
//!
//! Turbo (LB-09; grill Q88, Q89, F9) is **EDGE's design, not a measurement**: the reference
//! plays one rate (research §1.1), so [`TURBO`] is composed from Q88's beats (the gallery at once
//! over 0.6 s, landings 0.25 s apart, pairs turned together, a third card 0.4 s after the last
//! turn, the Result 0.3 s after it, credit 0.9 s and bets open 2.0 s after the Result) and the
//! measured Normal shape it shortens, about 6–7.5 s a coup. Every card is still dealt and turned
//! and every arc shown (Q89); the arc keeps 120 ms of travel and 300 ms of afterglow (F9). Its
//! served `source.turbo` says so. Ultra never: the table has no Runs (rounds share a shoe).
use crate::protocol::Rate;
use serde_json::{json, Value};

/// Where the numbers come from.
pub const BANDS: &str = "games/lightning-baccarat/validation/cadence-bands.json";

/// A rate's cadence, in ms after the Commit (`at`) or after the beat each field names. The
/// field notes name Normal's measured rows; [`TURBO`]'s values are EDGE's.
#[derive(Clone, Copy, Debug)]
pub struct Cadence {
    /// The bet HUD starts out and is gone (bets closed): `hud_out_start`, `hud_out_end`.
    pub hud_out: u64,
    pub bets_closed: u64,
    /// The first charged card appears (`lightning_first`), and each settles this long after it
    /// appears (`lightning_settle_duration`).
    pub gallery_first: u64,
    pub gallery_settle: u64,
    /// The last charged card settled, by charged-card count 1–5 (`lightning_last_settled`
    /// `lightning2`…`lightning5`; one card extrapolated, Q66).
    pub gallery_last_settled: [u64; 5],
    /// The deal and the camera's flight to the dealing view start as the last charged card
    /// settles (`deal_after_lightning`, median 0), but not before this (EDGE).
    pub deal_not_before: u64,
    /// The camera's flight to the dealing view (configured 2 s; `cam_dealing_duration`).
    pub camera_to_dealing: u64,
    /// From the deal's start to the first landing (`land_p1` less `deal_first_card`, medians).
    pub first_landing: u64,
    /// Between landings, Player, Banker, Player, Banker (`deal_card_interval`).
    pub landing_interval: u64,
    /// From the fourth landing to the first turn (`reveal_p1_after_land_b2`), and between
    /// turns, Player first (`reveal_interval`).
    pub first_turn: u64,
    pub turn_interval: u64,
    /// Whether each hand's pair turns together (Turbo, Q88): then `turn_interval` is the
    /// Player pair to the Banker pair; otherwise it is each turn to the next.
    pub pairs_together: bool,
    /// From the fourth turn to the first third card's landing (a strike's hold falls inside it)
    /// (`third_after_reveal_b2`); a third card turns this long after it lands
    /// (`reveal_third_player` less `land_third_player`, medians); the Banker's third lands
    /// this long after the Player's third has turned (EDGE).
    pub third_lands: u64,
    pub third_turns: u64,
    pub second_third_lands: u64,
    /// The compound-charge beat this long after the fourth turn when one of the first four
    /// matches (`strike` less `reveal_b2`, medians), or after a matching third card's turn
    /// (EDGE, F8); after the first such beat the table holds this long before the next card
    /// or the Result (EDGE: `result_after_last_reveal` matched less unmatched, medians).
    pub strike: u64,
    pub strike_hold: u64,
    /// From the last turn (or the strike's hold) to the Result, unmatched and matched
    /// (`result_after_last_reveal`).
    pub result_unmatched: u64,
    pub result_matched: u64,
    /// The Result never comes sooner than this after a matching card's turn, so its arc is
    /// over before the Result (Turbo, F9; Normal 0: its measured rows decide).
    pub arc_clear: u64,
    /// After the Result: credit and the camera's return (`credit_after_result`,
    /// `cam_return_start_after_result`; the return flight configured 1.5 s), the gather and the
    /// charges cleared (`gather_after_result`), the banner gone (`banner_hold`), REBET
    /// (`rebet_label_after_result`), the HUD back (`hud_in_after_result`) and bets open
    /// (`bets_open_after_result`).
    pub credit: u64,
    pub camera_return: u64,
    pub gather: u64,
    pub banner_gone: u64,
    pub rebet: u64,
    pub hud_in: u64,
    pub bets_open: u64,
}

/// The measured Normal (desktop medians and configured values; EDGE's values labelled).
pub const NORMAL: Cadence = Cadence {
    hud_out: 911,
    bets_closed: 1_267,
    gallery_first: 1_108,
    gallery_settle: 577,
    gallery_last_settled: [1_642, 1_885, 2_225, 2_523, 2_954],
    deal_not_before: 2_083,
    camera_to_dealing: 2_000,
    first_landing: 484,
    landing_interval: 458,
    first_turn: 155,
    turn_interval: 585,
    pairs_together: false,
    third_lands: 1_018,
    third_turns: 377,
    second_third_lands: 272,
    strike: 180,
    strike_hold: 493,
    result_unmatched: 453,
    result_matched: 946,
    arc_clear: 0,
    credit: 1_786,
    camera_return: 1_500,
    gather: 2_057,
    banner_gone: 2_424,
    rebet: 3_374,
    hud_in: 3_885,
    bets_open: 4_391,
};

/// EDGE's Turbo (LB-09; grill Q88): no reference rate, so every value is EDGE's design, chosen
/// from Q88's beats and the measured Normal's shape, a coup about 6–7.5 s from Commit to bets
/// open. The reasons are served in `source.turbo` ([`served`]).
pub const TURBO: Cadence = Cadence {
    hud_out: 400,
    bets_closed: 600,
    gallery_first: 600,
    gallery_settle: 600,
    // The gallery all at once (Q88): every charged card appears at `gallery_first` and is
    // settled 0.6 s later, whatever the count.
    gallery_last_settled: [1_200; 5],
    deal_not_before: 1_200,
    camera_to_dealing: 800,
    first_landing: 500,
    landing_interval: 250,
    first_turn: 550,
    turn_interval: 600,
    pairs_together: true,
    third_lands: 400,
    third_turns: 200,
    second_third_lands: 250,
    strike: 150,
    strike_hold: 300,
    result_unmatched: 300,
    result_matched: 350,
    // The card's 0.25 s turn, the arc's 0.12 s travel and 0.3 s afterglow, and a breath.
    arc_clear: 800,
    credit: 900,
    camera_return: 600,
    gather: 1_200,
    banner_gone: 1_400,
    rebet: 1_600,
    hud_in: 1_700,
    bets_open: 2_000,
};

/// The cadence of Playback Rate `rate`: Normal and Turbo; Ultra never (no Runs: rounds share
/// a shoe).
#[must_use]
pub const fn at(rate: Rate) -> Option<&'static Cadence> {
    match rate {
        Rate::Normal => Some(&NORMAL),
        Rate::Turbo => Some(&TURBO),
        Rate::Ultra => None,
    }
}

/// What of a coup its timing reads: the charged-card count, whether each of the first four
/// cards (in turn order: Player 1, Player 2, Banker 1, Banker 2) matches a charged card, and
/// each third card drawn (Player's, then Banker's) with whether it matches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub charged: usize,
    pub first_four_match: bool,
    pub thirds: Vec<bool>,
}

impl Shape {
    /// Whether any dealt card matches a charged card.
    #[must_use]
    pub fn matched(&self) -> bool {
        self.first_four_match || self.thirds.iter().any(|m| *m)
    }

    /// The table-card count, 4–6.
    #[must_use]
    pub fn cards(&self) -> usize {
        4 + self.thirds.len()
    }
}

/// A coup's beats, in ms after the Commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timeline {
    /// The charged cards' `game_state`: the first charged card appears.
    pub charged: u64,
    /// The last charged card settled; the deal and the camera start.
    pub last_settled: u64,
    pub deal: u64,
    /// The first four, in landing order (P1, B1, P2, B2) and in turn order (P1, P2, B1, B2).
    pub landings: [u64; 4],
    pub turns: [u64; 4],
    /// Each third card drawn: its landing and its turn.
    pub thirds: Vec<(u64, u64)>,
    /// The compound-charge beats (one after the first four when they match, one per matching
    /// third card).
    pub strikes: Vec<u64>,
    pub result: u64,
    /// The charges cleared and the shoe shown, with the gather.
    pub collection: u64,
    pub bets_open: u64,
}

impl Cadence {
    /// The last charged card's settle for `charged` cards (none: the first appearance).
    #[must_use]
    pub fn last_settled(&self, charged: usize) -> u64 {
        match charged {
            0 => self.gallery_first,
            n => self.gallery_last_settled[n.min(5) - 1],
        }
    }

    /// The beats of a coup of `shape`.
    #[must_use]
    pub fn timeline(&self, shape: &Shape) -> Timeline {
        let last_settled = self.last_settled(shape.charged);
        let deal = last_settled.max(self.deal_not_before);
        let landings = [0, 1, 2, 3].map(|i| deal + self.first_landing + i * self.landing_interval);
        let first = landings[3] + self.first_turn;
        let turns = if self.pairs_together {
            [0, 0, 1, 1].map(|i| first + i * self.turn_interval)
        } else {
            [0, 1, 2, 3].map(|i| first + i * self.turn_interval)
        };
        let mut strikes = Vec::new();
        let mut at = turns[3];
        if shape.first_four_match {
            strikes.push(turns[3] + self.strike);
            at = turns[3] + self.strike + self.strike_hold;
        }
        let mut thirds = Vec::new();
        let mut last_match = shape.first_four_match.then_some(turns[3]);
        for (i, matches) in shape.thirds.iter().enumerate() {
            // The first third card waits `third_lands` after the fourth turn, a strike's hold
            // inside that wait; the second waits for the first's turn.
            let lands = if i == 0 {
                (turns[3] + self.third_lands).max(at)
            } else {
                at + self.second_third_lands
            };
            let turned = lands + self.third_turns;
            thirds.push((lands, turned));
            at = turned;
            if *matches {
                last_match = Some(turned);
                strikes.push(turned + self.strike);
                // The table holds once per coup, at its first compound beat; a later beat
                // falls inside the matched Result's wait.
                if strikes.len() == 1 {
                    at = turned + self.strike + self.strike_hold;
                }
            }
        }
        let result = (at
            + if shape.matched() {
                self.result_matched
            } else {
                self.result_unmatched
            })
        .max(last_match.map_or(0, |turned| turned + self.arc_clear));
        Timeline {
            charged: self.gallery_first,
            last_settled,
            deal,
            landings,
            turns,
            thirds,
            strikes,
            result,
            collection: result + self.gather,
            bets_open: result + self.bets_open,
        }
    }
}

fn s(ms: u64) -> f64 {
    f64::from(u32::try_from(ms).unwrap_or(u32::MAX)) / 1000.0
}

/// One rate's served table (seconds, local ledger).
fn local(c: &Cadence) -> Value {
    json!({
        "bets_closed": { "hud_out": s(c.hud_out), "at": s(c.bets_closed) },
        "gallery": {
            "first": s(c.gallery_first),
            "settle": s(c.gallery_settle),
            "last_settled": {
                "1": s(c.gallery_last_settled[0]),
                "2": s(c.gallery_last_settled[1]),
                "3": s(c.gallery_last_settled[2]),
                "4": s(c.gallery_last_settled[3]),
                "5": s(c.gallery_last_settled[4]),
            },
        },
        "deal": {
            "not_before": s(c.deal_not_before),
            "camera": s(c.camera_to_dealing),
            "first_landing_after_start": s(c.first_landing),
            "landing_interval": s(c.landing_interval),
        },
        "turns": {
            "first_after_fourth_landing": s(c.first_turn),
            "interval": s(c.turn_interval),
            "pairs_together": c.pairs_together,
        },
        "third": {
            "lands_after_fourth_turn": s(c.third_lands),
            "turn_after_landing": s(c.third_turns),
            "second_lands_after_first_turn": s(c.second_third_lands),
        },
        "strike": {
            "after_fourth_turn": s(c.strike),
            "hold": s(c.strike_hold),
        },
        "result_after_last_turn": {
            "unmatched": s(c.result_unmatched),
            "matched": s(c.result_matched),
        },
        "after_result": {
            "credit": s(c.credit),
            "camera_return": { "at": s(c.credit), "duration": s(c.camera_return) },
            "gather": s(c.gather),
            "banner_gone": s(c.banner_gone),
            "rebet": s(c.rebet),
            "hud_in": s(c.hud_in),
            "bets_open": s(c.bets_open),
        },
    })
}

/// Turbo's arc (F9, EDGE's): 120 ms of travel and 300 ms of afterglow, in ms.
pub const TURBO_ARC: (u64, u64) = (120, 300);

/// The cadence `TableInfo` serves (seconds), with its `source`: the bands file, profile and
/// device, each EDGE value of Normal with its reason, and Turbo as EDGE's design (LB-09). Ultra
/// never: rounds share a shoe.
#[must_use]
pub fn served() -> Value {
    let bands: Value = serde_json::from_str(include_str!(
        "../../../../../games/lightning-baccarat/validation/cadence-bands.json"
    ))
    .unwrap_or(Value::Null);
    let mut turbo = local(&TURBO);
    turbo["arc"] = json!({ "travel": s(TURBO_ARC.0), "afterglow": s(TURBO_ARC.1) });
    json!({
        "source": {
            "table": BANDS,
            "campaign": bands["campaign"],
            "profile": "normal",
            "device": "desktop",
            "values": "configured values where the bundle has them (camera to dealing 2 s, return 1.5 s), desktop medians otherwise (grill Q64)",
            "edge": {
                "gallery.last_settled.1": "extrapolated: the two-card median less one first-to-first interval (1.885 − 0.243 s); one charged card has no desktop band (n 2; grill Q66)",
                "deal.not_before": "EDGE: a short gallery holds the deal until 2.083 s (the one-card settle plus deal_after_lightning's measured maximum, 0.441 s) so the shortest coups stay inside the measured result and cycle rows",
                "deal.first_landing_after_start": "derived: land_p1 median less deal_first_card median",
                "third.second_lands_after_first_turn": "EDGE: the Banker's third card lands after the Player's third has turned (its draw reads that card); 0.272 s is the measured landing-to-landing median (rounds.jsonl)",
                "third.turn_after_landing": "derived: reveal_third_player median less land_third_player median",
                "strike.after_fourth_turn": "derived: strike median less reveal_b2 median",
                "strike.hold": "EDGE: result_after_last_reveal matched median less unmatched median, held once, after the coup's first compound-charge beat",
                "third.arc": "EDGE (grill F8): a matching third card arcs at its own turn and its compound beat follows by strike.after_fourth_turn; third-card arcs were never isolated in the capture",
            },
            "turbo": {
                "design": "EDGE design, no reference rate",
                "decided": "grill Q88 (Turbo's beats), Q89 (every card dealt and turned, every arc shown), F9 (the arc stays readable); LB-09",
                "beats": "Q88: the gallery all at once over 0.6 s; landings 0.25 s apart; each pair turned together, Player then Banker 0.6 s later; a third card lands 0.4 s after the last turn and turns 0.2 s after landing; the Result 0.3 s after the last turn (0.35 s after a strike's 0.3 s hold when a card matched, and never sooner than 0.8 s after a matching card's turn, so its arc is over); credit 0.9 s and bets open 2.0 s after the Result",
                "shape": "EDGE: the measured Normal's order and branches (charged-card count, table cards, match) shortened; bets close at 0.6 s, the camera flies 0.8 s, the first card lands 0.5 s after the deal starts",
                "arc": "F9: the arc keeps 120 ms of travel and 300 ms of afterglow, over before the Result at every shape",
                "length": "about 6–7.5 s from the Commit to bets open (5.9 s plain; 7.5 s at most, except 7.9 s when both third cards match and none of the first four does)",
            },
        },
        "rates": {
            "normal": { "local": local(&NORMAL) },
            "turbo": { "local": turbo },
        },
    })
}
