//! The terminal's draw closure through the table seat, followed by the crate's settlement.
//! Each step is stamped at the beats the table's profile lays for the drawn coup.
use super::{book::Book, outcome, shoe};
use crate::{
    backend::BackendRefusal,
    protocol::Refusal,
    seat::{journal_mark, journaled_live_limit, refusal_text, rule_name, Played, Step, TableSeat},
};
use craps_terminal::boosted_baccarat::{
    economy,
    rules::{pay, Bet, Round},
};
use craps_terminal::economy::units::Cents;
use serde_json::json;
use std::collections::BTreeMap;

/// When one coup's public steps are revealed, in ms from `committed`: the table's cadence for
/// this coup, chosen by its profile from the drawn coup and the committed book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beats {
    /// The coup's `game_state` (the cards it charged).
    pub charged: u64,
    /// The four face-down slides: Player, Banker, Player, Banker.
    pub slides: [u64; 4],
    /// Each face in turn order: Player 1, Player 2, Banker 1, Banker 2, then the cards dealt
    /// fifth and sixth, which land face down and turn at once.
    pub faces: Vec<u64>,
    /// `outcome_determined`.
    pub result: u64,
    /// The clearing `game_state {charged: []}`.
    pub clear: u64,
    /// The post-coup `shoe` (the gather).
    pub gather: u64,
}

/// Deals face down in shoe order and turns Player, then Banker, then any third cards, at
/// `beats`.
#[must_use]
pub fn card_steps(round: &Round, beats: &Beats) -> Vec<Step> {
    let hand = &round.hand;
    let mut steps = Vec::new();
    let cards = |spot: &str| {
        if spot == "player" {
            &hand.player
        } else {
            &hand.banker
        }
    };
    for ((spot, index), at) in [("player", 0), ("banker", 0), ("player", 1), ("banker", 1)]
        .into_iter()
        .zip(beats.slides)
    {
        steps.push(Step::Dealt {
            spot: spot.into(),
            index,
            card: None,
            offset_ms: at,
        });
    }
    for ((spot, index), at) in [("player", 0), ("player", 1), ("banker", 0), ("banker", 1)]
        .into_iter()
        .zip(beats.faces.iter().copied())
    {
        steps.push(Step::Turned {
            spot: spot.into(),
            index,
            card: outcome::public(cards(spot)[index as usize]),
            offset_ms: at,
        });
    }
    let thirds = ["player", "banker"]
        .into_iter()
        .filter_map(|spot| cards(spot).get(2).map(|card| (spot, *card)));
    for ((spot, card), at) in thirds.zip(beats.faces.iter().skip(4).copied()) {
        steps.push(Step::Dealt {
            spot: spot.into(),
            index: 2,
            card: None,
            offset_ms: at,
        });
        steps.push(Step::Turned {
            spot: spot.into(),
            index: 2,
            card: outcome::public(card),
            offset_ms: at,
        });
    }
    steps
}

/// Plays only through the seat; a refused book never advances the crate's generator.
///
/// # Errors
/// The seat refused before admission, or the crate could not settle its own draw.
pub fn play(
    book: &mut Book,
    seat: &TableSeat,
    number: &mut u32,
    beats: impl FnOnce(&Round, &BTreeMap<Bet, i64>) -> Beats,
) -> Result<Vec<Step>, Refusal> {
    let before = shoe::view(&book.table, *number);
    book.table.reshuffle_if_short();
    if shoe::view(&book.table, *number) != before {
        return Err(Refusal::new(
            "shoe_changed",
            "The shoe changed before this coup could be accepted",
            None,
        ));
    }
    let late_shoe_before = book.late_shoe();
    let committed_line = book.fee_line();
    let stakes = book.table.book.clone();
    let rules = book.rules();
    let request = economy::request(&book.table, &stakes)
        .map_err(|_| Refusal::new("invalid_book", "The table could not quote this book", None))?;
    let validation = economy::rules(rules);
    // Where this play's journal begins, so a refusal carries the live limit it journaled.
    let from = journal_mark(seat.wallet());
    let played = seat.play(request, &validation, || {
        let round = book.table.next_round();
        let gross = pay(&stakes, &round, rules).iter().map(|s| s.gross).sum();
        (round, Cents(gross))
    })?;
    match played {
        Played::Refused(reason) => Ok(vec![Step::Refused(BackendRefusal {
            reason: refusal_text(reason),
            rule: rule_name(reason),
            live_limit: journaled_live_limit(seat.wallet(), from, reason),
        })]),
        Played::Drawn(drawn) => {
            let (value, returns) = outcome::outcome(
                &drawn.outcome,
                &stakes,
                rules,
                *number,
                book.table.history.len() + 1,
            );
            let at = beats(&drawn.outcome, &stakes);
            // The reveal holds the committed book's fee line; the clear carries the next book's.
            let mut reveal = vec![Step::GameState {
                state: json!({
                    "charged": value["charged"],
                    "late_shoe": late_shoe_before,
                    "book": committed_line,
                }),
                offset_ms: Some(at.charged),
            }];
            reveal.extend(card_steps(&drawn.outcome, &at));
            reveal.push(Step::Outcome {
                outcome: value,
                returns,
                offset_ms: at.result,
            });
            // The crate's own check after settlement decides a new shoe; its counter starting
            // again is the sign, so this slot keeps no copy of the threshold.
            let dealt = book.table.cards_dealt;
            book.settle_drawn(drawn.outcome.clone())?;
            if book.table.cards_dealt < dealt {
                *number += 1;
            }
            // The charged cards clear before the cards are gathered, so the clearing state is
            // revealed first and no stamp goes back.
            let mut steps = drawn.steps(reveal);
            steps.push(Step::GameState {
                state: book.state(),
                offset_ms: Some(at.clear),
            });
            steps.push(Step::Shoe {
                view: shoe::view(&book.table, *number),
                offset_ms: Some(at.gather),
            });
            Ok(steps)
        }
    }
}
