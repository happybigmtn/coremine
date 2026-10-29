//! The statistics drawer's figures (LJ-11, grill log Q214–Q216), from the public outcomes and
//! the module's own `expired` notices only: hands and how each ended, the decisions that added
//! stakes, insurance, the fees, the kept charge's story (earned by multiplier, redeemed,
//! expired, kept and the highest the ledger kept), the covered wins and the boost they paid, and the revealed offer
//! sets by their top charge. Nothing here reads the shoe or a pending offer: a hand's offer is
//! counted only once its outcome has revealed it. No figure is a forecast; each hand's jars are
//! an independent draw from authored weights (Q215).
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The drawer's line under the figures (spec story 78, grill Q215): no streak language.
pub const NOTE: &str = "Each hand's jars are drawn fresh";

/// The module's `expired` notices, each stamped with how many hands the identity had played
/// when the module noticed it (the hand whose charge ran out is at or before that count).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notices {
    /// The hands played at this table's lineage so far.
    pub hands_played: u64,
    /// The `hands_played` at each `expired` notice, oldest first.
    pub expired: Vec<u64>,
    /// Each charge the ledger booked, as (the hand that earned it, counted as `hands_played`
    /// after it; its multiplier): at the hand's own settlement, or when its owed payout
    /// settled later (Codex 463d3036 B2). An owed payout's charge is not here until then.
    pub kept: Vec<(u64, u8)>,
}

impl Notices {
    /// The expiries noticed inside the window of the last `rounds` hands: after the hand just
    /// before the window (a charge it kept can run out inside the window) to now.
    #[must_use]
    pub fn expired_within(&self, rounds: u64) -> u64 {
        let start = self.hands_played.saturating_sub(rounds);
        let count = self.expired.iter().filter(|at| **at >= start).count();
        u64::try_from(count).unwrap_or(u64::MAX)
    }
}

fn by_multiplier(map: &BTreeMap<u64, u64>) -> Value {
    json!(map
        .iter()
        .map(|(multiplier, count)| json!({"multiplier": multiplier, "count": count}))
        .collect::<Vec<_>>())
}

fn int(value: &Value) -> i64 {
    value.as_i64().unwrap_or_default()
}

impl Notices {
    /// The charges the ledger kept for the last `rounds` hands: how many, and the highest
    /// multiplier.
    #[must_use]
    pub fn kept_within(&self, rounds: u64) -> (u64, Option<u64>) {
        let start = self.hands_played.saturating_sub(rounds);
        let kept: Vec<u64> = self
            .kept
            .iter()
            .filter(|(hand, _)| *hand > start)
            .map(|(_, multiplier)| u64::from(*multiplier))
            .collect();
        let count = u64::try_from(kept.len()).unwrap_or(u64::MAX);
        (count, kept.into_iter().max())
    }
}

/// `statistics(history)`: `history` is the identity's own outcomes, newest first; `notices`
/// the module's own, read for the window of `history`'s length.
#[must_use]
pub fn of(history: &[Value], notices: &Notices) -> Value {
    let rounds = u64::try_from(history.len()).unwrap_or(u64::MAX);
    let expired = notices.expired_within(rounds);
    // "Highest kept" is a charge the ledger booked, never one an owed payout still awaits.
    let (kept, highest) = notices.kept_within(rounds);
    let mut count = BTreeMap::<&str, u64>::new();
    let (mut fees, mut boost) = (0_i64, 0_i64);
    let (mut earned, mut offers) = (BTreeMap::new(), BTreeMap::new());
    for outcome in history {
        let hands = outcome["hands"].as_array().map_or(&[][..], Vec::as_slice);
        // Each split adds one hand to the round's one.
        *count.entry("splits").or_default() +=
            u64::try_from(hands.len().saturating_sub(1)).unwrap_or(u64::MAX);
        let mut add =
            |field: &'static str, yes: bool| *count.entry(field).or_default() += u64::from(yes);
        for hand in hands {
            // A hand's ending is read from its settled money (`base_gross` against `stake`).
            let (stake, gross) = (int(&hand["stake"]), int(&hand["base_gross"]));
            add("hands", true);
            add("wins", gross > stake);
            add("pushes", gross == stake);
            add("losses", gross < stake);
            add("naturals", hand["natural"] == true);
            add("busts", int(&hand["total"]) > 21);
            add("doubles", hand["doubled"] == true);
            let paid = int(&hand["boost"]);
            add("covered_wins", paid > 0);
            boost += paid.max(0);
        }
        add("insurance_taken", outcome["insurance"].is_object());
        add("insurance_won", int(&outcome["insurance"]["gross"]) > 0);
        add("redeemed", outcome["consumed"].is_object());
        fees += int(&outcome["fee"]);
        if let Some(multiplier) = outcome["earned"]["multiplier"].as_u64() {
            *earned.entry(multiplier).or_default() += 1;
        }
        let top = outcome["offer"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .max();
        if let Some(top) = top {
            *offers.entry(top).or_default() += 1;
        }
    }
    let n = |field: &str| count.get(field).copied().unwrap_or_default();
    json!({
        "rounds": history.len(),
        "spins": history.len(),
        "hands": n("hands"),
        "wins": n("wins"),
        "losses": n("losses"),
        "pushes": n("pushes"),
        "naturals": n("naturals"),
        "busts": n("busts"),
        "doubles": n("doubles"),
        "splits": n("splits"),
        "insurance": {"taken": n("insurance_taken"), "won": n("insurance_won")},
        "fees": fees,
        "charges": {
            "earned": by_multiplier(&earned),
            "redeemed": n("redeemed"),
            "expired": expired,
            "kept": kept,
            "highest": highest,
        },
        "covered": {"wins": n("covered_wins"), "boost": boost},
        "offers": by_multiplier(&offers),
        "note": NOTE,
    })
}
