//! Meridian Dragon Tiger's roster artifact (spec "The slot and the module"; grill Q18, Q70,
//! Q71, F17): the four targets of `Bet::ALL` by stable ID (the crate's serde names), with
//! EDGE's names, payout lines and notes, each target's limit, the stake step, the chips and
//! the spatial neighbours focus moves along. The browser reads
//! `artifacts/dragon-tiger-roster.json`, which a test keeps equal to [`artifact_json`].
//! Each target also carries its hit polygon on the felt (F17, DT-03): the browser's flat and
//! 3D tables print and hit-test exactly these areas.
use craps_terminal::dragon_tiger::{
    economy::family,
    rules::{Bet, CHIPS, STAKE_QUANTUM},
};
use serde::{Deserialize, Serialize};

/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 2;

/// The chip the table opens on (grill Q25: 1.00, the terminal's index 1).
pub const DEFAULT_CHIP: i64 = CHIPS[1];

/// The whole roster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterArtifact {
    pub schema: u32,
    pub game: String,
    /// Where the roster comes from, so a reader can find the single source.
    pub source: String,
    pub table: TableRules,
    pub targets: Vec<RosterTarget>,
}

/// The table's stake rules, in cents of the local unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRules {
    /// The stake step and the minimum per target.
    pub stake_quantum: i64,
    /// No limit over the book beyond the sum of the target maxima.
    pub table_limit: i64,
    /// The chip denominations in rail order.
    pub chips: Vec<i64>,
    pub default_chip: i64,
}

/// One target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterTarget {
    /// The stable ID commands and the browser use.
    pub id: String,
    /// The wager-ledger family the economy prices it as.
    pub family: String,
    pub name: String,
    /// The terminal bet menu's mnemonic.
    pub mnemonic: String,
    /// The payout as the hover shows it.
    pub payout_line: String,
    /// EDGE's one-line rule of the target.
    pub note: String,
    /// The per-target minimum and maximum stake in cents.
    pub minimum: i64,
    pub limit: i64,
    pub neighbours: Neighbours,
    /// The target's hit area on the felt: a closed polygon in millimetres, x to the player's
    /// right of the meridian, z toward the player (brief §5; DT-05's floor plan).
    pub hit: Vec<[i32; 2]>,
}

/// Where focus moves from a target with the arrow keys, by target ID.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Neighbours {
    pub left: Option<String>,
    pub right: Option<String>,
    pub up: Option<String>,
    pub down: Option<String>,
}

/// The stable target ID of `bet`: the crate's serde name.
#[must_use]
pub fn target_id(bet: Bet) -> &'static str {
    match bet {
        Bet::Dragon => "dragon",
        Bet::Tiger => "tiger",
        Bet::Tie => "tie",
        Bet::SuitedTie => "suited_tie",
    }
}

/// The roster target with ID `id`, if the table offers it.
#[must_use]
pub fn bet(id: &str) -> Option<Bet> {
    Bet::ALL.into_iter().find(|bet| target_id(*bet) == id)
}

/// The profit ratio paid on a win; the mains' half back on a tie is in the payout line. The
/// server's own (the quote's facts): the artifact the browser bundles prints only the line.
#[must_use]
pub fn payout(bet: Bet) -> u16 {
    match bet {
        Bet::Dragon | Bet::Tiger => 1,
        Bet::Tie => 11,
        Bet::SuitedTie => 50,
    }
}

/// The payout in EDGE's words (the crate's `Bet::ratio` says the same with other words).
#[must_use]
pub fn payout_line(bet: Bet) -> &'static str {
    match bet {
        Bet::Dragon | Bet::Tiger => "1:1 · half back on a tie",
        Bet::Tie => "11:1",
        Bet::SuitedTie => "50:1",
    }
}

/// EDGE's one-line rule of `bet`.
#[must_use]
pub fn note(bet: Bet) -> &'static str {
    match bet {
        Bet::Dragon => "Wins when Dragon's card is higher; half the stake comes back on a tie.",
        Bet::Tiger => "Wins when Tiger's card is higher; half the stake comes back on a tie.",
        Bet::Tie => "Wins when both cards share a rank, suited or not.",
        Bet::SuitedTie => "Wins when both cards share rank and suit; the Tie wins with it.",
    }
}

/// Focus on the felt (brief §5): Dragon left, Tiger right, Tie on the meridian between
/// them and Suited Tie below it, nearer the player.
fn neighbours(bet: Bet) -> Neighbours {
    let id = |bet: Bet| Some(target_id(bet).to_owned());
    match bet {
        Bet::Dragon => Neighbours {
            right: id(Bet::Tie),
            down: id(Bet::SuitedTie),
            ..Neighbours::default()
        },
        Bet::Tiger => Neighbours {
            left: id(Bet::Tie),
            down: id(Bet::SuitedTie),
            ..Neighbours::default()
        },
        Bet::Tie => Neighbours {
            left: id(Bet::Dragon),
            right: id(Bet::Tiger),
            down: id(Bet::SuitedTie),
            up: None,
        },
        Bet::SuitedTie => Neighbours {
            left: id(Bet::Dragon),
            right: id(Bet::Tiger),
            up: id(Bet::Tie),
            down: None,
        },
    }
}

/// Millimetres, rounded.
#[expect(
    clippy::cast_possible_truncation,
    reason = "felt millimetres are a few hundred"
)]
fn mm(v: f64) -> i32 {
    v.round() as i32
}

/// A main spot: a half-ellipse whose straight edge runs beside the meridian, bulging outward
/// (`side` −1 Dragon, +1 Tiger); 48 segments.
fn half_ellipse(side: f64) -> Vec<[i32; 2]> {
    const INNER: f64 = 165.0;
    const REACH: f64 = 450.0;
    const CENTRE_Z: f64 = 210.0;
    const HALF: f64 = 215.0;
    (0..=48)
        .map(|i| {
            let t = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * f64::from(i) / 48.0;
            [
                mm(side * (INNER + REACH * t.cos())),
                mm(CENTRE_Z + HALF * t.sin()),
            ]
        })
        .collect()
}

/// A tie: a drawn-out hexagon on the meridian, pointed at its ends.
fn lozenge(centre_z: f64, w: f64, d: f64) -> Vec<[i32; 2]> {
    let p = w * 0.2;
    [
        (-w / 2.0, centre_z),
        (-w / 2.0 + p, centre_z - d / 2.0),
        (w / 2.0 - p, centre_z - d / 2.0),
        (w / 2.0, centre_z),
        (w / 2.0 - p, centre_z + d / 2.0),
        (-w / 2.0 + p, centre_z + d / 2.0),
    ]
    .into_iter()
    .map(|(x, z)| [mm(x), mm(z)])
    .collect()
}

/// The hit area of `bet` on the felt.
#[must_use]
pub fn hit(bet: Bet) -> Vec<[i32; 2]> {
    match bet {
        Bet::Dragon => half_ellipse(-1.0),
        Bet::Tiger => half_ellipse(-1.0)
            .into_iter()
            .map(|[x, z]| [-x, z])
            .collect(),
        Bet::Tie => lozenge(90.0, 310.0, 215.0),
        Bet::SuitedTie => lozenge(330.0, 290.0, 180.0),
    }
}

/// The artifact, generated from `Bet::ALL`.
#[must_use]
pub fn artifact() -> RosterArtifact {
    RosterArtifact {
        schema: SCHEMA,
        game: "dragon-tiger".into(),
        source: "craps_terminal::dragon_tiger::rules::Bet::ALL".into(),
        table: TableRules {
            stake_quantum: STAKE_QUANTUM,
            table_limit: Bet::ALL.into_iter().map(Bet::max).sum(),
            chips: CHIPS.to_vec(),
            default_chip: DEFAULT_CHIP,
        },
        targets: Bet::ALL
            .into_iter()
            .map(|bet| RosterTarget {
                id: target_id(bet).into(),
                family: family(bet).into(),
                name: bet.name().into(),
                mnemonic: bet.mnemonic().into(),
                payout_line: payout_line(bet).into(),
                note: note(bet).into(),
                minimum: STAKE_QUANTUM,
                limit: bet.max(),
                neighbours: neighbours(bet),
                hit: hit(bet),
            })
            .collect(),
    }
}

/// The artifact as the checked-in JSON file holds it: pretty-printed, newline-terminated.
///
/// # Errors
/// Serialization failed, which a roster of plain strings and integers cannot cause.
pub fn artifact_json() -> Result<String, serde_json::Error> {
    let mut json = serde_json::to_string_pretty(&artifact())?;
    json.push('\n');
    Ok(json)
}
