use super::{numbers, RunQuote};
use crate::economy::quote::types::{Eligibility, GameId, NoEdgeReason, QuoteRequest};

pub(super) fn rows(quote: &RunQuote, request: &QuoteRequest) -> Vec<String> {
    let mut rows = vec![
        format!("C_run: {}", numbers::chips(quote.cost)),
        format!("Stake rate: {}", numbers::rate(quote.rate_stake)),
        format!("All-in rate: {}", numbers::rate(quote.rate_all_in)),
        format!("Expected stake: {}", numbers::amount(quote.expected_stake)),
        format!("Expected fees: {}", numbers::amount(quote.expected_fees)),
        format!("max extra stake {}", numbers::money(quote.max_extra_stake)),
        format!("Worst outlay: {}", numbers::money(quote.worst_outlay)),
        format!("Run max liability: {}", numbers::money(quote.max_liability)),
        format!(
            "Largest round: {}",
            numbers::money(quote.largest_round_profit)
        ),
        format!(
            "Unclipped Run max profit: {}",
            numbers::money(quote.sum_max_profit)
        ),
        "EDGE credited per round at κ = 1 as each book completes".into(),
    ];
    if let Some(first) = quote.rounds.first() {
        rows.push(format!(
            "Model ID: {} · policy hash: {}",
            first.terms.model_id, first.terms.policy_hash
        ));
        rows.push(format!(
            "EDGE eligibility: {}",
            eligibility(first.terms.eligibility)
        ));
        if let Some(model) = authored(first.terms.game) {
            rows.push(format!("AUTHORED {model}"));
        }
        rows.extend(request.legs.iter().map(|leg| {
            format!(
                "Placed {} {:?}: {}",
                leg.family,
                leg.target,
                numbers::money(leg.stake)
            )
        }));
    }
    rows.extend([
        concat!(
            "expected cost is already built into the payout; it is not an extra charge, ",
            "and a fee is counted once"
        )
        .into(),
        concat!(
            "your stake is never queued; a win may wait in order behind earlier wins; ",
            "it is paid as house income and the listed backstops allow"
        )
        .into(),
    ]);
    rows
}
fn authored(game: GameId) -> Option<&'static str> {
    match game {
        GameId::XxxtremeLightningRoulette => {
            Some(crate::xxxtreme_lightning_roulette::rules::MODEL_ID)
        }
        GameId::MegaBall => Some(crate::mega_ball::rules::MODEL_ID),
        GameId::Craps
        | GameId::Baccarat
        | GameId::AmericanRoulette
        | GameId::Blackjack
        | GameId::LightningBaccarat
        | GameId::GoldenWealthBaccarat
        | GameId::LightningBlackjack
        | GameId::DragonTiger
        | GameId::DreamCatcher => None,
    }
}
fn eligibility(value: Eligibility) -> String {
    match value {
        Eligibility::Earns => "earns EDGE".into(),
        Eligibility::NoEdge(reason) => format!("no EDGE · {}", no_edge(reason)),
        Eligibility::TestnetOnly(reason) => format!("testnet only · {reason:?}"),
        Eligibility::NotOfferedForValue(reason) => format!("not offered for value · {reason:?}"),
    }
}
fn no_edge(reason: NoEdgeReason) -> String {
    match reason {
        NoEdgeReason::NonPositiveCost => "non-positive cost".into(),
        NoEdgeReason::OddsWithoutCost => "true odds".into(),
        NoEdgeReason::CapBasisOpen => "cap basis open".into(),
        NoEdgeReason::Unpriced(reason) => format!("unpriced · {reason:?}"),
    }
}

pub(super) fn wrap(rows: &[String], width: usize) -> Vec<String> {
    rows.iter()
        .flat_map(|row| wrap_line(row, width.max(1)))
        .collect()
}
fn wrap_line(text: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        append_word(word, width, &mut line, &mut rows);
    }
    if !line.is_empty() {
        rows.push(line);
    }
    rows
}
fn append_word(word: &str, width: usize, line: &mut String, rows: &mut Vec<String>) {
    if !line.is_empty() && line.chars().count() + word.chars().count() + 1 > width {
        rows.push(std::mem::take(line));
    }
    for ch in word.chars() {
        if line.chars().count() == width {
            rows.push(std::mem::take(line));
        }
        line.push(ch);
    }
    if line.chars().count() < width {
        line.push(' ');
    }
}
