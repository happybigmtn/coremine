//! The table's refusal codes (grill log Q133) and EDGE's words for them. The rule crate
//! decides every refusal; the module names it afterwards from the public predicates in
//! [`crate::games::lightning_blackjack::book`] (Q134), so no crate string ("Wager maximum
//! exceeded", the terminal's fee and limit messages) ever reaches the stream (Q13).
//!
//! A DEAL can also be refused for the account's sake ([`RoundRefusal`], ADR 0002): another
//! session's hand is open, the last hand's payout is owed, or its kept charge changed since
//! the book was shown. `not_offered`, `room_exceeded` and
//! `commit_in_flight` are the seam's own (S4).
use super::module::NAME;
use crate::{backend::BackendRefusal, protocol::Refusal};

/// Why an edit of the book changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookRefusal {
    /// The Main and its equal fee do not fit what is left to place: `needed` is the edit's
    /// stake plus fee, `available` the balance before it.
    InsufficientBalance {
        added: i64,
        needed: i64,
        available: i64,
    },
    /// The Main would pass its maximum.
    TargetLimit {
        limit: i64,
    },
    /// A placement below the table's smallest chip, or not in whole chips (a favourite of an
    /// odd amount).
    BelowMinimum {
        minimum: i64,
    },
    NothingOnTarget,
    NothingToUndo,
    EmptyBook,
    BookNotEmpty,
    NoPreviousBook,
    BetsClosed,
    ChipUnavailable {
        value: i64,
    },
    /// A target, bundle or outcome another table has.
    NotAtThisTable,
    /// The crate refused an edit no predicate names: a gap the property test would catch.
    Unnamed,
}

impl BookRefusal {
    /// The stable code a refusal reply carries.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::InsufficientBalance { .. } => "insufficient_balance",
            Self::TargetLimit { .. } => "target_limit",
            Self::BelowMinimum { .. } => "below_minimum",
            Self::NothingOnTarget => "nothing_on_target",
            Self::NothingToUndo => "nothing_to_undo",
            Self::EmptyBook => "empty_book",
            Self::BookNotEmpty => "book_not_empty",
            Self::NoPreviousBook => "no_previous_book",
            Self::BetsClosed => "bets_closed",
            Self::ChipUnavailable { .. } => "chip_unavailable",
            Self::NotAtThisTable => "not_at_this_table",
            Self::Unnamed => "table_unavailable",
        }
    }

    /// The refusal in EDGE's words, every amount written in the table's unit.
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::InsufficientBalance {
                added,
                needed,
                available,
            } => format!(
                "Main {} needs {} with its fee; balance {}",
                amount(added),
                amount(needed),
                amount(available)
            ),
            Self::TargetLimit { limit } => format!("Main limit {}", amount(limit)),
            Self::BelowMinimum { minimum } => {
                format!("A Main is whole chips of {}", amount(minimum))
            }
            Self::NothingOnTarget => "Nothing on the Main to remove".into(),
            Self::NothingToUndo => "Nothing to undo".into(),
            Self::EmptyBook => "Place a Main first".into(),
            Self::BookNotEmpty => "Clear the Main before repeating the last one".into(),
            Self::NoPreviousBook => "No earlier Main to repeat".into(),
            Self::BetsClosed => "Bets are closed for this hand".into(),
            Self::ChipUnavailable { value } => {
                format!("This table has no {} chip", amount(value))
            }
            Self::NotAtThisTable => "This table takes one Main and nothing else".into(),
            Self::Unnamed => "The table refused this edit".into(),
        }
    }

    /// The live limit the refusal ran into, when it has one.
    #[must_use]
    pub fn live_limit(self) -> Option<i64> {
        match self {
            Self::InsufficientBalance { available, .. } => Some(available),
            Self::TargetLimit { limit } => Some(limit),
            Self::BelowMinimum { minimum } => Some(minimum),
            _ => None,
        }
    }
}

impl From<BookRefusal> for Refusal {
    fn from(refusal: BookRefusal) -> Self {
        Refusal::new(refusal.code(), refusal.text(), refusal.live_limit())
    }
}

/// Why a DEAL committed nothing for the account's sake (ADR 0002): the book stays on the felt
/// and bets reopen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundRefusal {
    /// Another session's hand of this game is open on the account: the economy plays one at
    /// a time per account, so this one waits until that one settles (grill log Q57, G13).
    RoundElsewhere,
    /// This table's last hand's payout is owed and the ledger cannot settle it yet; the
    /// seat settles it before any other commit (the payable rule, `seat.rs`).
    PayableOwed,
    /// The kept charge is not the one the book was shown under (another session redeemed it,
    /// a close forfeited it, or one appeared): the book is shown again under the charge the
    /// ledger holds, and committed only when DEAL is pressed again (grill log Q58).
    CarryChanged,
    /// The account holds a kept charge the economy's model cannot price (a model change since
    /// it was earned, critic F24): no Main can redeem it here; the table shows it unchanged
    /// until the ledger forfeits it.
    UnpricedCarry,
}

impl RoundRefusal {
    /// The stable code a refusal reply carries.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::RoundElsewhere => "round_elsewhere",
            Self::PayableOwed => "payable_owed",
            Self::CarryChanged => "carry_changed",
            Self::UnpricedCarry => "table_unavailable",
        }
    }

    /// The refusal in EDGE's words.
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::RoundElsewhere => format!("Your other session is playing a hand at {NAME}"),
            Self::PayableOwed => {
                "Your last hand's payout is not settled yet; DEAL again once it is".into()
            }
            Self::CarryChanged => {
                "Your kept charge changed; DEAL again to quote the new book".into()
            }
            Self::UnpricedCarry => "Your kept charge needs a newer table; contact support".into(),
        }
    }
}

impl From<RoundRefusal> for Refusal {
    fn from(refusal: RoundRefusal) -> Self {
        Refusal::new(refusal.code(), refusal.text(), None)
    }
}

impl From<RoundRefusal> for BackendRefusal {
    fn from(refusal: RoundRefusal) -> Self {
        BackendRefusal {
            reason: refusal.text(),
            rule: refusal.code().into(),
            live_limit: None,
        }
    }
}

/// An amount of cents as the table prints it: `5.00`, `1,000.00`.
#[must_use]
pub fn amount(cents: i64) -> String {
    let whole = (cents / 100).unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if cents < 0 { "-" } else { "" };
    format!("{sign}{grouped}.{:02}", (cents % 100).unsigned_abs())
}
