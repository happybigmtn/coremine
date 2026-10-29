//! The statistics drawer's figures for Meridian Dragon Tiger (spec "Statistics and roads";
//! grill Q150, Q152, F15, C13): from the identity's own hands at this table, newest first,
//! the hands counted, each result's count and share, and for the newest shoe its hand count,
//! the longest Dragon and Tiger streaks, the cards remaining and the cards left by rank read
//! from the shoe's public `unseen` view, and its two roads. Earlier shoes are one line each.
//!
//! The figures describe the past and the public shoe only: [`NOTE`] travels with them, and
//! there is no comparison, "hot side", probe or suggestion (grill Q151, F15).
use super::{
    outcome,
    roads::{self, BeadRoad, BigRoad, Hand, Mark},
};
use crate::protocol::Refusal;
use craps_terminal::economy::quote::shoe::ShoeState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The disclosure line the drawer always shows.
pub const NOTE: &str = "Past hands do not change the next hand.";

/// Rank labels, Ace to King, in the order the drawer lists them.
const RANKS: [&str; 13] = [
    "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K",
];

/// One figure per result. As counts, the four are disjoint and add up to the hands: `tie`
/// counts the plain ties and `suited_tie` the suited ones (the Tie bet won on both).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    pub dragon: u32,
    pub tiger: u32,
    pub tie: u32,
    pub suited_tie: u32,
}

impl Tally {
    fn of(hands: &[Hand]) -> Self {
        let mut tally = Self::default();
        for hand in hands {
            *match hand.mark() {
                Mark::Dragon => &mut tally.dragon,
                Mark::Tiger => &mut tally.tiger,
                Mark::Tie => &mut tally.tie,
                Mark::SuitedTie => &mut tally.suited_tie,
            } += 1;
        }
        tally
    }

    /// Each count in basis points of `hands`, rounded half up; zero without hands.
    fn shares(self, hands: usize) -> Self {
        let hands = u64::try_from(hands).unwrap_or(u64::MAX);
        let share = |count: u32| {
            if hands == 0 {
                0
            } else {
                u32::try_from((u64::from(count) * 10_000 + hands / 2) / hands).unwrap_or(u32::MAX)
            }
        };
        Self {
            dragon: share(self.dragon),
            tiger: share(self.tiger),
            tie: share(self.tie),
            suited_tie: share(self.suited_tie),
        }
    }
}

/// Cards of one rank left in the shoe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankLeft {
    pub rank: String,
    pub left: u32,
}

/// An earlier shoe's one line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShoeSummary {
    pub shoe: u64,
    pub hands: usize,
    pub wins: Tally,
}

/// The newest shoe's figures.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShoeFigures {
    /// The newest outcome's shoe, `None` before any hand.
    pub shoe: Option<u64>,
    /// Its hands in the session.
    pub hands: usize,
    /// The longest run of Dragon wins in the shoe; ties do not end a run, a missing hand does.
    pub longest_dragon: u32,
    /// The same for Tiger.
    pub longest_tiger: u32,
    /// Cards in the public unseen view.
    pub cards_remaining: u32,
    /// "Cards left by rank", Ace to King, from the public unseen view.
    pub cards_left_by_rank: Vec<RankLeft>,
}

/// The newest shoe's two roads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roads {
    pub bead: BeadRoad,
    pub big: BigRoad,
}

/// What the statistics drawer shows for a run of hands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Statistics {
    /// Hands counted (the window given).
    pub hands: usize,
    pub wins: Tally,
    /// Each result's share of `hands`, in basis points.
    pub shares: Tally,
    pub shoe: ShoeFigures,
    /// Each earlier shoe in the window, newest first, one line each.
    pub earlier_shoes: Vec<ShoeSummary>,
    pub roads: Roads,
    pub note: &'static str,
}

/// The longest Dragon and Tiger runs of `hands` (one shoe, in hand order).
fn longest_streaks(hands: &[Hand]) -> (u32, u32) {
    let (mut dragon, mut tiger) = (0, 0);
    let mut run: Option<(Mark, u32)> = None;
    let mut expected = 1;
    for hand in hands {
        if hand.hand != expected {
            run = None;
        }
        expected = hand.hand + 1;
        let mark = hand.mark();
        if matches!(mark, Mark::Tie | Mark::SuitedTie) {
            continue;
        }
        let length = match run {
            Some((side, length)) if side == mark => length + 1,
            _ => 1,
        };
        run = Some((mark, length));
        let longest = if mark == Mark::Dragon {
            &mut dragon
        } else {
            &mut tiger
        };
        *longest = (*longest).max(length);
    }
    (dragon, tiger)
}

/// `history` (newest first) with each `(shoe, hand)` once, its newest record kept: the
/// policy the roads apply ([`roads::newest_shoe`]), so the counts agree with the grids.
fn newest_records(history: &[Hand]) -> Vec<Hand> {
    let mut seen = std::collections::HashSet::new();
    history
        .iter()
        .filter(|hand| seen.insert((hand.shoe, hand.hand)))
        .copied()
        .collect()
}

/// The figures for `history`, the hands newest first, with `unseen`, the public unseen view
/// of the shoe being dealt. A repeated `(shoe, hand)` counts once, as its newest record.
///
/// # Errors
/// As [`roads::newest_shoe`]: a hand numbered 0 or a card outside the deck.
pub fn statistics(history: &[Hand], unseen: &ShoeState) -> Result<Statistics, String> {
    let history = &newest_records(history);
    let newest = roads::newest_shoe(history)?;
    let current = newest.first().map(|hand| hand.shoe);
    let wins = Tally::of(history);
    let (longest_dragon, longest_tiger) = longest_streaks(&newest);
    let mut earlier_shoes: Vec<ShoeSummary> = Vec::new();
    for hand in history.iter().filter(|hand| Some(hand.shoe) != current) {
        match earlier_shoes.iter_mut().find(|line| line.shoe == hand.shoe) {
            Some(line) => {
                line.hands += 1;
                line.wins = Tally::of(&[*hand]).plus(line.wins);
            }
            None => earlier_shoes.push(ShoeSummary {
                shoe: hand.shoe,
                hands: 1,
                wins: Tally::of(&[*hand]),
            }),
        }
    }
    Ok(Statistics {
        hands: history.len(),
        wins,
        shares: wins.shares(history.len()),
        shoe: ShoeFigures {
            shoe: current,
            hands: newest.len(),
            longest_dragon,
            longest_tiger,
            cards_remaining: unseen.total(),
            cards_left_by_rank: RANKS
                .iter()
                .zip(unseen.rank_counts())
                .map(|(rank, left)| RankLeft {
                    rank: (*rank).to_owned(),
                    left,
                })
                .collect(),
        },
        earlier_shoes,
        roads: Roads {
            bead: roads::bead_road(history)?,
            big: roads::big_road(history)?,
        },
        note: NOTE,
    })
}

/// What the server answers for `statistics` (`GameModule::statistics`; DT-02 wires it with
/// the table's `next_coup_shoe()`, the shoe view's `unseen`): the figures of [`statistics`]
/// over `history`, the session's public outcomes newest first, as JSON, with `skipped`, how
/// many entries were not Dragon Tiger outcomes ([`outcome::hand`] refused them). A skipped
/// entry is left out of every figure and road; nothing stands in for it.
///
/// # Errors
/// `invalid_outcome` if the read hands cannot be laid on the roads (never for an outcome
/// [`outcome::hand`] accepted).
pub fn served(history: &[Value], unseen: &ShoeState) -> Result<Value, Refusal> {
    let mut skipped = 0_usize;
    let hands: Vec<Hand> = history
        .iter()
        .filter_map(|value| {
            let hand = outcome::hand(value).ok();
            skipped += usize::from(hand.is_none());
            hand
        })
        .collect();
    let invalid = |reason: String| Refusal::new("invalid_outcome", reason, None);
    let figures = statistics(&hands, unseen).map_err(invalid)?;
    let mut value = serde_json::to_value(figures).map_err(|error| invalid(error.to_string()))?;
    value["skipped"] = json!(skipped);
    Ok(value)
}

impl Tally {
    fn plus(self, other: Self) -> Self {
        Self {
            dragon: self.dragon + other.dragon,
            tiger: self.tiger + other.tiger,
            tie: self.tie + other.tie,
            suited_tie: self.suited_tie + other.suited_tie,
        }
    }
}
