//! The public outcome of a spin (ADR 0001): the ledger's `NativeRound::Xxxtreme(Round)` folded
//! once into the pocket, the strikes, forks and restrikes in timeline order, every struck
//! number with its final value and tier, and the hit. Every surface reads this value; none
//! folds the tiers again. The wire says `strikes`, `forks` and `restrikes`.
use craps_terminal::{
    economy::run_draw::NativeRound,
    xxxtreme_lightning_roulette::rules::{Bet, Round},
};
use serde::{Deserialize, Serialize};

/// One spin as every surface reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub pocket: String,
    /// Tier-1 numbers in the draw's order, each with its first value.
    pub strikes: Vec<Strike>,
    /// Numbers forked from a struck number, in order.
    pub forks: Vec<Fork>,
    /// Struck numbers struck again, in order.
    pub restrikes: Vec<Restrike>,
    /// Every struck number once, strikes then forks, with its final value and tier.
    pub struck: Vec<Struck>,
    /// What a straight up on the pocket returned, when the pocket is struck.
    pub hit: Option<Hit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Strike {
    pub pocket: String,
    pub value: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fork {
    pub from: String,
    pub to: String,
    pub value: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restrike {
    pub pocket: String,
    pub first: u16,
    pub second: u16,
    pub value: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Struck {
    pub pocket: String,
    pub value: u16,
    pub tier: Tier,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub value: u16,
    pub tier: Tier,
}

/// Which strike gave a number its final value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Strike,
    Fork,
    Restrike,
}

/// Why a native round has no public outcome here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Foreign {
    /// Another game's round.
    Game,
    /// A round the rule crate's `validate` refuses.
    Invalid(String),
}

/// The rule crate's round of `native`, validated.
///
/// # Errors
/// Another game's round, or one the rule crate refuses.
pub fn round(native: &NativeRound) -> Result<&Round, Foreign> {
    let NativeRound::Xxxtreme(round) = native else {
        return Err(Foreign::Game);
    };
    round.validate().map_err(Foreign::Invalid)?;
    Ok(round)
}

/// Folds `round` into its public outcome.
#[must_use]
pub fn fold(round: &Round) -> Outcome {
    let label = |n: u8| n.to_string();
    let forked = |n: u8| round.chains.iter().any(|chain| chain.to == n);
    let restruck = |n: u8| round.doubles.iter().find(|double| double.number == n);
    let value = |n: u8| {
        round
            .lightning
            .iter()
            .find(|strike| strike.number == n)
            .map_or(0, |strike| strike.multiplier)
    };
    let strikes = round
        .lightning
        .iter()
        .filter(|strike| !forked(strike.number))
        .map(|strike| Strike {
            pocket: label(strike.number),
            value: restruck(strike.number).map_or(strike.multiplier, |double| double.first),
        })
        .collect();
    let forks = round
        .chains
        .iter()
        .map(|chain| Fork {
            from: label(chain.from),
            to: label(chain.to),
            value: value(chain.to),
        })
        .collect();
    let restrikes = round
        .doubles
        .iter()
        .map(|double| Restrike {
            pocket: label(double.number),
            first: double.first,
            second: double.second,
            value: double.first + double.second,
        })
        .collect();
    let tier = |n: u8| {
        if restruck(n).is_some() {
            Tier::Restrike
        } else if forked(n) {
            Tier::Fork
        } else {
            Tier::Strike
        }
    };
    let tier1 = round.lightning.iter().filter(|s| !forked(s.number));
    let tier2 = round.chains.iter().filter_map(|chain| {
        round
            .lightning
            .iter()
            .find(|strike| strike.number == chain.to)
    });
    let struck = tier1
        .chain(tier2)
        .map(|strike| Struck {
            pocket: label(strike.number),
            value: strike.multiplier,
            tier: tier(strike.number),
        })
        .collect();
    let pocket = round.number;
    let hit = round
        .lightning
        .iter()
        .any(|strike| strike.number == pocket)
        .then(|| Hit {
            value: round.return_multiple(Bet::Straight(pocket)),
            tier: tier(pocket),
        });
    Outcome {
        pocket: label(pocket),
        strikes,
        forks,
        restrikes,
        struck,
        hit,
    }
}
