//! Craps' public game state (craps grill Q33–Q34): the point, the contracts with their
//! odds, the toggles, the unavailable targets, the net per total and the roll history, all
//! read from the rule crate's `DemoTable` and the seat's locks. Replaced whole after every
//! edit and roll (ADR 0004); the browser draws it and derives nothing.
use super::{book::CrapsTable, contracts};
use craps_terminal::craps::{
    app::number_bets,
    demo::{odds_ratio, Bet, Money},
};
use serde::Serialize;
use std::collections::BTreeMap;

/// The whole game state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameState {
    /// The table's point, or none on the come-out.
    pub point: Option<u8>,
    /// Rolls since the table opened.
    pub rolls: usize,
    pub toggles: Toggles,
    /// Every established line contract, in wager order.
    pub contracts: Vec<Contract>,
    /// Targets that cannot be placed now, with the rule crate's reason.
    pub unavailable: BTreeMap<String, String>,
    /// The layout's net for each total 2..=12 (`DemoTable::net_for`).
    pub numbers: BTreeMap<u8, Money>,
    /// The spots a bet on each total 2..=12 places a chip on, for the phase
    /// (`craps::app::number_bets`): what My Numbers lights on hover and what a bundle places.
    pub bundles: BTreeMap<u8, Vec<String>>,
    /// The last rolls, oldest first (at most 100, as the rule crate keeps).
    pub history: Vec<[u8; 2]>,
    /// The last drawn roll and its kind, read against the point it was rolled on (the
    /// statistics' source, craps CR-13); none before the first roll.
    pub last_roll: Option<LastRoll>,
    /// Why the table cannot be left now ([`CrapsTable::obligation`]), or none: the browser's
    /// lobby link names it (seam S9).
    pub obligation: Option<String>,
    /// A payout the economy has not settled yet (craps CR-19): a Roll with nothing on the
    /// layout retries it, so the browser's ROLL commits an empty layout while this is set.
    pub owed: bool,
}

/// A drawn roll as the table read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LastRoll {
    pub dice: [u8; 2],
    pub total: u8,
    pub kind: super::roll::RollKind,
}

/// The table toggles (all off until Craps' toggles ticket wires `decide`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Toggles {
    pub off_next_roll: bool,
    pub off_come_out: bool,
    pub keep_winners: bool,
}

/// One established contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Contract {
    pub target: String,
    /// The roster target it was placed on.
    pub bet: String,
    pub stake: Money,
    pub point: u8,
    /// Contracts work on every roll; off toggles affect only place, lay and hardways.
    pub working: bool,
    pub locked: bool,
    pub odds: Odds,
}

/// The odds behind a contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Odds {
    pub target: String,
    pub placed: Money,
    /// The 1x cap: the contract's base stake.
    pub max: Money,
    /// True odds on the contract's point, as the felt prints them.
    pub ratio: String,
    pub locked: bool,
}

impl CrapsTable {
    /// The public game state.
    #[must_use]
    pub fn game_state(&self) -> GameState {
        let table = self.table();
        let seat = self.seat();
        let ids = contracts::target_ids(table);
        let contracts = table
            .wagers()
            .iter()
            .filter(|w| contracts::established(w))
            .filter_map(|w| {
                let target = ids.get(&w.id)?.clone();
                let point = w.point?;
                let (n, d) = odds_ratio(point, w.bet.dark());
                Some(Contract {
                    odds: Odds {
                        target: contracts::odds_target(&target),
                        placed: w.odds,
                        max: w.odds_limit(),
                        ratio: format!("{n}:{d}"),
                        locked: seat.odds_locked(w.id),
                    },
                    target,
                    bet: w.bet.target_id(),
                    stake: w.stake,
                    point,
                    working: true,
                    locked: seat.is_locked(w.id),
                })
            })
            .collect();
        GameState {
            point: table.point,
            rolls: table.rolls,
            toggles: Toggles {
                off_next_roll: table.off_next,
                off_come_out: table.off_come_out,
                keep_winners: table.keep_winners,
            },
            contracts,
            unavailable: Bet::all()
                .into_iter()
                .filter_map(|bet| {
                    table
                        .availability(bet)
                        .err()
                        .map(|reason| (bet.target_id(), reason))
                })
                .collect(),
            numbers: (2..=12)
                .map(|total| (total, table.net_for(total)))
                .collect(),
            bundles: (2..=12)
                .map(|total| {
                    let spots = number_bets(total, table.point, false);
                    (total, spots.into_iter().map(Bet::target_id).collect())
                })
                .collect(),
            history: table.history.clone(),
            last_roll: self.last_roll,
            obligation: self.obligation(),
            owed: seat.owes(),
        }
    }

    /// Why the table cannot be left now: a payout the economy has not settled yet (craps
    /// CR-19), then its open contracts, named in one line, or `None` when nothing is pending
    /// (ADR 0006, craps grill Q54).
    #[must_use]
    pub fn obligation(&self) -> Option<String> {
        let owed = self.owed_obligation();
        let open = self.open_obligation();
        match (owed, open) {
            (Some(owed), Some(open)) => Some(format!("{owed}; {open}")),
            (owed, open) => owed.or(open),
        }
    }

    /// The owed payouts, named by the wagers they pay.
    fn owed_obligation(&self) -> Option<String> {
        if !self.seat().owes() {
            return None;
        }
        let labels: Vec<String> = self
            .owed
            .values()
            .flat_map(|owed| owed.labels.iter().cloned())
            .collect();
        let books = self.owed.len().max(1);
        let on = if labels.is_empty() {
            "the last roll".to_owned()
        } else {
            labels.join(", ")
        };
        Some(if books == 1 {
            format!("Payout owed on {on} — press Roll to collect it")
        } else {
            format!("Payouts owed on {on} — press Roll to collect them")
        })
    }

    fn open_obligation(&self) -> Option<String> {
        let open: Vec<String> = self
            .table()
            .wagers()
            .iter()
            .filter(|w| self.seat().is_locked(w.id))
            .filter_map(|w| Some(format!("{} on {}", w.bet.label(), w.point?)))
            .collect();
        match open.as_slice() {
            [] => None,
            [one] => Some(format!(
                "{} — roll until it resolves",
                one.replacen(" on ", " working on ", 1)
            )),
            many => Some(format!("{} — roll until they resolve", many.join(", "))),
        }
    }
}
