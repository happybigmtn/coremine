//! The slot of `lightning-baccarat` (ADR 0001): this directory is
//! the game's own. The module wraps the boosted rule crate and is written generic
//! over its `&'static Rules` (grill Q53), with this game's values in one place ([`GAME`]),
//! so that a later boosted server kit is a mechanical extraction. Split by concern so the
//! game's lanes merge cleanly (grill F20): [`book`] (the book over the crate's `Table`),
//! [`refusals`] (the codes), [`roster`] (names, payout lines and the roster artifact) and
//! [`module`], which only wires them to the shared grammar.
//!
//! The walking skeleton (LB-02) opens it as a table-drawn module on the table seat:
//! [`coup`] writes a coup's public shape (ADR LB-0001) in seam S3's cards, [`shoe`] its
//! shoe view, and [`statistics`] reads the outcome back. [`cadence`] is the measured Normal
//! cadence the steps are stamped with (LB-07).
pub mod book;
pub mod cadence;
pub mod coup;
pub mod module;
pub mod notes;
pub mod refusals;
pub mod roads;
pub mod roster;
pub mod shoe;
pub mod statistics;

use crate::game::{GameRegistry, TableListing};
use craps_terminal::boosted_baccarat::rules::Bet;
use craps_terminal::economy::quote::types::GameId;

/// This game's values: the rules it wraps and the words it shows.
pub struct Game {
    /// The rule crate's table rules.
    pub rules: &'static craps_terminal::boosted_baccarat::rules::Rules,
    /// The economy's name for the table.
    pub id: GameId,
    /// The working title (ADR 0008; brief §2).
    pub name: &'static str,
    /// The round in one line (grill Q11).
    pub round: &'static str,
    /// Each target's words, in roster order.
    pub targets: [TargetWords; 5],
}

/// What a target is called and what its spot says it pays.
pub struct TargetWords {
    pub bet: Bet,
    pub name: &'static str,
    /// What the felt prints under the name (brief §3).
    pub printed: &'static str,
    /// The hover's payout line (grill Q41), with the charge.
    pub payout: &'static str,
}

/// This table's values. Its name is seam S1's working title (ADR 0008), which the shared
/// lobby test pins and the slot boundary recognises; the brief's title arrives with the
/// lobby row change LB-02 asks the coordinator for.
pub static GAME: Game = Game {
    rules: &craps_terminal::lightning_baccarat::rules::RULES,
    id: GameId::LightningBaccarat,
    name: "Baccarat with multiplier cards",
    round: "a coup dealt from a shoe, with charged cards and a 20% fee",
    targets: [
        TargetWords {
            bet: Bet::Player,
            name: "Player",
            printed: "1:1",
            payout: "1:1 × charge",
        },
        TargetWords {
            bet: Bet::Banker,
            name: "Banker",
            printed: "0.95:1",
            payout: "0.95 + 1:1 × charge",
        },
        TargetWords {
            bet: Bet::Tie,
            name: "Tie",
            printed: "5:1",
            payout: "5:1 × charge",
        },
        TargetWords {
            bet: Bet::PlayerPair,
            name: "Player Pair",
            printed: "9:1",
            payout: "9:1 × charge",
        },
        TargetWords {
            bet: Bet::BankerPair,
            name: "Banker Pair",
            printed: "9:1",
            payout: "9:1 × charge",
        },
    ],
};

/// Lists the table, open where the backend offers a table seat: table-drawn, its Runs and
/// projection the economy's own "rounds share a shoe".
pub fn register(registry: &mut GameRegistry) {
    let listing = TableListing::open(GAME.id, GAME.name, GAME.round).table_drawn();
    // Replaced by the table-chance shoe when a seat opens it.
    registry.register(listing, || Box::new(module::LightningBaccarat::new(0)));
}
