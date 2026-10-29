//! Touchstone's cadence (spec "Timing per the REA bands"). Normal (GW-07; grill Q92–Q111, C12,
//! C13, F9, F10): the reference's measured beats, from the REA baseline's desktop 1440×900 rows,
//! served as the module's cadence table and laid out per coup by [`schedule`]. Turbo (GW-09;
//! Q138, Q139, F19): EDGE's design, no reference rate, each beat with an EDGE band of ±100 ms,
//! laid out by [`schedule_at`]. Ultra never: rounds share a shoe ([`rate_refusal`]).
//!
//! Configured values where the reference bundle has them (the dealing flight 2.0 s, the return
//! 1.5 s, the phone's 1.0 s flight), desktop medians otherwise (Q94). The number of cards dealt
//! moves the result; the branch, chosen at the commit from the drawn coup and the committed book
//! by the profile's [`super::profile::branch`] (Q101), moves everything after it. Nothing is
//! randomized (Q100).
//!
//! The walking skeleton (GW-02) stamps the coup's steps from [`schedule`] through
//! [`super::profile::beats`]: `game_state` at [`Schedule::assay`]`[0]`, the four face-down
//! `dealt` at [`Schedule::slides`], each `turned` at its face (a third card lands and turns at
//! its face), `outcome` at [`Schedule::result`], the clearing `game_state {charged: []}` at
//! [`Schedule::touchstone_clear`] and the post-coup `shoe` at [`Schedule::gather`] (Q104);
//! [`table`] at the admitted rates is the table's `TableInfo.cadence`
//! ([`super::profile::served_cadence`]).
use super::{
    boosted::{book::Book, roster},
    profile,
};
use crate::protocol::{PublicBook, Rate, Refusal};
use craps_terminal::boosted_baccarat::rules::{Round, Settlement};
use craps_terminal::economy::run_pricing::UnavailableReason;
use serde_json::{json, Value};

/// How a coup ends, which sets every beat after its result (Q101, Q102).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    /// A plain win: no multiplied money on the book and no match on the losing hand.
    Plain,
    /// The losing hand held a match: it plays, then tarnishes.
    LosingMatch,
    /// A winning target on the book carries a compound mark above ×1: the count-up.
    Boosted,
    /// A tie with no multiplied Tie stake.
    Tie,
}

impl Branch {
    /// Every branch, in the spec's order of after-result offsets.
    pub const ALL: [Self; 4] = [Self::Plain, Self::LosingMatch, Self::Boosted, Self::Tie];

    /// The branch's name in the REA bands.
    #[must_use]
    pub fn band(self) -> &'static str {
        match self {
            Self::Plain => "plain_win",
            Self::LosingMatch => "losing_match",
            Self::Boosted => "boosted_win",
            Self::Tie => "tie",
        }
    }

    /// The branch's after-result beats at Normal: the reference's medians. The last face to the
    /// result is the reconciled desktop median (GW-R1), except the losing match's, which no
    /// reconciled round measures: it is derived ([`LOSING_MATCH_FACE_TO_RESULT`]).
    const fn normal(self) -> After {
        match self {
            Self::Plain => After {
                face_to_result: 120,
                touchstone_clear: 2_040,
                credit: 1_940,
                gather: 2_720,
                rebet: 3_580,
                bets_open: 3_630,
            },
            Self::LosingMatch => After {
                face_to_result: LOSING_MATCH_FACE_TO_RESULT,
                touchstone_clear: 2_020,
                credit: 3_400,
                gather: 4_260,
                rebet: 5_070,
                bets_open: 5_150,
            },
            Self::Boosted => After {
                face_to_result: 100,
                touchstone_clear: 1_980,
                credit: 5_830,
                gather: 6_660,
                rebet: 7_540,
                bets_open: 7_570,
            },
            Self::Tie => After {
                face_to_result: 1_380,
                touchstone_clear: 1_890,
                credit: 3_280,
                gather: 4_220,
                rebet: 5_050,
                bets_open: 5_080,
            },
        }
    }

    /// The branch's after-result beats at Turbo: EDGE's design (Q138). The result comes 0.3 s
    /// after the last turn whatever the branch; the credit moves by branch; the stone clears
    /// 0.3 s, the gather 0.5 s, REBET 0.8 s and bets open 0.85 s after the credit.
    const fn turbo(self) -> After {
        let credit = match self {
            Self::Plain => 1_000,
            Self::LosingMatch => 1_700,
            Self::Boosted => 2_400,
            Self::Tie => 1_650,
        };
        After {
            face_to_result: TURBO_FACE_TO_RESULT,
            touchstone_clear: credit + 300,
            credit,
            gather: credit + 500,
            rebet: credit + 800,
            bets_open: credit + TURBO_BETS_OPEN_AFTER_CREDIT,
        }
    }
}

/// One branch's beats, in ms: the last face to the result, then each beat after the result.
struct After {
    face_to_result: u64,
    touchstone_clear: u64,
    credit: u64,
    gather: u64,
    rebet: u64,
    bets_open: u64,
}

/// A beat that starts at `at` and lasts `duration`, in ms from `committed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub at: u64,
    pub duration: u64,
}

impl Span {
    #[must_use]
    pub const fn end(self) -> u64 {
        self.at + self.duration
    }
}

/// One coup's beats, in ms from `committed`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    /// The HUD leaves (bets close).
    pub hud_out: Span,
    /// The fee line leaves.
    pub fee_line_out: Span,
    /// The roads strip has left.
    pub roads_out_end: u64,
    /// The touchstone wakes.
    pub touchstone_wake: u64,
    /// The five assay cards, one interval apart from the coup's `game_state`.
    pub assay: [u64; 5],
    /// The dealing flight.
    pub camera_to_deal: Span,
    /// The four face-down slides, P, B, P, B.
    pub slides: [u64; 4],
    /// Each card's face in turn order: Player 1, Player 2, Banker 1, Banker 2, then the fifth and
    /// sixth cards dealt (at Normal the thirds are derived: 10.00 s and 11.28 s, Q98).
    pub faces: Vec<u64>,
    /// The result.
    pub result: u64,
    /// LAST WIN takes the result.
    pub last_win: u64,
    /// The losing hand's hallmarks tarnish (Q107).
    pub tarnish: Span,
    /// The count-up runs to the server's return, landing at the credit (Q108; an EDGE beat); a
    /// branch whose credit comes sooner starts it at the result.
    pub count_up: Span,
    /// The touchstone clears: the clearing `game_state` (C12).
    pub touchstone_clear: u64,
    /// The credit: BALANCE moves (Q105).
    pub credit: u64,
    /// The result slip leaves, with the credit.
    pub slip_out: u64,
    /// The camera returns to the table.
    pub camera_return: Span,
    /// The cards are gathered: the post-coup `shoe`.
    pub gather: u64,
    /// REBET appears.
    pub rebet: u64,
    /// Bets open.
    pub bets_open: u64,
    /// The HUD comes back.
    pub hud_in: Span,
    /// The fee line comes back.
    pub fee_line_in: u64,
}

/// One rate's beat table, in ms from `committed` unless a beat says otherwise.
struct Beats {
    hud_out: Span,
    fee_line_out: Span,
    roads_out_end: u64,
    touchstone_wake: u64,
    assay_first: u64,
    assay_interval: u64,
    camera_to_deal: Span,
    /// The return flight, and how long after the credit it leaves.
    camera_return: u64,
    camera_after_credit: u64,
    slide_first: u64,
    slide_interval: u64,
    /// Player 1, Player 2, Banker 1, Banker 2, then the thirds.
    faces: [u64; 6],
    /// The result rows' medians for four, five and six cards, where the rate has them.
    result_rows: Option<[u64; 3]>,
    /// The tarnish, `at` after the result.
    tarnish: Span,
    count_up: u64,
    /// The HUD back, `at` after bets open.
    hud_in: Span,
    /// The fee line back, after bets open.
    fee_line_in: u64,
    after: fn(Branch) -> After,
}

/// Normal: the reference's (REA baseline, desktop 1440×900).
const NORMAL: Beats = Beats {
    hud_out: Span {
        at: 420,
        duration: 305,
    },
    fee_line_out: Span {
        at: 850,
        duration: 806,
    },
    roads_out_end: 2_220,
    touchstone_wake: 2_020,
    assay_first: 2_960,
    assay_interval: 355,
    // The configured dealing flight (2.0 s desktop, 1.0 s phone) and the return (1.5 s).
    camera_to_deal: Span {
        at: 5_180,
        duration: 2_000,
    },
    camera_return: 1_500,
    camera_after_credit: 130,
    slide_first: 5_240,
    slide_interval: 532,
    // The reconciled desktop medians of face_1, face_2 and the four-card face_3, face_4 (GW-R1);
    // the thirds are the five- and six-card result medians less the plain 0.12 s (Q98).
    faces: [7_460, 8_060, 8_580, 9_350, 10_000, 11_280],
    result_rows: Some([9_660, 10_120, 11_400]),
    tarnish: Span {
        at: 600,
        duration: 500,
    },
    count_up: 3_000,
    hud_in: Span {
        at: 440,
        duration: 600,
    },
    fee_line_in: 300,
    after: Branch::normal,
};
const CAMERA_TO_DEAL_PHONE: u64 = 1_000;
/// The losing match's last face to its result at Normal, derived: no desktop losing-match round
/// reconciles its face detections (GW-R1), so it is the median of the three rounds' results less
/// the derived last face for their card count (11.51 − 11.28, 11.48 − 11.28, 12.73 − 10.00 s).
const LOSING_MATCH_FACE_TO_RESULT: u64 = 230;

const TURBO_FACE_TO_RESULT: u64 = 300;
const TURBO_BETS_OPEN_AFTER_CREDIT: u64 = 850;
/// EDGE's band around each Turbo beat (F19).
const TURBO_BAND: u64 = 100;
/// Turbo: EDGE's design, no reference rate (Q138). Bets close over 0.4 s; the stone wakes over
/// 0.3 s; the five assay cards are laid together, 0.7–1.1 s; the camera flies 0.8 s from 1.5 s;
/// cards land 0.25 s apart from 1.6 s; each hand's pair turns together, Player's at 2.7 s and
/// Banker's at 3.2 s; thirds at 3.8 and 4.4 s; tarnish 0.3 s after the result over 0.3 s; a
/// 1.2 s count-up. Every assay card, card, hallmark and tarnish is kept (Q139).
const TURBO: Beats = Beats {
    hud_out: Span {
        at: 0,
        duration: 400,
    },
    fee_line_out: Span {
        at: 0,
        duration: 400,
    },
    roads_out_end: 400,
    touchstone_wake: 400,
    assay_first: 700,
    assay_interval: 100,
    camera_to_deal: Span {
        at: 1_500,
        duration: 800,
    },
    camera_return: 700,
    camera_after_credit: 50,
    slide_first: 1_600,
    slide_interval: 250,
    faces: [2_700, 2_700, 3_200, 3_200, 3_800, 4_400],
    result_rows: None,
    tarnish: Span {
        at: 300,
        duration: 300,
    },
    count_up: 1_200,
    hud_in: Span {
        at: 150,
        duration: 300,
    },
    fee_line_in: 100,
    after: Branch::turbo,
};

const fn beats(rate: Rate) -> Option<&'static Beats> {
    match rate {
        Rate::Normal => Some(&NORMAL),
        Rate::Turbo => Some(&TURBO),
        Rate::Ultra => None,
    }
}

/// Why the table refuses Playback Rate `rate`, if it does: Normal and Turbo are served; Ultra
/// needs Runs, and rounds here share a shoe, so its refusal is the economy's Runs reason
/// (`UnavailableReason::SharedShoe`; Q69, Q141).
#[must_use]
pub const fn rate_refusal(rate: Rate) -> Option<&'static str> {
    match beats(rate) {
        Some(_) => None,
        None => Some(UnavailableReason::SharedShoe.message()),
    }
}

/// The beats at Normal of a coup of `cards` cards (4, 5 or 6) ending in `branch`.
///
/// # Panics
/// `cards` is not 4, 5 or 6.
#[must_use]
pub fn schedule(cards: usize, branch: Branch) -> Schedule {
    lay(&NORMAL, cards, branch)
}

/// The beats at `rate` of a coup of `cards` cards (4, 5 or 6) ending in `branch`; none at Ultra.
/// A rate moves only time: the coup, its book and its credit are the same at every rate (Q87).
///
/// # Panics
/// `cards` is not 4, 5 or 6.
#[must_use]
pub fn schedule_at(rate: Rate, cards: usize, branch: Branch) -> Option<Schedule> {
    beats(rate).map(|b| lay(b, cards, branch))
}

/// One coup played at a Playback Rate: what was quoted, drawn, settled and credited, and when
/// it is revealed. Only [`Coup::schedule`] depends on the rate (Q87).
#[derive(Clone, Debug)]
pub struct Coup {
    /// The committed book.
    pub book: PublicBook,
    /// The quote: the book's stakes and its fee.
    pub total_bet: i64,
    pub fees: i64,
    /// The coup the crate dealt.
    pub round: Round,
    /// The crate's settlement of each target.
    pub settlements: Vec<Settlement>,
    /// The gross the crate returned: the ledger's credit.
    pub gross: i64,
    /// The cadence branch, chosen at the commit from the coup and the book (Q101).
    pub branch: Branch,
    /// The coup's beats at the rate.
    pub schedule: Schedule,
}

/// Commits `book` and plays its coup at `rate` through the book's settle path (GW-01): the
/// crate deals and settles, the profile picks the branch, and the rate lays the beats. A rate
/// the table has not got is refused before the book closes.
///
/// # Errors
/// `rate_unavailable` (Ultra: the Runs reason), `empty_book`, `bets_closed`, `settle_refused`.
pub fn coup(book: &mut Book, rate: Rate) -> Result<Coup, Refusal> {
    let Some(beats) = beats(rate) else {
        return Err(Refusal::new(
            "rate_unavailable",
            UnavailableReason::SharedShoe.message(),
            None,
        ));
    };
    let committed = book.close()?;
    let (total_bet, fees) = (book.total_bet(), book.fees());
    let stakes = committed
        .iter()
        .filter_map(|(id, stake)| roster::bet(id).map(|bet| (bet, *stake)))
        .collect();
    let (round, gross) = book.settle_coup()?;
    let branch = profile::branch(&round, &stakes);
    let cards = round.hand.player.len() + round.hand.banker.len();
    Ok(Coup {
        book: committed,
        total_bet,
        fees,
        settlements: book.settlements().to_vec(),
        schedule: lay(beats, cards, branch),
        round,
        gross,
        branch,
    })
}

fn lay(b: &Beats, cards: usize, branch: Branch) -> Schedule {
    assert!(
        (4..=6).contains(&cards),
        "a coup deals 4 to 6 cards, not {cards}"
    );
    let after = (b.after)(branch);
    let faces = b.faces[..cards].to_vec();
    let last = b.faces[cards - 1];
    let row = b.result_rows.map_or(0, |rows| rows[cards - 4]);
    let result = row.max(last + after.face_to_result);
    let credit = result + after.credit;
    let bets_open = result + after.bets_open;
    let step = |k: u64| b.assay_first + k * b.assay_interval;
    Schedule {
        hud_out: b.hud_out,
        fee_line_out: b.fee_line_out,
        roads_out_end: b.roads_out_end,
        touchstone_wake: b.touchstone_wake,
        assay: [step(0), step(1), step(2), step(3), step(4)],
        camera_to_deal: b.camera_to_deal,
        slides: [0, 1, 2, 3].map(|k| b.slide_first + k * b.slide_interval),
        faces,
        result,
        last_win: result,
        tarnish: Span {
            at: result + b.tarnish.at,
            duration: b.tarnish.duration,
        },
        count_up: {
            let at = result.max(credit.saturating_sub(b.count_up));
            Span {
                at,
                duration: credit - at,
            }
        },
        touchstone_clear: result + after.touchstone_clear,
        credit,
        slip_out: credit,
        camera_return: Span {
            at: credit + b.camera_after_credit,
            duration: b.camera_return,
        },
        gather: result + after.gather,
        rebet: result + after.rebet,
        bets_open,
        hud_in: Span {
            at: bets_open + b.hud_in.at,
            duration: b.hud_in.duration,
        },
        fee_line_in: bets_open + b.fee_line_in,
    }
}

#[expect(clippy::cast_precision_loss, reason = "seconds of milliseconds")]
fn s(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

fn span(v: Span) -> Value {
    json!({"at": s(v.at), "duration": s(v.duration)})
}

/// One rate's local beats as the table serves them, in seconds.
fn local(b: &Beats) -> Value {
    let after: serde_json::Map<String, Value> = Branch::ALL
        .into_iter()
        .map(|branch| {
            let a = (b.after)(branch);
            (
                branch.band().to_owned(),
                json!({
                    "last_face_to_result": s(a.face_to_result),
                    "touchstone_clear": s(a.touchstone_clear),
                    "credit": s(a.credit),
                    "camera_return": {"after_credit": s(b.camera_after_credit), "duration": s(b.camera_return)},
                    "gather": s(a.gather),
                    "rebet": s(a.rebet),
                    "bets_open": s(a.bets_open),
                }),
            )
        })
        .collect();
    let result = match b.result_rows {
        Some(rows) => json!({
            "rows": {"cards_4": s(rows[0]), "cards_5": s(rows[1]), "cards_6": s(rows[2])},
        }),
        None => json!({"after_last_face": s(TURBO_FACE_TO_RESULT)}),
    };
    json!({
        "bets_close": {"hud_out": span(b.hud_out), "fee_line_out": span(b.fee_line_out), "roads_out_end": s(b.roads_out_end)},
        "touchstone_wake": s(b.touchstone_wake),
        "assay": {"first": s(b.assay_first), "interval": s(b.assay_interval), "count": 5},
        "camera_to_deal": span(b.camera_to_deal),
        "slides": {"first": s(b.slide_first), "interval": s(b.slide_interval), "order": ["player", "banker", "player", "banker"]},
        "faces": {
            "player_1": s(b.faces[0]),
            "player_2": s(b.faces[1]),
            "banker_1": s(b.faces[2]),
            "banker_2": s(b.faces[3]),
            "third": [s(b.faces[4]), s(b.faces[5])],
        },
        "result": result,
        "tarnish": span(b.tarnish),
        "count_up": {"duration": s(b.count_up), "lands": "credit"},
        "after_result": after,
        "bets_open": {"hud_in": span(b.hud_in), "fee_line_in": s(b.fee_line_in)},
    })
}

/// The cadence table the table serves (`TableInfo.cadence`), in seconds: Normal (the
/// reference's) and Turbo (EDGE's design) on the local ledger; Ultra never (a shared shoe).
#[must_use]
pub fn table() -> Value {
    json!({
        "source": {
            "bands": "games/golden-wealth-baccarat/validation/rea-baseline/cadence-bands.json",
            "device": "desktop 1440x900",
            "configured": {
                "camera_to_deal": {"desktop": s(NORMAL.camera_to_deal.duration), "phone": s(CAMERA_TO_DEAL_PHONE)},
                "camera_return": s(NORMAL.camera_return),
                "note": "the reference bundle's configured flights; every other number is a desktop median",
            },
            "derived": [
                "faces.third: the fifth and sixth cards' faces, from the result rows less the plain branch's last-face-to-result median; bound through the result rows and face_last_to_result (Q98, C13)",
                "result: max(the card count's result median, last face + the branch's last-face-to-result median) (Q99)",
                "after_result.losing_match.last_face_to_result: 0.23 s, the median of the desktop losing-match rounds' results less the derived last face for their card count; no losing-match round reconciles its face detections, so the bands have no losing_match face_last_to_result row (GW-R1)",
            ],
            "adapted": [
                "tarnish: 0.6 s after the result over 0.5 s (Q107)",
                "count_up: 3.0 s landing at the credit; the boosted bed starts at the result (Q108)",
            ],
            "advisory": ["cycle/losing_match (n = 3)", "cycle/tie (n = 2)"],
            "note": "every per-beat row binds at any n; only cycle rows with n < 5 are reported, not asserted (Q109)",
        },
        "units": "seconds",
        "anchors": "from committed unless a beat says after the result; reveal_at stamps each step",
        "branches": {
            "rule": "tie if the coup ties and no Tie stake is multiplied; boosted_win if a winning target on the book has a compound mark above x1; losing_match if the losing hand holds a match; otherwise plain_win",
        },
        "rates": {
            "normal": {"local": local(&NORMAL)},
            "turbo": {
                "source": "EDGE design, no reference rate",
                "band_ms": TURBO_BAND,
                "note": "each beat binds within band_ms of its value; the binding assertions are order: assay cards before faces, Player before Banker, thirds after, tarnish before credit (Q138, Q139, F19)",
                "local": local(&TURBO),
            },
        },
        "unavailable": {"ultra": rate_refusal(Rate::Ultra)},
    })
}
