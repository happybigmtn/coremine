//! The table's game state while bets are open (ADR 0001, betting part): what the browser and
//! an agent draw from, replaced whole on every change. Every figure is the module's: the
//! browser computes no fee, cost, cover split or covered chip (second critic G5, G6, G8).
//! The hand's fields (`offer`, `consumed`, `hands`, `earned`) arrive with the round (LJ-02).
use super::{
    book::{Book, Lowered, SpotChip, MINIMUM},
    carry::{CarryNotice, HeldCarry},
};
use craps_terminal::lightning_blackjack::rules::CHIPS;
use serde::Serialize;

/// `game_state` between hands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BettingState {
    pub betting: Betting,
    pub chips: Vec<Chip>,
    /// The selected chip.
    pub selected: i64,
    /// The selection the table lowered at its last change, and why (F16).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lowered: Option<LoweredChip>,
    pub carry: Option<HeldCarry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<Notice>,
}

/// The book on the spot: the Main, its fee and cost, its covered (`qualified`) and plain
/// (`ordinary`) parts under the cover, the cover a smaller Main leaves unused, and each chip
/// with its covered part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Betting {
    pub main: i64,
    pub fee: i64,
    pub cost: i64,
    pub qualified: i64,
    pub ordinary: i64,
    pub cover: i64,
    pub unused: i64,
    pub spot: Vec<SpotChip>,
}

/// One chip of the rail and whether it and its fee fit the balance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Chip {
    pub value: i64,
    pub affordable: bool,
}

/// A lowered selection in the table's words: from the chip first lowered, with that
/// lowering's reason, to the chip selected now, and every lowering on the way in order (an
/// account movement's, then the edit's own; LJ-16).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LoweredChip {
    pub from: i64,
    pub to: i64,
    pub reason: String,
    pub steps: Vec<LoweredStep>,
}

/// One lowering and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LoweredStep {
    pub from: i64,
    pub to: i64,
    pub reason: String,
}

impl LoweredStep {
    #[must_use]
    pub fn new(lowered: Lowered) -> Self {
        Self {
            from: lowered.from,
            to: lowered.to,
            reason: format!(
                "Chip {} needs {} with its fee",
                super::refusals::amount(lowered.from),
                super::refusals::amount(lowered.from + super::book::fee_of(lowered.from))
            ),
        }
    }
}

impl LoweredChip {
    /// The lowerings since the selection was last reported, oldest first, ending on `selected`,
    /// the chip selected now (an explicit selection may follow the last lowering; LJ-19);
    /// `None` when none.
    #[must_use]
    pub fn new(lowerings: &[Lowered], selected: i64) -> Option<Self> {
        let steps: Vec<LoweredStep> = lowerings.iter().copied().map(LoweredStep::new).collect();
        let first = steps.first()?;
        let (from, reason) = (first.from, first.reason.clone());
        Some(Self {
            from,
            to: selected,
            reason,
            steps,
        })
    }
}

/// Something the player should know before the next edit: what became of the kept charge
/// (ADR 0002), else that no chip fits the balance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    /// No chip and its fee fit the balance; `needed` is the smallest chip with its fee.
    CannotAfford { needed: i64 },
    /// The kept charge shown was forfeited at a daily close.
    Expired,
    /// The kept charge shown was redeemed by another session's accepted Main.
    SpentElsewhere,
    /// This table's win earned `multiplier` up to `limit`; the ledger books it when the hand's
    /// payout, now owed, settles.
    CarryOnPayable { multiplier: u8, limit: i64 },
}

impl From<CarryNotice> for Notice {
    fn from(notice: CarryNotice) -> Self {
        match notice {
            CarryNotice::Expired => Self::Expired,
            CarryNotice::SpentElsewhere => Self::SpentElsewhere,
            CarryNotice::CarryOnPayable { multiplier, limit } => {
                Self::CarryOnPayable { multiplier, limit }
            }
        }
    }
}

/// The game state of `book` under `carry`, with the selection lowered at the last change and
/// what became of the kept charge.
#[must_use]
pub fn betting(
    book: &Book,
    carry: Option<HeldCarry>,
    lowered: &[Lowered],
    told: Option<CarryNotice>,
) -> BettingState {
    let main = book.main();
    let fee = book.fee();
    let qualified = book.qualified();
    let cover = book.limit();
    let chips: Vec<Chip> = CHIPS
        .iter()
        .map(|value| Chip {
            value: *value,
            affordable: book.affordable(*value),
        })
        .collect();
    let cannot_afford =
        (!chips.iter().any(|chip| chip.affordable)).then_some(Notice::CannotAfford {
            needed: MINIMUM + super::book::fee_of(MINIMUM),
        });
    let notice = told.map(Notice::from).or(cannot_afford);
    BettingState {
        betting: Betting {
            main,
            fee,
            cost: main + fee,
            qualified,
            ordinary: main - qualified,
            cover,
            unused: (cover - main).max(0),
            spot: book.spot().to_vec(),
        },
        chips,
        selected: book.chip(),
        lowered: LoweredChip::new(lowered, book.chip()),
        carry,
        notice,
    }
}
