//! Blackjack's action vocabulary (BJ ADR 0001) and what a native table on its turn offers.
//! [`Action`] is the one mapping between the wire words of `decide` and the crate's
//! `blackjack::rules::Decision` (typed-decisions handoff): `cash_out` is not in it, so it is
//! never offered and a `decide` of it is refused `not_offered`. Every eligibility is the
//! crate's `Table::can_decide` and every stake the crate's `economy::contingent`; this file
//! decides no rule.
use super::stage::money;
use crate::decide::{Offer, TableAction};
use craps_terminal::blackjack::{
    economy::contingent,
    rules::{Decision, Money, Phase, Table, SEATS},
};

/// A decision word of Blackjack's vocabulary.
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
    /// The vocabulary in the decision bar's order.
    pub const ALL: [Self; 6] = [
        Self::Hit,
        Self::Stand,
        Self::Double,
        Self::Split,
        Self::Insurance,
        Self::NoInsurance,
    ];

    /// The one mapping table: word, key, displayed label and native decision.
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
    pub const fn key(self) -> char {
        self.row().1
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        self.row().2
    }

    /// The native decision `Wallet::decide_blackjack` and `Table::decide` take.
    #[must_use]
    pub const fn decision(self) -> Decision {
        self.row().3
    }

    /// The action a `decide` names, if it is a word of the vocabulary.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.word() == word)
    }

    /// Whether the action is the table-wide insurance question rather than a hand's.
    #[must_use]
    pub const fn table_wide(self) -> bool {
        matches!(self, Self::Insurance | Self::NoInsurance)
    }

    /// `TableInfo.actions`.
    #[must_use]
    pub fn table_actions() -> Vec<TableAction> {
        Self::ALL
            .into_iter()
            .map(|action| TableAction {
                id: action.word().into(),
                key: action.key(),
                label: action.label().into(),
                phases: vec!["deciding".into()],
            })
            .collect()
    }
}

/// Each spot's hands in play order, by their creation numbers (BJ ADR 0001: `hand-N/M`, M
/// fixed at a hand's creation; the crate inserts a split hand after its parent).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HandIds {
    spots: [Vec<u8>; SEATS],
}

impl HandIds {
    /// The IDs after the deal: hand 1 at every spot that holds a hand.
    #[must_use]
    pub fn dealt(table: &Table) -> Self {
        Self {
            spots: std::array::from_fn(|seat| {
                (1..=table.seats[seat].hands.len())
                    .map(|n| u8::try_from(n).unwrap_or(u8::MAX))
                    .collect()
            }),
        }
    }

    /// The hand at play index `hand` of spot `seat` was split: the new hand, the spot's
    /// next creation number, follows it.
    pub fn split(&mut self, seat: usize, hand: usize) {
        if let Some(spot) = self.spots.get_mut(seat) {
            let next = u8::try_from(spot.len() + 1).unwrap_or(u8::MAX);
            spot.insert((hand + 1).min(spot.len()), next);
        }
    }

    /// The public ID of the hand at play index `hand` of spot `seat`.
    #[must_use]
    pub fn target(&self, seat: usize, hand: usize) -> Option<String> {
        let created = self.spots.get(seat)?.get(hand)?;
        Some(format!("hand-{}/{created}", seat + 1))
    }

    /// The spot and play index of a public hand ID.
    #[must_use]
    pub fn locate(&self, target: &str) -> Option<(usize, usize)> {
        let (spot, created) = target.strip_prefix("hand-")?.split_once('/')?;
        let seat = spot.parse::<usize>().ok()?.checked_sub(1)?;
        let created = created.parse::<u8>().ok()?;
        let hand = self.spots.get(seat)?.iter().position(|m| *m == created)?;
        Some((seat, hand))
    }
}

/// The reason a decision the crate refuses is not available, when no other applies.
const NOT_AVAILABLE: &str = "Not available for this hand";

/// What the round's side bets won at the opening: credited at settlement, not before
/// (grill Q243), so never spendable on this round's decisions.
fn pending_side_wins(table: &Table) -> Money {
    table
        .settlements
        .iter()
        .filter(|result| result.hand.is_none() && result.label != "Insurance")
        .map(|result| result.gross)
        .sum()
}

/// "Needs 5.00; available 3.50", and why a pending side win did not cover it (Q243).
fn shortfall(table: &Table, lead: &str, stake: Money) -> String {
    let mut words = format!("{lead}{}; available {}", money(stake), money(table.balance));
    if stake <= table.balance + pending_side_wins(table) {
        words.push_str(" · side-bet wins are paid at settlement");
    }
    words
}

/// Why `decision` cannot be taken on `table` now, or `None` when it can (grill Q103, F11).
/// Whether is the crate's `can_decide`; the module only words why, from public facts, in a
/// fixed order: the hand's shape, the four-hand limit, the balance, then the economy's
/// priced `room` for the decision's contingent stake. The wording is tested exhaustively
/// against `can_decide`; anything else the crate refuses reads "Not available for this hand".
#[must_use]
pub fn reason(table: &Table, decision: Decision, room: Option<Money>) -> Option<String> {
    let stake = contingent(table, decision).map(|(stake, _)| stake);
    if table.can_decide(decision).is_ok() {
        return match (stake, room) {
            (Some(stake), Some(room)) if stake > room => {
                Some(format!("The economy's priced room is {}", money(room)))
            }
            _ => None,
        };
    }
    let why = match (table.phase, decision) {
        (Phase::Insurance, Decision::Insure) => {
            let total = table.seats.iter().map(|seat| seat.stakes[0] / 2).sum();
            Some(shortfall(table, "Insurance needs ", stake.unwrap_or(total)))
        }
        (Phase::Player, Decision::Double | Decision::Split) => table
            .turn
            .and_then(|(seat, hand)| Some((&table.seats[seat], table.seats[seat].hands.get(hand)?)))
            .map(|(seat, hand)| {
                let pair = hand.cards.len() == 2
                    && hand.cards[0].rank.min(10) == hand.cards[1].rank.min(10);
                if decision == Decision::Double && hand.cards.len() != 2 {
                    "Double needs two cards".to_owned()
                } else if decision == Decision::Split && !pair {
                    "Split needs two cards of the same value".to_owned()
                } else if decision == Decision::Split && seat.hands.len() >= table.max_hands {
                    "A spot holds at most four hands".to_owned()
                } else if hand.stake > table.balance {
                    shortfall(table, "Needs ", stake.unwrap_or(hand.stake))
                } else {
                    NOT_AVAILABLE.to_owned()
                }
            }),
        _ => None,
    };
    Some(why.unwrap_or_else(|| NOT_AVAILABLE.to_owned()))
}

/// What `table` offers now: on a hand's turn, its actions targeted at that hand; at the
/// insurance question, insurance and no insurance for the whole table; otherwise nothing.
/// A decision the rules allow but the table's balance cannot fund is offered `unavailable`.
/// The table is read with its balance lifted for the rule check and restored at once.
#[must_use]
pub fn offers(table: &mut Table, ids: &HandIds) -> Vec<Offer> {
    let target = match table.phase {
        Phase::Insurance => None,
        Phase::Player => match table.turn.and_then(|(s, h)| ids.target(s, h)) {
            Some(target) => Some(target),
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    Action::ALL
        .into_iter()
        .filter(|action| action.table_wide() == target.is_none())
        .filter_map(|action| {
            let decision = action.decision();
            let funded = table.can_decide(decision).is_ok();
            let allowed = funded || lifted(table, |t| t.can_decide(decision).is_ok());
            allowed.then(|| Offer {
                action: action.word().into(),
                label: action.label().into(),
                key: action.key(),
                target: target.clone(),
                stake: contingent(table, decision).map(|(stake, _)| stake),
                room: None,
                unavailable: (!funded).then(|| reason(table, decision, None)).flatten(),
            })
        })
        .collect()
}

/// `check` of `table` as if its balance were unbounded: the rule alone, without funding.
fn lifted(table: &mut Table, check: impl FnOnce(&Table) -> bool) -> bool {
    let balance = table.balance;
    table.balance = Money::MAX / 4;
    let allowed = check(table);
    table.balance = balance;
    allowed
}
