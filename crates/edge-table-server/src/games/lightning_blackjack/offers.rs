//! The six decision words wrap the crate's own `can_decide` and `contingent` checks.
//! The module supplies the wallet's current available balance on `table.balance` and its
//! priced contingent room. No browser or protocol consumer decides eligibility.
use crate::decide::{Offer, TableAction};
use craps_terminal::blackjack::{
    economy::contingent,
    rules::{Decision, Money, Phase, Table},
};
use serde_json::{Map, Value};

use super::refusals::amount;

/// Leyden's action vocabulary (ADR 0001); Cash Out is never in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Hit,
    Stand,
    Double,
    Split,
    Insurance,
    NoInsurance,
}

impl Action {
    pub const ALL: [Self; 6] = [
        Self::Hit,
        Self::Stand,
        Self::Double,
        Self::Split,
        Self::Insurance,
        Self::NoInsurance,
    ];

    const fn row(self) -> (&'static str, char, &'static str, Decision) {
        match self {
            Self::Hit => ("hit", 'h', "HIT", Decision::Hit),
            Self::Stand => ("stand", 's', "STAND", Decision::Stand),
            Self::Double => ("double", 'd', "DOUBLE", Decision::Double),
            Self::Split => ("split", 'p', "SPLIT", Decision::Split),
            Self::Insurance => ("insurance", 'y', "INSURANCE", Decision::Insure),
            Self::NoInsurance => (
                "no_insurance",
                'n',
                "NO INSURANCE",
                Decision::DeclineInsurance,
            ),
        }
    }

    #[must_use]
    pub const fn word(self) -> &'static str {
        self.row().0
    }

    #[must_use]
    pub const fn decision(self) -> Decision {
        self.row().3
    }

    /// The action for a native decision; Cash Out has none (never offered here).
    #[must_use]
    pub fn from_decision(decision: Decision) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|action| action.decision() == decision)
    }

    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.word() == word)
    }

    #[must_use]
    pub const fn table_wide(self) -> bool {
        matches!(self, Self::Insurance | Self::NoInsurance)
    }

    #[must_use]
    pub fn table_actions() -> Vec<TableAction> {
        Self::ALL
            .into_iter()
            .map(|action| TableAction {
                id: action.word().into(),
                key: action.row().1,
                label: action.row().2.into(),
                phases: vec!["deciding".into()],
            })
            .collect()
    }
}

fn relevant(table: &Table, action: Action) -> bool {
    match table.phase {
        Phase::Insurance => action.table_wide(),
        Phase::Player => !action.table_wide() && table.turn.is_some(),
        _ => false,
    }
}

/// Checks the native rule with funding lifted, restoring the table before returning.
fn allowed(table: &mut Table, action: Action) -> Result<(), String> {
    let balance = table.balance;
    table.balance = Money::MAX / 4;
    let result = table.can_decide(action.decision());
    table.balance = balance;
    result
}

/// Why the rules withhold `action` from the hand on its turn, in EDGE's words, named from the
/// table's public fields after the crate refused it (grill Q134): the crate decides, this only
/// names its refusal, so no crate string reaches the stream (Q13).
fn withheld(table: &Table, action: Action) -> String {
    let Some((seat, index)) = table.turn else {
        return "Not your turn".into();
    };
    let seat = &table.seats[seat];
    let hand = &seat.hands[index];
    match action {
        Action::Double if hand.from_split && !table.double_after_split => {
            "No double after a split".into()
        }
        Action::Double => "Double on your first two cards only".into(),
        Action::Split if seat.hands.len() >= table.max_hands => "One split per hand".into(),
        Action::Split if hand.cards.len() != 2 => "Split on your first two cards only".into(),
        Action::Split => "Split needs two cards of the same value".into(),
        _ => "Not offered at this moment".into(),
    }
}

/// Why the balance or the book's priced room cannot fund `action`: what it needs and what is
/// available (the smaller of the two), each in the table's unit (spec story 44, Q242).
fn funding(table: &Table, action: Action, room: i64) -> Option<String> {
    let needed = contingent(table, action.decision()).map(|(amount, _)| amount);
    let short = |needed: i64, available: i64| {
        let (needed, available) = (amount(needed), amount(available.max(0)));
        match action {
            Action::Insurance => format!("Insurance needs {needed}; available {available}"),
            _ => format!("Needs {needed}; available {available}"),
        }
    };
    if let Some(needed) = needed {
        if needed > room || needed > table.balance {
            return Some(short(needed, room.min(table.balance)));
        }
    }
    table
        .can_decide(action.decision())
        .err()
        .map(|_| short(needed.unwrap_or_default(), table.balance))
}

/// The rule-eligible actions now, including disabled actions when funding is insufficient.
/// Hand creation IDs remain their play indexes because the configured table allows one split.
#[must_use]
pub fn offers(table: &mut Table, room: i64) -> Vec<Offer> {
    let mut offers = Vec::new();
    for action in Action::ALL {
        if relevant(table, action) && allowed(table, action).is_ok() {
            let stake = contingent(table, action.decision()).map(|(amount, _)| amount);
            offers.push(Offer {
                action: action.word().into(),
                label: action.row().2.into(),
                key: action.row().1,
                target: if action.table_wide() {
                    None
                } else {
                    table.turn.map(|(_, hand)| format!("hand-1/{}", hand + 1))
                },
                stake,
                room: stake.map(|_| room),
                unavailable: funding(table, action, room),
            });
        }
    }
    offers
}

/// The native refusal for each disabled decision, including rules that do not produce offers.
#[must_use]
pub fn unavailable(table: &mut Table, room: i64) -> Value {
    let mut reasons = Map::new();
    for action in Action::ALL {
        if relevant(table, action) {
            let reason = match allowed(table, action) {
                Err(_) => Some(withheld(table, action)),
                Ok(()) => funding(table, action, room),
            };
            if let Some(reason) = reason {
                reasons.insert(action.word().into(), Value::String(reason));
            }
        }
    }
    Value::Object(reasons)
}

/// What each paid decision relevant now would add to the hand, by action word: the crate's own
/// contingent stake (Double and Split the hand's stake, Insurance half the Main), never a fee.
/// The browser prints it at the decision ("+5.00, no fee", "Insurance 2:1 · costs 2.50"; brief
/// §4 Decisions) instead of deriving it from a hand's stake (ADR 0001).
#[must_use]
pub fn adds(table: &Table) -> Value {
    let mut adds = Map::new();
    for action in Action::ALL {
        if relevant(table, action) {
            if let Some((amount, _)) = contingent(table, action.decision()) {
                adds.insert(action.word().into(), Value::from(amount));
            }
        }
    }
    Value::Object(adds)
}
