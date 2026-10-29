//! A drawn Gilt Ball round's public form (MB-05; spec "A draw's steps", grill Q62–Q66, ADR
//! 0001): the compact outcome with each card's credited gross by card ID, the draw facts, and
//! the Result's offset from the commit that both carry.
use super::{cadence, facts};
use crate::{
    protocol::{PublicBook, Rate, Refusal},
    seat::Step,
};
use craps_terminal::mega_ball::rules::{Round, LINE_BASE};
use serde_json::{json, Value};

/// What the module reveals of one drawn round.
#[derive(Debug)]
pub struct Revealed {
    /// The `outcome` step, stamped at the Result.
    pub outcome: Step,
    /// The draw facts (ADR 0001's normative shape), for the `game_state` step.
    pub facts: Value,
    /// The Result's offset from the commit, which the facts' `game_state` shares.
    pub offset_ms: u64,
}

/// The compact outcome (grill Q63, F11): the twenty balls in order, the gilt balls with their
/// multipliers, how many cards returned anything, the lines complete over every card, the most
/// on one card, whether the shared cap bound, and whether a gilt ball raised any card's return
/// (CR-MB8: a boosted card is strictly above its unboosted line pay, every multiplier being at
/// least ×2; the rule crate's own amounts, before the cap).
fn compact(round: &Round, credited: &[i64]) -> Value {
    let drawn: Vec<u8> = round
        .balls
        .iter()
        .copied()
        .chain(round.megas.iter().map(|ball| ball.number))
        .collect();
    let lines: Vec<usize> = round
        .cards
        .iter()
        .map(|card| card.lines(&drawn).len())
        .collect();
    let gilt: Vec<Value> = round
        .megas
        .iter()
        .map(|ball| json!({ "number": ball.number, "multiplier": ball.multiplier }))
        .collect();
    let uncapped = round.uncapped_returns();
    let top = LINE_BASE.len() - 1;
    let gilded = uncapped
        .iter()
        .zip(&lines)
        .any(|(gross, n)| *gross > round.stake_cents * LINE_BASE[(*n).min(top)]);
    json!({
        "balls": round.balls,
        "gilt": gilt,
        "winning_cards": credited.iter().filter(|gross| **gross > 0).count(),
        "lines": lines.iter().sum::<usize>(),
        "best_lines": lines.iter().copied().max().unwrap_or(0),
        "capped": credited != uncapped.as_slice(),
        "gilded": gilded,
    })
}

/// Reveals `round`, drawn for the cards `ids` names in purchase order, as committed book
/// `book_id` (the ledger's public book ID) at Playback Rate `rate` (the Result's offset is that
/// rate's): every amount and line through the rule crate.
///
/// # Errors
/// When the round is not one the rules accept (a drawn round always is).
pub fn reveal(
    ids: &[String],
    round: &Round,
    book_id: &str,
    rate: Rate,
) -> Result<Revealed, Refusal> {
    let invalid = |e: String| Refusal::new("economy_error", format!("Economy error: {e}"), None);
    let credited = round.returns().map_err(invalid)?;
    let facts = facts::facts(ids, round).map_err(invalid)?;
    let facts = serde_json::to_value(&facts).map_err(|e| invalid(e.to_string()))?;
    let offset_ms = cadence::result_offset(book_id, rate, round.megas.len());
    // Grill Q64: each card's credited gross by its ID; a card that returned nothing is omitted.
    let returns: PublicBook = ids
        .iter()
        .zip(&credited)
        .filter(|(_, gross)| **gross > 0)
        .map(|(id, gross)| (id.clone(), *gross))
        .collect();
    Ok(Revealed {
        outcome: Step::Outcome {
            outcome: compact(round, &credited),
            returns,
            offset_ms,
        },
        facts,
        offset_ms,
    })
}

/// The IDs of `count` cards in purchase order, as the book names a first purchase's cards
/// (the module passes the book's own session IDs; MB-03).
#[cfg(test)]
#[must_use]
pub fn ids(count: usize) -> Vec<String> {
    (1..=count).map(|n| format!("card-{n}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use craps_terminal::mega_ball::rules::{Card, Generator, Mega};

    /// A drawn round on generated cards: balls 1..=20 in order and the gilt balls given.
    fn round(cards: usize, megas: &[(u8, u16)]) -> Round {
        let mut generator = Generator::new(42);
        Round {
            cards: (0..cards).map(|_| generator.card()).collect::<Vec<Card>>(),
            stake_cents: 1,
            balls: (1..=20).collect(),
            megas: megas
                .iter()
                .map(|&(number, multiplier)| Mega { number, multiplier })
                .collect(),
        }
    }

    #[test]
    fn the_served_facts_are_the_draw_facts_function_on_the_same_round() {
        for (cards, megas) in [(1, vec![(30, 5)]), (5, vec![(30, 10), (41, 25)])] {
            let r = round(cards, &megas);
            let ids = ids(cards);
            let revealed =
                reveal(&ids, &r, "7", Rate::Normal).unwrap_or_else(|e| unreachable!("{e:?}"));
            let direct = facts::facts(&ids, &r).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(
                revealed.facts,
                serde_json::to_value(direct).unwrap_or_default()
            );
        }
    }

    #[test]
    fn the_result_offset_is_the_cadences_for_the_book_id_rate_and_gilt_count() {
        for rate in [Rate::Normal, Rate::Turbo] {
            let one = reveal(&ids(1), &round(1, &[(30, 5)]), "11", rate).map(|r| r.offset_ms);
            let two =
                reveal(&ids(1), &round(1, &[(30, 5), (41, 5)]), "11", rate).map(|r| r.offset_ms);
            assert_eq!(one.ok(), Some(cadence::result_offset("11", rate, 1)));
            assert_eq!(two.ok(), Some(cadence::result_offset("11", rate, 2)));
        }
    }

    /// The `outcome` step is the compact outcome, stamped at the same offset as the facts.
    #[test]
    fn the_outcome_step_is_compact_and_stamped_at_the_result() {
        let r = round(2, &[(30, 5)]);
        let revealed =
            reveal(&ids(2), &r, "11", Rate::Normal).unwrap_or_else(|e| unreachable!("{e:?}"));
        match &revealed.outcome {
            Step::Outcome {
                outcome, offset_ms, ..
            } => {
                assert_eq!(*offset_ms, revealed.offset_ms);
                let keys: Vec<&String> = outcome
                    .as_object()
                    .map(|o| o.keys().collect())
                    .unwrap_or_default();
                for key in [
                    "balls",
                    "gilt",
                    "winning_cards",
                    "lines",
                    "best_lines",
                    "capped",
                    "gilded",
                ] {
                    assert!(keys.iter().any(|k| *k == key), "{key}: {outcome}");
                }
            }
            other => unreachable!("not an outcome step: {other:?}"),
        }
    }

    /// A card whose column `c` holds `c·10+1`…`c·10+5` top to bottom (the free centre aside):
    /// balls 11–15 complete column 1; 1, 2, 4, 5 leave column 0 waiting on 3.
    fn worked(gilt: u8) -> Round {
        let numbers = std::array::from_fn(|i| {
            let (col, row) = (i / 5, i % 5);
            if i == 12 {
                0
            } else {
                u8::try_from(col * 10 + row + 1).unwrap_or(0)
            }
        });
        Round {
            cards: vec![Card { numbers }],
            stake_cents: 1,
            balls: [1, 2, 4, 5].into_iter().chain(11..=26).collect(),
            megas: vec![Mega {
                number: gilt,
                multiplier: 5,
            }],
        }
    }

    fn gilded(round: &Round) -> Value {
        match reveal(&ids(1), round, "11", Rate::Normal).map(|r| r.outcome) {
            Ok(Step::Outcome { outcome, .. }) => outcome["gilded"].clone(),
            other => unreachable!("{other:?}"),
        }
    }

    /// CR-MB8 item 4: `gilded` says whether a gilt ball raised a card's return. Gilt 3 completes
    /// column 0 and lies on it (two lines, the boosted one ×5); gilt 45 lies on no line.
    #[test]
    fn the_outcome_records_whether_a_gilt_ball_raised_a_cards_return() {
        assert_eq!(gilded(&worked(3)), json!(true));
        assert_eq!(gilded(&worked(45)), json!(false));
    }
}
