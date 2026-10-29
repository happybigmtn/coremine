//! The public card protocol (seam ADR 0004): a card as the table prints it, never as a rule
//! crate's integers; the families a rule crate numbers its suits in; the public view of a
//! shoe.
//!
//! Rule crates number ranks 1 = A … 13 = K and suits 0..4, each family in its own suit order.
//! A family is data here (its suit order), so this file names no game: each game's slot
//! adapts its own crate's card with [`CardFamily::card`], and the slot's tests hold the family
//! against the crate's `label()`.
use craps_terminal::economy::quote::shoe::{ShoeState, SUITS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A suit, by its letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Suit {
    S,
    H,
    D,
    C,
}

/// A rank, serialized as printed (`"A"`, `"2"` … `"10"`, `"J"`, `"Q"`, `"K"`), ordered A to K.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Rank {
    #[serde(rename = "A")]
    Ace,
    #[serde(rename = "2")]
    Two,
    #[serde(rename = "3")]
    Three,
    #[serde(rename = "4")]
    Four,
    #[serde(rename = "5")]
    Five,
    #[serde(rename = "6")]
    Six,
    #[serde(rename = "7")]
    Seven,
    #[serde(rename = "8")]
    Eight,
    #[serde(rename = "9")]
    Nine,
    #[serde(rename = "10")]
    Ten,
    #[serde(rename = "J")]
    Jack,
    #[serde(rename = "Q")]
    Queen,
    #[serde(rename = "K")]
    King,
}

impl Rank {
    /// Every rank, A to K.
    pub const ALL: [Self; 13] = [
        Self::Ace,
        Self::Two,
        Self::Three,
        Self::Four,
        Self::Five,
        Self::Six,
        Self::Seven,
        Self::Eight,
        Self::Nine,
        Self::Ten,
        Self::Jack,
        Self::Queen,
        Self::King,
    ];

    /// The rank a rule crate numbers `number` (1 = A … 13 = K).
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL.get(usize::from(number.checked_sub(1)?)).copied()
    }

    /// The rule crates' number of the rank (1 = A … 13 = K).
    #[must_use]
    pub fn number(self) -> u8 {
        self as u8 + 1
    }
}

/// A card face up: its printed rank and its suit letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PublicCard {
    pub rank: Rank,
    pub suit: Suit,
}

/// How a rule crate numbers its suits: `suits[i]` is the suit its integer `i` prints as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardFamily {
    suits: [Suit; SUITS],
}

impl CardFamily {
    /// Suit 0 is spades, then hearts, diamonds, clubs.
    pub const SPADES_HEARTS_DIAMONDS_CLUBS: Self = Self {
        suits: [Suit::S, Suit::H, Suit::D, Suit::C],
    };
    /// Suit 0 is clubs, then diamonds, hearts, spades.
    pub const CLUBS_DIAMONDS_HEARTS_SPADES: Self = Self {
        suits: [Suit::C, Suit::D, Suit::H, Suit::S],
    };

    /// The public card of a crate's `rank` (1..=13) and `suit` (0..4); `None` for a card no
    /// crate deals.
    #[must_use]
    pub fn card(self, rank: u8, suit: u8) -> Option<PublicCard> {
        Some(PublicCard {
            rank: Rank::from_number(rank)?,
            suit: *self.suits.get(usize::from(suit))?,
        })
    }

    /// The crate's integer of `suit`.
    #[must_use]
    pub fn suit_index(self, suit: Suit) -> u8 {
        self.suits
            .iter()
            .position(|s| *s == suit)
            .and_then(|at| u8::try_from(at).ok())
            .unwrap_or_default()
    }

    /// The unseen composition `shoe` (counts by the crate's suit integers) keyed by letter.
    #[must_use]
    pub fn unseen(self, shoe: &ShoeState) -> Unseen {
        Unseen(
            Rank::ALL
                .iter()
                .zip(shoe.counts.iter())
                .map(|(rank, counts)| {
                    let by_suit = self
                        .suits
                        .iter()
                        .zip(counts.iter())
                        .map(|(suit, count)| (*suit, *count))
                        .collect();
                    (*rank, by_suit)
                })
                .collect(),
        )
    }

    /// The crate's composition of `unseen`; `None` when a rank or suit is missing from it.
    #[must_use]
    pub fn shoe_state(self, unseen: &Unseen) -> Option<ShoeState> {
        let mut counts = [[0_u16; SUITS]; 13];
        for (row, rank) in counts.iter_mut().zip(Rank::ALL) {
            let by_suit = unseen.0.get(&rank)?;
            for (count, suit) in row.iter_mut().zip(self.suits) {
                *count = *by_suit.get(&suit)?;
            }
        }
        Some(ShoeState { counts })
    }
}

/// The unseen composition (ECONOMY §3.1) by printed rank and suit letter, so no consumer
/// decodes a crate's suit integers: `{"A": {"S": 8, "H": 8, "D": 8, "C": 8}, …}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unseen(pub BTreeMap<Rank, BTreeMap<Suit, u16>>);

/// A shoe's public view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShoeView {
    pub decks: u16,
    pub remaining: u32,
    /// Cards dealt face up since the shuffle.
    pub dealt: u32,
    /// Cards burned face down since the shuffle.
    pub burned: u32,
    /// The burn indicator, only where the game's rule crate counts it seen; `null` otherwise.
    pub burn_card: Option<PublicCard>,
    /// Whether the cut card has come out: the next round starts a new shoe.
    pub cut_reached: bool,
    /// The shoe's number at this table, from 1.
    pub shoe: u32,
    /// The composition every quote of the next round conditions on.
    pub unseen: Unseen,
}
