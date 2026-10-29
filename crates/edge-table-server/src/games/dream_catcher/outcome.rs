//! The Lantern Wheel's public outcome (ADR DC-0001, grill Q34, Q44): every stop of the drawn
//! round placed on one pane of its sector, with a spin direction and a rest point, the
//! running boost, the boosted odds the board writes after each bonus stop, and whether the
//! rule crate's cap bound. Money and odds are read through `Round::gross` only; nothing here
//! is a rule of its own.
use super::roster::{sector_label, target_id};
use craps_terminal::dream_catcher::{
    rules::{Bet, Round, Sector},
    wheel::SECTORS,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// FNV-1a, 64 bits: a cosmetic hash of a public identifier (never an economic seed), as
/// American Roulette picks its reveal time.
#[must_use]
pub fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The pane indices (into `wheel::SECTORS`) that show `sector`.
fn panes_of(sector: Sector) -> Vec<usize> {
    SECTORS
        .iter()
        .enumerate()
        .filter(|(_, s)| **s == sector)
        .map(|(at, _)| at)
        .collect()
}

/// `SplitMix64`'s finaliser over a hash. FNV-1a's high bits barely move when only the last
/// byte differs (`…/{round}/0` against `…/{round}/1`), and its low bit follows the last
/// byte's parity, so the rest point and the direction read the hash through this.
fn mix(hash: u64) -> u64 {
    let mut z = hash;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A uniform fraction in `[0, 1)` from a hash.
#[expect(clippy::cast_precision_loss, reason = "53 bits of a cosmetic hash")]
fn unit(hash: u64) -> f64 {
    (mix(hash) >> 11) as f64 / (1_u64 << 53) as f64
}

/// The share of a pane the pointer may rest in at Normal: its middle 80% (REA §3.1), so no
/// stop is ambiguous on a pin.
const NORMAL_REST: (f64, f64) = (0.1, 0.9);

/// A rest point rounded to thousandths, so that the outcome's JSON is short and exact.
fn rest(hash: u64) -> f64 {
    let (from, to) = NORMAL_REST;
    ((from + (to - from) * unit(hash)) * 1000.0).round() / 1000.0
}

/// The rule crate's odds cap and profit cap, read back through `Round::gross` rather than
/// restated: a winning stake is capped when its gross is below the uncapped odds' gross.
fn is_capped(round: &Round, book: &BTreeMap<Bet, i64>) -> bool {
    let Some(winner) = round.winner() else {
        return false;
    };
    let uncapped = u64::from(winner.number()).saturating_mul(round.multiplier());
    let odds = round.gross(winner, 1) - 1;
    let odds_capped = u64::try_from(odds).map_or(true, |odds| odds < uncapped);
    let profit_capped = book.get(&winner).is_some_and(|stake| {
        let gross = round.gross(winner, *stake);
        i64::try_from(uncapped)
            .ok()
            .and_then(|odds| stake.checked_mul(odds))
            .is_none_or(|profit| gross - stake < profit)
    });
    odds_capped || profit_capped
}

/// Each number's odds after the first `after + 1` stops of `round`, through `Round::gross`.
fn boosted_odds(round: &Round, after: usize) -> Value {
    let odds: Map<String, Value> = Bet::ALL
        .into_iter()
        .map(|bet| {
            let mut spins = round.spins[..=after].to_vec();
            spins.push(Sector::Number(bet));
            let odds = Round { spins }.gross(bet, 1) - 1;
            (target_id(bet), json!(odds))
        })
        .collect();
    Value::Object(odds)
}

/// The public outcome of `round` against the committed `book`, for the round keyed `key`:
/// `{spins: [{sector, pane, rest, boost, direction}], direction, winner, boost, capped,
/// boosts: [{after, odds}]}`. `direction` is the first stop's; each later stop turns the
/// other way.
#[must_use]
pub fn public(round: &Round, book: &BTreeMap<Bet, i64>, key: &str) -> Value {
    let first_clockwise = mix(fnv1a(&format!("dream-catcher/direction/{key}"))).is_multiple_of(2);
    let direction = |i: usize| {
        if first_clockwise == i.is_multiple_of(2) {
            "cw"
        } else {
            "ccw"
        }
    };
    let mut boost = 1_u64;
    let spins: Vec<Value> = round
        .spins
        .iter()
        .enumerate()
        .map(|(i, sector)| {
            if let Sector::Multiplier(m) = sector {
                boost = boost.saturating_mul(u64::from(*m));
            }
            let panes = panes_of(*sector);
            let h = fnv1a(&format!("dream-catcher/pane/{key}/{i}"));
            let len = u64::try_from(panes.len()).unwrap_or(1).max(1);
            let pane = panes
                .get(usize::try_from(h % len).unwrap_or(0))
                .copied()
                .unwrap_or(0);
            json!({
                "sector": sector_label(*sector),
                "pane": pane,
                "rest": rest(fnv1a(&format!("dream-catcher/rest/{key}/{i}"))),
                "boost": boost,
                "direction": direction(i),
            })
        })
        .collect();
    let boosts: Vec<Value> = round
        .spins
        .iter()
        .enumerate()
        .filter(|(_, sector)| matches!(sector, Sector::Multiplier(_)))
        .map(|(after, _)| json!({"after": after, "odds": boosted_odds(round, after)}))
        .collect();
    json!({
        "spins": spins,
        "direction": direction(0),
        "winner": round.winner().map(target_id),
        "boost": round.multiplier(),
        "capped": is_capped(round, book),
        "boosts": boosts,
    })
}

/// How many bonus stops precede the number.
#[must_use]
pub fn bonus_stops(round: &Round) -> usize {
    round
        .spins
        .iter()
        .filter(|sector| matches!(sector, Sector::Multiplier(_)))
        .count()
}
