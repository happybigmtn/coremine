//! Refusal codes (grill Q54, Q55, C6): the boosted table's vocabulary for agents, with
//! EDGE's own text. The crate refuses with strings; a code is named only after the crate has
//! refused, by asking the crate's public predicates in the order of the method that refused.
//! No crate string is forwarded, even in a detail field (Q11).
//!
//! Where the crate keeps a rule behind a literal (the late-shoe Pair cap), the module asks the
//! crate itself: [`accepts`] puts a probe book on the table and calls `Table::eligibility`
//! with the balance set aside, then restores the table.
use crate::protocol::Refusal;
use craps_terminal::boosted_baccarat::rules::{Bet, Rules, Table};
use std::collections::BTreeMap;

/// A book in the crate's terms: each target's stake in atomic units.
pub type Stakes = BTreeMap<Bet, i64>;

/// Why an edit changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// The stake would pass the target's maximum.
    TargetLimit {
        bet: Bet,
        limit: i64,
    },
    /// Not a whole chip, or below the minimum.
    BelowStep {
        step: i64,
    },
    /// The chip (or the whole book) and its fee are more than the balance.
    InsufficientBalance {
        balance: i64,
        whole_book: bool,
    },
    /// Late in the shoe, a Pair may hold at most a share of the main book.
    PairLateShoe {
        bet: Bet,
        cap: i64,
    },
    /// Late in the shoe, taking this off the main book would leave a Pair over its cap.
    PairDependent {
        bet: Bet,
    },
    NothingOnTarget {
        bet: Bet,
    },
    NothingToUndo,
    EmptyBook,
    BookNotEmpty,
    NoPreviousBook,
    BetsClosed,
    ChipUnavailable,
    NotAtThisTable,
    /// The shared grammar's code for an ID that is not on the roster.
    UnknownTarget,
}

impl Code {
    /// The stable rule name the refusal reply carries.
    #[must_use]
    pub fn rule(self) -> &'static str {
        match self {
            Self::TargetLimit { .. } => "target_limit",
            Self::BelowStep { .. } => "below_step",
            Self::InsufficientBalance { .. } => "insufficient_balance",
            Self::PairLateShoe { .. } => "pair_late_shoe",
            Self::PairDependent { .. } => "pair_dependent",
            Self::NothingOnTarget { .. } => "nothing_on_target",
            Self::NothingToUndo => "nothing_to_undo",
            Self::EmptyBook => "empty_book",
            Self::BookNotEmpty => "book_not_empty",
            Self::NoPreviousBook => "no_previous_book",
            Self::BetsClosed => "bets_closed",
            Self::ChipUnavailable => "chip_unavailable",
            Self::NotAtThisTable => "not_at_this_table",
            Self::UnknownTarget => "unknown_target",
        }
    }

    /// The amount the refusal ran into, when it has one.
    #[must_use]
    pub fn live_limit(self) -> Option<i64> {
        match self {
            Self::TargetLimit { limit, .. } => Some(limit),
            Self::PairLateShoe { cap, .. } => Some(cap),
            Self::BelowStep { step } => Some(step),
            Self::InsufficientBalance { balance, .. } => Some(balance),
            _ => None,
        }
    }

    /// EDGE's words for the refusal; amounts are written in the ledger's unit without a sign.
    #[must_use]
    pub fn text(self, rules: &Rules) -> String {
        match self {
            Self::TargetLimit { bet, limit } => {
                format!("{} takes at most {}", bet.name(), amount(limit))
            }
            Self::BelowStep { step } => {
                format!("Stakes are whole chips of at least {}", amount(step))
            }
            Self::InsufficientBalance {
                whole_book: false, ..
            } => format!(
                "The chip and its {}% fee are more than the balance",
                100 / rules.fee_divisor.max(1)
            ),
            Self::InsufficientBalance {
                whole_book: true, ..
            } => "The whole book and its fees are more than the balance".into(),
            Self::PairLateShoe { bet, cap } => format!(
                "Late in the shoe, {} may hold at most a fifth of Player, Banker and Tie: {} now",
                bet.name(),
                amount(cap)
            ),
            Self::PairDependent { bet } => format!(
                "Late in the shoe, take chips off the Pairs before taking them off {}",
                bet.name()
            ),
            Self::NothingOnTarget { bet } => format!("No chips on {}", bet.name()),
            Self::NothingToUndo => "No edit to undo".into(),
            Self::EmptyBook => "The book is empty".into(),
            Self::BookNotEmpty => "Clear the book before rebetting".into(),
            Self::NoPreviousBook => "No previous book to rebet".into(),
            Self::BetsClosed => "Bets are closed".into(),
            Self::ChipUnavailable => "That chip is not offered at this table".into(),
            Self::NotAtThisTable => "Neighbour bets are not offered at this table".into(),
            Self::UnknownTarget => "No such target at this table".into(),
        }
    }

    /// The refusal reply.
    #[must_use]
    pub fn refusal(self, rules: &Rules) -> Refusal {
        Refusal::new(self.rule(), self.text(rules), self.live_limit())
    }
}

/// `atomic` written as whole units and hundredths, thousands grouped: `200000` is `2,000.00`.
#[must_use]
pub fn amount(atomic: i64) -> String {
    let sign = if atomic < 0 { "-" } else { "" };
    let atomic = atomic.unsigned_abs();
    let whole = (atomic / 100).to_string();
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{sign}{grouped}.{:02}", atomic % 100)
}

/// The smallest chip: the crate's whole-chip step.
#[must_use]
pub fn step(rules: &Rules) -> i64 {
    rules.chips.iter().copied().min().unwrap_or(1).max(1)
}

/// Whether the crate's `eligibility` accepts `amount` on `bet` over the probe `book`, the
/// balance set aside. The table is restored before this returns.
pub fn accepts(table: &mut Table, book: &Stakes, bet: Bet, amount: i64) -> bool {
    let saved_book = std::mem::replace(&mut table.book, book.clone());
    let saved_balance = std::mem::replace(&mut table.balance, i64::MAX / 4);
    let accepted = table.eligibility(bet, amount).is_ok();
    table.book = saved_book;
    table.balance = saved_balance;
    accepted
}

/// The most the crate lets `bet` take over the probe `book`, the balance set aside, in whole
/// steps. The crate's bounds on a placement are all upper bounds, so a search finds it.
pub fn room(table: &mut Table, book: &Stakes, bet: Bet) -> i64 {
    let step = step(table.rules);
    let (mut low, mut high) = (0, table.rules.max(bet) / step);
    while low < high {
        let mid = (low + high + 1) / 2;
        if accepts(table, book, bet, mid * step) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low * step
}

/// Whether the crate's late-shoe Pair rule is in force: the crate refuses a single step on a
/// Pair over an empty book only when it is.
pub fn late_shoe(table: &mut Table) -> bool {
    let step = step(table.rules);
    !accepts(table, &Stakes::new(), Bet::PlayerPair, step)
}

/// Names a refused `Table::place(bet, amount)` in `eligibility`'s order: step and limit, then
/// the chip and its fee against the balance, then the late-shoe Pair.
pub fn name_place(table: &mut Table, bet: Bet, amount: i64) -> Code {
    let book = table.book.clone();
    let current = book.get(&bet).copied().unwrap_or(0);
    let cap = current + room(table, &book, bet);
    name_place_with_cap(table, bet, amount, cap)
}

/// The same ordered classifier for a read-only native preview. The caller obtains `cap`
/// from native eligibility; it matters only after the step, limit and funds checks pass.
pub(super) fn name_place_with_cap(table: &Table, bet: Bet, amount: i64, cap: i64) -> Code {
    let rules = table.rules;
    let current = table.book.get(&bet).copied().unwrap_or(0);
    let stake = current + amount;
    if amount <= 0 || !rules.stake_allowed(bet, stake) {
        return if stake > rules.max(bet) {
            Code::TargetLimit {
                bet,
                limit: rules.max(bet),
            }
        } else {
            Code::BelowStep { step: step(rules) }
        };
    }
    if amount + rules.fee(amount) > table.balance {
        return Code::InsufficientBalance {
            balance: table.balance,
            whole_book: false,
        };
    }
    Code::PairLateShoe { bet, cap }
}

/// Names a refused `Table::remove(bet, _)`: the crate refuses a removal only for the late-shoe
/// dependency of the Pairs on the main book.
#[must_use]
pub fn name_remove(bet: Bet) -> Code {
    Code::PairDependent { bet }
}

/// Names a refused `add_book(added)` (double, rebet, a favourite) in its order: an empty book
/// (`empty`), then the whole book and its fees against the balance, then the first target in
/// `Bet` order over its limit or over the late-shoe Pair cap.
pub fn name_add_book(table: &mut Table, added: &Stakes, empty: Code) -> Code {
    let rules = table.rules;
    if added.is_empty() {
        return empty;
    }
    let cost: i64 = added.values().map(|s| s + rules.fee(*s)).sum();
    if cost > table.balance {
        return Code::InsufficientBalance {
            balance: table.balance,
            whole_book: true,
        };
    }
    let mut candidate = table.book.clone();
    for (bet, stake) in added {
        *candidate.entry(*bet).or_default() += stake;
    }
    for bet in Bet::ALL {
        let Some(stake) = candidate.get(&bet).copied() else {
            continue;
        };
        if stake > rules.max(bet) {
            return Code::TargetLimit {
                bet,
                limit: rules.max(bet),
            };
        }
        if bet.pair() {
            let mut rest = candidate.clone();
            rest.remove(&bet);
            if !accepts(table, &rest, bet, stake) {
                return Code::PairLateShoe {
                    bet,
                    cap: room(table, &rest, bet),
                };
            }
        }
    }
    // The crate refused for none of its stated reasons; the nearest is its last check.
    let bet = candidate.keys().next().copied().unwrap_or(Bet::Player);
    Code::TargetLimit {
        bet,
        limit: rules.max(bet),
    }
}
