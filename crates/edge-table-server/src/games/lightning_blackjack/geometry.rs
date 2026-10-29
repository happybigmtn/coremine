//! The table geometry (grill log Q159): where cards leave the shoe and land on EDGE's writing
//! table, in metres. The server's cadence times each card's flight from these distances
//! (LJ-07) and the 3D stage builds the table to them (LJ-06), so both read one artifact,
//! `artifacts/lightning-blackjack-geometry.json`, which a test keeps equal to
//! [`artifact_json`].
//!
//! Frame: right-handed, y up, the origin at the centre of the leather top's surface, +x to the
//! seated player's right, +z towards the player. The reference's rig is left-handed; its fan
//! offsets are mirrored in z.
use serde::{Deserialize, Serialize};

/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 1;

/// The artifact's file name under `crates/edge-table-server/artifacts/`.
pub const FILE: &str = "lightning-blackjack-geometry.json";

/// A point in metres, `[x, y, z]`.
pub type Point = [f64; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Geometry {
    pub schema: u32,
    pub units: String,
    pub frame: String,
    pub source: String,
    pub table: Top,
    /// Where a card leaves the shoe: its mouth, on the low deck at the dealer's edge, at the
    /// player's right.
    pub shoe_mouth: Point,
    /// The Main spot's centre, where the chips and the keeper stand.
    pub spot: Point,
    /// The player's hand before any split.
    pub hand: Fan,
    /// The two hands after the one split, `hand-1/1` at left and `hand-1/2` at right.
    pub split: [Fan; 2],
    pub dealer: Dealer,
    /// Where the collected cards go: the tray on the deck at the player's left.
    pub discard: Point,
}

/// The leather top.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Top {
    pub width: f64,
    pub depth: f64,
}

/// A hand's cards: the first card's centre and the offset of each next card.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fan {
    pub spot: String,
    pub first: Point,
    pub step: Point,
}

impl Fan {
    /// The centre of the hand's `index`th card (0 is the first).
    #[must_use]
    pub fn card(&self, index: usize) -> Point {
        let k = f64::from(u32::try_from(index).unwrap_or(u32::MAX));
        [
            self.first[0] + k * self.step[0],
            self.first[1] + k * self.step[1],
            self.first[2] + k * self.step[2],
        ]
    }
}

/// The dealer's cards: the up card, the hole card, then the draws.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dealer {
    pub up: Point,
    pub hole: Point,
    /// The third card onwards: its first position and the offset of each next one.
    pub draw: Fan,
}

/// The distance between two points, in metres.
#[must_use]
pub fn distance(a: Point, b: Point) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// The reference's player fan, mirrored in z: each card 21 mm right, 1 mm up and 21 mm away
/// from the player (research §2).
const FAN_STEP: Point = [0.021, 0.001, -0.021];

/// The table's geometry.
#[must_use]
pub fn artifact() -> Geometry {
    Geometry {
        schema: SCHEMA,
        units: "metres".into(),
        frame: "right-handed, y up; origin at the centre of the leather top's surface; +x to the \
                seated player's right; +z towards the player"
            .into(),
        source: "EDGE's writing table (the designer's brief §3.2: a rectangular leather top, the \
                 shoe at the player's right and the discard tray at the left on a low ebony deck \
                 at the dealer's edge). The dealer's 0.07 m spread, its 0.021 m draw step and the \
                 player's fan are the reference's code constants (REA research §2, mirrored in z); \
                 the reference's shoe and spot distances were not recovered (research §4), so the \
                 shoe, spot and tray positions are EDGE's own."
            .into(),
        table: Top {
            width: 1.6,
            depth: 0.95,
        },
        shoe_mouth: [0.56, 0.09, -0.33],
        spot: [0.0, 0.0, 0.28],
        hand: Fan {
            spot: "hand-1/1".into(),
            first: [0.0, 0.0, 0.1],
            step: FAN_STEP,
        },
        split: [
            Fan {
                spot: "hand-1/1".into(),
                first: [-0.1, 0.0, 0.1],
                step: FAN_STEP,
            },
            Fan {
                spot: "hand-1/2".into(),
                first: [0.1, 0.0, 0.1],
                step: FAN_STEP,
            },
        ],
        dealer: Dealer {
            up: [-0.035, 0.0, -0.2],
            hole: [0.035, 0.0, -0.2],
            draw: Fan {
                spot: "dealer".into(),
                first: [0.056, 0.0, -0.2],
                step: [0.021, 0.0, 0.0],
            },
        },
        discard: [-0.56, 0.05, -0.36],
    }
}

/// The artifact as checked in: pretty JSON with a trailing newline.
///
/// # Errors
/// Serialisation failed.
pub fn artifact_json() -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(&artifact()).map(|json| json + "\n")
}
