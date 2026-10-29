//! LB-11: session statistics and current-shoe roads from the public coup (ADR LB-0001).
//!
//! Outcome facts supply the counts and compound charges. The existing Rust payout
//! function identifies winning targets (including pairs and pushes); no payout or
//! third-card rule lives here. History is newest first, while roads are chronological.
use super::{roads, GAME};
use crate::{protocol::Refusal, seat::Step};
use craps_terminal::baccarat::rules::{score, Card, Hand, Winner as HandWinner};
use craps_terminal::boosted_baccarat::rules::{pay, Bet, LightningCard, Round};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Local reader of S3's public card shape. Replace with S3's typed codec when that seam
/// lands here; ranks and suits are its printed values, never hidden shoe data.
#[derive(Deserialize)]
struct PublicCard {
    rank: String,
    suit: String,
}

impl PublicCard {
    fn card(&self) -> Result<Card, Refusal> {
        const RANKS: [&str; 13] = [
            "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K",
        ];
        const SUITS: [&str; 4] = ["S", "H", "D", "C"];
        let rank = RANKS
            .iter()
            .position(|rank| *rank == self.rank)
            .and_then(|index| u8::try_from(index + 1).ok())
            .ok_or_else(|| foreign("Invalid public card rank"))?;
        let suit = SUITS
            .iter()
            .position(|suit| *suit == self.suit)
            .and_then(|index| u8::try_from(index).ok())
            .ok_or_else(|| foreign("Invalid public card suit"))?;
        Ok(Card { rank, suit })
    }
}

#[derive(Deserialize)]
struct Charged {
    card: PublicCard,
    charge: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Spot {
    Player,
    Banker,
}

#[derive(Deserialize)]
struct Arc {
    spot: Spot,
    index: usize,
    charge: u16,
}

#[derive(Deserialize)]
struct Totals {
    player: u8,
    banker: u8,
}

#[derive(Deserialize)]
struct Outcome {
    shoe: u64,
    coup: u64,
    player: Vec<PublicCard>,
    banker: Vec<PublicCard>,
    totals: Totals,
    winner: roads::Winner,
    natural: bool,
    charged: Vec<Charged>,
    arcs: Vec<Arc>,
    charges: BTreeMap<Bet, u64>,
}

impl Outcome {
    fn round(&self) -> Result<Round, Refusal> {
        if self.shoe == 0 || self.coup == 0 {
            return Err(foreign("Shoe and coup numbers start at one"));
        }
        let round = Round {
            hand: Hand {
                player: self
                    .player
                    .iter()
                    .map(PublicCard::card)
                    .collect::<Result<_, _>>()?,
                banker: self
                    .banker
                    .iter()
                    .map(PublicCard::card)
                    .collect::<Result<_, _>>()?,
                winner: match self.winner {
                    roads::Winner::Player => HandWinner::Player,
                    roads::Winner::Banker => HandWinner::Banker,
                    roads::Winner::Tie => HandWinner::Tie,
                },
                natural: self.natural,
            },
            lightning: self
                .charged
                .iter()
                .map(|charged| {
                    Ok(LightningCard {
                        card: charged.card.card()?,
                        multiplier: charged.charge,
                    })
                })
                .collect::<Result<_, Refusal>>()?,
        };
        // The rule crate checks the public deal, winner, natural and selection.
        GAME.rules
            .validate_round(&round)
            .map_err(|_| foreign("Invalid public coup"))?;
        if score(&round.hand.player) != self.totals.player
            || score(&round.hand.banker) != self.totals.banker
        {
            return Err(foreign("Public totals disagree with the dealt cards"));
        }
        // Each published compound charge must be the one Rust settlement pays, so the
        // statistics can never report a charge the authoritative rules would not use.
        if Bet::ALL.into_iter().any(|target| {
            u64::try_from(round.multiplier(target)).ok().as_ref() != self.charges.get(&target)
        }) {
            return Err(foreign("Public compound charges disagree with the coup"));
        }
        for arc in &self.arcs {
            let hand = match arc.spot {
                Spot::Player => &round.hand.player,
                Spot::Banker => &round.hand.banker,
            };
            if arc.index >= hand.len() || arc.charge == 0 {
                return Err(foreign("Arc needs a dealt card and a positive charge"));
            }
        }
        Ok(round)
    }
}

fn foreign(reason: impl Into<String>) -> Refusal {
    Refusal::new("foreign_outcome", reason, None)
}

/// Statistics for all supplied outcomes; the roads cover only the newest outcome's shoe.
///
/// # Errors
/// `foreign_outcome` when an outcome is not a public coup in ADR LB-0001's shape, or
/// the existing rule crate rejects its deal. No malformed outcome is silently omitted.
pub fn statistics(history: &[Value]) -> Result<Value, Refusal> {
    statistics_at(history, None)
}

/// [`statistics`] for a live table: the session's figures over every supplied outcome, and
/// the roads and shoe counts of `live`, the table's own record of the shoe it deals from now.
/// That record is the whole shoe whatever the window (a 50-coup window at coup 70 still
/// serves all 70 coups, as the table's game state does), and is empty before the shoe's first
/// coup (a table opened again, or a reshuffle). Without `live`, the roads are the newest
/// outcome's shoe as far as the supplied history holds it.
///
/// # Errors
/// As [`statistics`].
pub fn statistics_at(history: &[Value], live: Option<&ShoeRoads>) -> Result<Value, Refusal> {
    let outcomes: Vec<Outcome> = history
        .iter()
        .map(|outcome| {
            serde_json::from_value(outcome.clone()).map_err(|error| foreign(error.to_string()))
        })
        .collect::<Result<_, _>>()?;
    let book: BTreeMap<Bet, i64> = Bet::ALL.into_iter().map(|bet| (bet, 100)).collect();
    let mut wins = [0_usize; 3];
    let mut pairs = [0_usize; 2];
    let mut naturals = 0_usize;
    let mut charged_cards_seen = 0_usize;
    let mut arcs = 0_usize;
    let mut coups_with_arc = 0_usize;
    let mut highest_compound_charge = 0_u64;
    for outcome in &outcomes {
        let round = outcome.round()?;
        wins[match outcome.winner {
            roads::Winner::Player => 0,
            roads::Winner::Banker => 1,
            roads::Winner::Tie => 2,
        }] += 1;
        naturals += usize::from(outcome.natural);
        charged_cards_seen += outcome.charged.len();
        arcs += outcome.arcs.len();
        coups_with_arc += usize::from(!outcome.arcs.is_empty());
        // A unit book asks the Rust rules which targets won. A tied main bet pushes,
        // so a positive gross alone must never make its charge count as paid.
        for settlement in pay(&book, &round, GAME.rules) {
            if settlement.push || settlement.gross == 0 {
                continue;
            }
            match settlement.bet {
                Bet::PlayerPair => pairs[0] += 1,
                Bet::BankerPair => pairs[1] += 1,
                _ => {}
            }
            if let Some(charge) = outcome.charges.get(&settlement.bet) {
                highest_compound_charge = highest_compound_charge.max(*charge);
            }
        }
    }
    let mut figures = json!({
        "coups": outcomes.len(),
        "spins": outcomes.len(),
        "note": NOTE,
        "wins": {"player": wins[0], "banker": wins[1], "tie": wins[2]},
        "naturals": naturals,
        "pairs": {"player": pairs[0], "banker": pairs[1]},
        "charged_cards_seen": charged_cards_seen,
        "arcs": arcs,
        "coups_with_arc": coups_with_arc,
        "highest_compound_charge": highest_compound_charge,
    });
    let roads = live.map_or_else(
        || {
            shoe_roads(
                outcomes.first().map(|outcome| outcome.shoe),
                &current_shoe(&outcomes),
            )
        },
        ShoeRoads::view,
    );
    if let (Value::Object(figures), Value::Object(roads)) = (&mut figures, roads) {
        figures.extend(roads);
    }
    Ok(figures)
}

/// The drawer's line under its window choice, in the coup's words.
pub const NOTE: &str = "Past coups do not change the next coup.";

/// The roads panel's figures for one shoe's winners in chronological order: the shoe's
/// number, its coup and Player / Banker / Tie counts, and the bead and big roads. Served
/// alike by `statistics` and the table's game state, so the browser counts nothing.
#[must_use]
pub fn shoe_roads(shoe: Option<u64>, winners: &[roads::Winner]) -> Value {
    let tally = |side| winners.iter().filter(|&&winner| winner == side).count();
    json!({
        "shoe": shoe,
        "shoe_counts": {
            "coups": winners.len(),
            "player": tally(roads::Winner::Player),
            "banker": tally(roads::Winner::Banker),
            "tie": tally(roads::Winner::Tie),
        },
        "bead_road": roads::bead_road(winners),
        "big_road": roads::big_road(winners),
        "big_road_latest": roads::big_road_latest(winners).map(|(column, row)| [column, row]),
    })
}

/// The table's own record of the shoe it deals from: the winners dealt from it, in order. A
/// new shoe starts the record again as soon as it is shuffled, as `statistics` serves it for
/// the live table.
#[derive(Clone, Debug, Default)]
pub struct ShoeRoads {
    shoe: Option<u64>,
    winners: Vec<roads::Winner>,
}

impl ShoeRoads {
    /// The table is dealing from shoe `shoe`: a new shoe (an opened table's first, or a
    /// reshuffle's) starts with empty roads before its first coup.
    pub fn follow(&mut self, shoe: u64) {
        if self.shoe != Some(shoe) {
            self.shoe = Some(shoe);
            self.winners.clear();
        }
    }

    /// A coup of shoe `shoe` was won by `winner`.
    pub fn record(&mut self, shoe: u64, winner: roads::Winner) {
        self.follow(shoe);
        self.winners.push(winner);
    }

    /// The roads as [`shoe_roads`] serves them.
    #[must_use]
    pub fn view(&self) -> Value {
        shoe_roads(self.shoe, &self.winners)
    }

    /// `steps` with every `game_state` carrying these roads as `roads`.
    #[must_use]
    pub fn onto(&self, steps: Vec<Step>) -> Vec<Step> {
        let view = self.view();
        steps
            .into_iter()
            .map(|step| match step {
                Step::GameState {
                    mut state,
                    offset_ms,
                } => {
                    if let Value::Object(state) = &mut state {
                        state.insert("roads".into(), view.clone());
                    }
                    Step::GameState { state, offset_ms }
                }
                other => other,
            })
            .collect()
    }
}

/// A dealt hand's winner as the roads record it.
#[must_use]
pub fn side(winner: HandWinner) -> roads::Winner {
    match winner {
        HandWinner::Player => roads::Winner::Player,
        HandWinner::Banker => roads::Winner::Banker,
        HandWinner::Tie => roads::Winner::Tie,
    }
}

/// The newest shoe's winners in chronological order: the unbroken run of outcomes, newest
/// first, whose shoe matches and whose coup numbers count down by one. A table opened again
/// numbers its shoes from one, so a matching shoe number alone does not make the same shoe.
fn current_shoe(outcomes: &[Outcome]) -> Vec<roads::Winner> {
    let mut run: Vec<&Outcome> = Vec::new();
    for outcome in outcomes {
        if let Some(later) = run.last() {
            if outcome.shoe != later.shoe || outcome.coup + 1 != later.coup {
                break;
            }
        }
        run.push(outcome);
    }
    run.iter().rev().map(|outcome| outcome.winner).collect()
}
