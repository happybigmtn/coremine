//! The statistics drawer's figures (spec "Statistics, roads and favourites", grill Q150-Q152,
//! critic C9): from the identity's public outcomes at this table, newest first as the core
//! keeps history. Every figure is a table fact read from the outcomes, which carry no book:
//! what a book was paid stays on its receipt. No per-mark histogram (Q151).
//!
//! Written game-free like the rest of the core, in the protocol's words: a dealt card the
//! outcome names in `charged` is charged; a charge on the losing hand is lost. The table's
//! own words for these belong to its browser package. [`CoupFacts`](self::CoupFacts) is the
//! plain summary of one public outcome these figures read; the table's outcome converts into it:
//! `road` from
//! `{shoe, winner, natural, pairs}`, the charged counts from the dealt cards named in
//! `charged`, and `winning_charge` from `charges` of the winner (the Tie's on a tie).
use super::roads::{roads, Counts, RoadCoup, Roads, Winner};
use serde::Serialize;
use serde_json::Value;

/// What the drawer prints under its figures: the coups are independent.
pub const NOTE: &str = "Past coups do not change the next coup.";

/// One public outcome (`outcome::outcome`'s value) as the facts the figures read; `None` when
/// the value is not a coup of this core.
#[must_use]
pub fn facts(outcome: &Value) -> Option<CoupFacts> {
    let winner = match outcome["winner"].as_str()? {
        "player" => Winner::Player,
        "banker" => Winner::Banker,
        "tie" => Winner::Tie,
        _ => return None,
    };
    let charged: Vec<&Value> = outcome["charged"]
        .as_array()?
        .iter()
        .map(|c| &c["card"])
        .collect();
    let on = |hand: &str| -> Option<u32> {
        let cards = outcome[hand].as_array()?;
        u32::try_from(cards.iter().filter(|card| charged.contains(card)).count()).ok()
    };
    let target = match winner {
        Winner::Player => "player",
        Winner::Banker => "banker",
        Winner::Tie => "tie",
    };
    Some(CoupFacts {
        road: RoadCoup {
            shoe: u32::try_from(outcome["shoe"].as_u64()?).ok()?,
            winner,
            natural: outcome["natural"].as_bool()?,
            player_pair: outcome["pairs"]["player"].as_bool()?,
            banker_pair: outcome["pairs"]["banker"].as_bool()?,
        },
        player_charged: on("player")?,
        banker_charged: on("banker")?,
        winning_charge: u32::try_from(outcome["charges"][target].as_u64()?).ok()?,
        coup: u32::try_from(outcome["coup"].as_u64()?).ok()?,
    })
}

/// The public facts of one coup the drawer reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoupFacts {
    /// What the roads read.
    pub road: RoadCoup,
    /// Dealt cards of the Player hand named in `charged` (each counts, eight decks).
    pub player_charged: u32,
    /// Dealt cards of the Banker hand named in `charged`.
    pub banker_charged: u32,
    /// The winning target's compound mark (1 when its winning hand was not charged).
    pub winning_charge: u32,
    /// The coup's number since the table was opened (from 1). A table opened again deals a
    /// fresh shoe numbered like the last, so a number that does not rise marks a new shoe.
    pub coup: u32,
}

impl CoupFacts {
    /// Charged cards on the winning hand: both hands on a tie (the Tie's scope is every card).
    fn winning_charged(&self) -> u32 {
        match self.road.winner {
            Winner::Player => self.player_charged,
            Winner::Banker => self.banker_charged,
            Winner::Tie => self.player_charged + self.banker_charged,
        }
    }

    /// The coup's winning hand was charged: its compound mark is above x1 (Q121).
    fn charged(&self) -> bool {
        self.winning_charge > 1
    }
}

/// Pairs by side.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Pairs {
    pub player: u32,
    pub banker: u32,
}

/// Charges struck on dealt cards, those on the winning hand and those lost on the losing
/// hand (`struck = winning + lost`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Charges {
    pub struck: u32,
    pub winning: u32,
    pub lost: u32,
}

/// The current shoe's roads, with the coups (numbered within the shoe, from 1) whose winning
/// hand was charged: the beads and big-road cells that carry the table's marker (Q121).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ShoeRoads {
    #[serde(flatten)]
    pub roads: Roads,
    pub charged: Vec<u32>,
}

/// The drawer's figures.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Statistics {
    pub coups: u32,
    pub wins: Counts,
    pub naturals: u32,
    pub pairs: Pairs,
    pub charges: Charges,
    /// Coups whose winning hand was charged.
    pub charged_coups: u32,
    /// The highest winning-hand compound mark; `None` until a winning hand is charged.
    pub highest_winning_mark: Option<u32>,
    pub roads: ShoeRoads,
}

/// The figures for `history` (newest first).
#[must_use]
pub fn statistics(history: &[CoupFacts]) -> Statistics {
    let mut stats = Statistics::default();
    for coup in history {
        stats.coups += 1;
        match coup.road.winner {
            Winner::Player => stats.wins.player += 1,
            Winner::Banker => stats.wins.banker += 1,
            Winner::Tie => stats.wins.tie += 1,
        }
        stats.naturals += u32::from(coup.road.natural);
        stats.pairs.player += u32::from(coup.road.player_pair);
        stats.pairs.banker += u32::from(coup.road.banker_pair);
        let struck = coup.player_charged + coup.banker_charged;
        let winning = coup.winning_charged();
        stats.charges.struck += struck;
        stats.charges.winning += winning;
        stats.charges.lost += struck - winning;
        if coup.charged() {
            stats.charged_coups += 1;
            stats.highest_winning_mark = stats.highest_winning_mark.max(Some(coup.winning_charge));
        }
    }
    // The shoe on the table: the newest coups of one shoe of one opening of the table.
    let mut in_shoe: Vec<CoupFacts> = Vec::new();
    for coup in history {
        let same = in_shoe
            .last()
            .is_none_or(|newer| newer.road.shoe == coup.road.shoe && coup.coup < newer.coup);
        if !same {
            break;
        }
        in_shoe.push(coup.clone());
    }
    stats.roads = shoe_roads(&in_shoe);
    stats
}

/// The roads of `shoe`, the coups of the one shoe on the table, newest first.
#[must_use]
pub fn shoe_roads(shoe: &[CoupFacts]) -> ShoeRoads {
    let road_history: Vec<RoadCoup> = shoe.iter().map(|c| c.road.clone()).collect();
    ShoeRoads {
        roads: roads(&road_history),
        charged: shoe
            .iter()
            .rev()
            .zip(1..)
            .filter(|(c, _)| c.charged())
            .map(|(_, n)| n)
            .collect(),
    }
}
