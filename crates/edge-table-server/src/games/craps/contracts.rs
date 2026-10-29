//! Craps' contract target IDs (seam Q112, ADR 0006), from the roster templates
//! ([`super::roster::templates`]):
//!
//! - a wager with no point keeps its roster ID (`Bet::target_id`): a fresh Come is
//!   `craps.come`, a riding Place to Win 6 is `craps.win.6`;
//! - an established Pass Line or Don't Pass keeps its roster ID (its point is the table's);
//! - a travelled Come or Don't Come is `<roster id>.<point>`, and further identical
//!   contracts on the same number take an ordinal by wager ID (acceptance order),
//!   `<roster id>.<point>.<ordinal>` from 2. Identical contracts on one number resolve on
//!   the same roll, so an ordinal never renames a contract that stays;
//! - the odds behind any established contract are `<contract>.odds`.
//!
//! The IDs are a pure function of the layout the rule crate keeps (`DemoTable::wagers`).
use craps_terminal::craps::demo::{Bet, DemoTable, Wager, POINTS};
use std::collections::BTreeMap;

/// The suffix of an odds target.
pub const ODDS_SUFFIX: &str = ".odds";

/// What a target ID names on the current layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetRef {
    /// A wager on the layout, by the rule crate's wager ID.
    Wager(u64),
    /// The odds behind the established contract with this wager ID.
    Odds(u64),
    /// A roster target with nothing on it yet.
    Bet(Bet),
    /// A My Numbers bundle for this total: not a wager (the roster's `bundles`).
    Bundle(u8),
}

/// The odds target behind `contract`.
#[must_use]
pub fn odds_target(contract: &str) -> String {
    format!("{contract}{ODDS_SUFFIX}")
}

/// Every wager's target ID, by wager ID.
#[must_use]
pub fn target_ids(table: &DemoTable) -> BTreeMap<u64, String> {
    let mut seen: BTreeMap<(Bet, u8), u32> = BTreeMap::new();
    let mut wagers: Vec<&Wager> = table.wagers().iter().collect();
    wagers.sort_by_key(|w| w.id);
    wagers
        .into_iter()
        .map(|w| {
            let base = w.bet.target_id();
            let id = match (w.bet, w.point) {
                (Bet::Come | Bet::DontCome, Some(point)) => {
                    let ordinal = seen.entry((w.bet, point)).or_insert(0);
                    *ordinal += 1;
                    if *ordinal == 1 {
                        format!("{base}.{point}")
                    } else {
                        format!("{base}.{point}.{ordinal}")
                    }
                }
                _ => base,
            };
            (w.id, id)
        })
        .collect()
}

/// Whether `target` is a well-formed odds ID: `<contract>.odds` where `<contract>` is a line
/// roster ID (`craps.pass`, `craps.come`, ...) or a travelled Come or Don't Come's ID as
/// [`target_ids`] writes it (`<roster id>.<point>`, `<roster id>.<point>.<ordinal>` from 2).
/// Whether the layout holds that contract is [`resolve`]'s question.
#[must_use]
pub fn names_odds(target: &str) -> bool {
    let Some(contract) = target.strip_suffix(ODDS_SUFFIX) else {
        return false;
    };
    Bet::all().into_iter().filter(|bet| bet.line()).any(|bet| {
        let base = bet.target_id();
        if contract == base {
            return true;
        }
        if !matches!(bet, Bet::Come | Bet::DontCome) {
            return false;
        }
        let Some(rest) = contract
            .strip_prefix(base.as_str())
            .and_then(|rest| rest.strip_prefix('.'))
        else {
            return false;
        };
        let (point, ordinal) = rest
            .split_once('.')
            .map_or((rest, None), |(p, o)| (p, Some(o)));
        let point_ok = POINTS.iter().any(|p| p.to_string() == point);
        let ordinal_ok = ordinal.is_none_or(|text| {
            text.parse::<u32>()
                .is_ok_and(|n| n >= 2 && n.to_string() == text)
        });
        point_ok && ordinal_ok
    })
}

/// Whether `wager` is an established contract, which can hold odds.
#[must_use]
pub fn established(wager: &Wager) -> bool {
    wager.bet.line() && wager.point.is_some()
}

/// What `target` names on `table`: a wager, the odds behind an established contract, or a
/// roster target with nothing on it. `None` when the table has no such target.
#[must_use]
pub fn resolve(table: &DemoTable, target: &str) -> Option<TargetRef> {
    if let Some(total) = super::roster::bundle(target) {
        return Some(TargetRef::Bundle(total));
    }
    let ids = target_ids(table);
    let wager_named = |name: &str| {
        ids.iter()
            .find(|(_, id)| id.as_str() == name)
            .map(|(wager, _)| *wager)
    };
    if let Some(contract) = target.strip_suffix(ODDS_SUFFIX) {
        let id = wager_named(contract)?;
        let wager = table.wagers().iter().find(|w| w.id == id)?;
        return established(wager).then_some(TargetRef::Odds(id));
    }
    if let Some(id) = wager_named(target) {
        return Some(TargetRef::Wager(id));
    }
    super::roster::bet(target).map(TargetRef::Bet)
}
