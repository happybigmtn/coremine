//! This table's values over the game-free boosted mechanism (ADR GW-0002).
use super::{
    boosted::{coup::Beats, module::Profile, outcome::pair_wins},
    cadence::{self, Branch},
};
use crate::protocol::Rate;
use craps_terminal::baccarat::rules::{Card, Winner};
use craps_terminal::boosted_baccarat::rules::{pay, Bet, Round, Settlement};
use craps_terminal::golden_wealth_baccarat::rules::RULES;
use serde_json::Value;
use std::collections::BTreeMap;

/// The table.
pub static PROFILE: Profile = Profile {
    rules: &RULES,
    name: "Touchstone Baccarat",
    round: "A coup dealt from a shoe, tested against five assay cards, with a 20% fee",
    roster_artifact: "artifacts/golden-wealth-baccarat-roster.json",
    notes: &[
        "Every chip costs its stake plus a fee of a fifth of it.",
        "Five assay cards are chosen for each coup, each marked x2, x3, x5 or x8.",
        "A winning bet's profit is multiplied by the marks of its matching cards.",
        "Player and Banker push on a Tie; the fee is kept.",
        "Late in the shoe, each Pair may hold at most a fifth of the main book.",
        "The profits of one coup are capped at 500,000.00.",
        "The mark weights are EDGE's own (authored), pending their published facts.",
    ],
    rate_refusal: cadence::rate_refusal,
    cadence: served_cadence,
    beats,
};

/// The cadence this table serves: GW-07's Normal and GW-09's Turbo (EDGE's design); Ultra is
/// listed as unavailable (a shared shoe).
#[must_use]
pub fn served_cadence() -> Value {
    cadence::table()
}

/// A drawn coup's beats at `rate`: GW-07's (Normal) or GW-09's (Turbo) schedule for its card
/// count and branch (Q101). Ultra never reaches a coup (the table refuses it, `rate_refusal`);
/// were it asked, the coup keeps Normal's beats.
#[must_use]
pub fn beats(rate: Rate, round: &Round, book: &BTreeMap<Bet, i64>) -> Beats {
    let cards = round.hand.player.len() + round.hand.banker.len();
    let branch = branch(round, book);
    let at = cadence::schedule_at(rate, cards, branch)
        .unwrap_or_else(|| cadence::schedule(cards, branch));
    Beats {
        charged: at.assay[0],
        slides: at.slides,
        faces: at.faces,
        result: at.result,
        clear: at.touchstone_clear,
        gather: at.gather,
    }
}

/// The coup's cadence branch (grill Q101, C11), chosen at the commit from the drawn coup and the
/// committed book, in order: a tie, unless a Tie stake is multiplied; boosted, when a winning
/// target on the book carries a compound mark above ×1; a losing match, when some match on the
/// losing hand tarnishes, raising no winning target's mark (grill Q-H6): a match on its first two
/// cards raises its Pair, which may win though the hand lost, so it tarnishes only when that Pair
/// did not win; a third card raises only the losing hand and the Tie; otherwise plain. Winning,
/// marks and the Pairs are the crate's own `pay`.
#[must_use]
pub fn branch(round: &Round, book: &BTreeMap<Bet, i64>) -> Branch {
    let settlements = pay(book, round, &RULES);
    let multiplied = |s: &&Settlement| !s.push && s.gross > s.stake && s.multiplier > 1;
    let boosted: Vec<Bet> = settlements
        .iter()
        .filter(multiplied)
        .map(|s| s.bet)
        .collect();
    let (player_pair, banker_pair) = pair_wins(round, &RULES);
    let losing = match round.hand.winner {
        Winner::Player => Some((&round.hand.banker, banker_pair)),
        Winner::Banker => Some((&round.hand.player, player_pair)),
        Winner::Tie => None,
    };
    let matched = |card: &Card| round.lightning.iter().any(|l| l.card == *card);
    let tarnishes = |(cards, pair_won): (&Vec<Card>, bool)| {
        cards
            .iter()
            .enumerate()
            .any(|(index, card)| matched(card) && !(index < 2 && pair_won))
    };
    if round.hand.winner == Winner::Tie && !boosted.contains(&Bet::Tie) {
        Branch::Tie
    } else if !boosted.is_empty() {
        Branch::Boosted
    } else if losing.is_some_and(tarnishes) {
        Branch::LosingMatch
    } else {
        Branch::Plain
    }
}
