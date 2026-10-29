//! D70 books retain their individual identities; only display totals are added.
use super::{format, PreviewError, Quote};
use crate::{
    economy::{ratio::Ratio, units::Cents},
    presentation::GOLD,
};
use ratatui::{style::Style, text::Line};

struct Totals {
    stake: Cents,
    cost: Option<Ratio>,
    credit: Ratio,
}

fn totals(quotes: &[Quote]) -> Option<Totals> {
    let mut total = Totals {
        stake: Cents::ZERO,
        cost: Some(Ratio::ZERO),
        credit: Ratio::ZERO,
    };
    for quote in quotes {
        total.stake = total
            .stake
            .checked_add(quote.terms.stake)?
            .checked_add(quote.terms.fees)?;
        total.credit = total.credit.checked_add(quote.terms.credit).ok()?;
        total.cost = match (total.cost, quote.terms.pricing.cost()) {
            (Some(sum), Some(cost)) => Some(sum.checked_add(cost).ok()?),
            (Some(_) | None, None) | (None, Some(_)) => None,
        };
    }
    Some(total)
}

pub(super) fn text(preview: &Result<Vec<Quote>, PreviewError>) -> String {
    let Ok(quotes) = preview else {
        return "Book unpriced · F5 for reason".into();
    };
    if quotes.is_empty() {
        return "Book empty".into();
    }
    let Some(total) = totals(quotes) else {
        return "Book figures unavailable · F5".into();
    };
    let cost = total
        .cost
        .map_or_else(|| "unpriced".into(), format::cost_amount);
    let earning = if total.credit > Ratio::ZERO {
        format!("earns ≈{} EDGE", format::cost(total.credit))
    } else {
        "no EDGE".into()
    };
    format!(
        "Book {} · cost {cost} · {earning}",
        crate::presentation::money(total.stake.0)
    )
}

pub(super) fn line(preview: &Result<Vec<Quote>, PreviewError>, width: u16) -> Line<'static> {
    let mut text = text(preview);
    if Line::from(text.as_str()).width() > usize::from(width) {
        text = text.replace("cost ", "C ").replace("earns ", "+");
    }
    if Line::from(text.as_str()).width() > usize::from(width) {
        text = "Book figures · F5".into();
    }
    Line::from(text).style(Style::default().fg(GOLD))
}
