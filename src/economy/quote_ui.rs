//! Read-only pre-commit quote presentation (CLIENT §5; ticket25).
mod books;
mod disclosures;
mod format;
mod inspector;
mod limits;
mod policy;
mod terms;

pub use inspector::Inspector;

/// Whole-book display for independent D70 commitments, without inventing a joint quote.
#[must_use]
pub fn books_line(preview: &Result<Vec<Quote>, PreviewError>, width: u16) -> Line<'static> {
    books::line(preview, width)
}

/// The actual first refusal returned by an ordered admission projection.
#[must_use]
pub fn projected_refusal(refused: &crate::economy::journal::events::Refused) -> String {
    refusal_message(refused.reason, refused.live_limit)
}

/// Checks the actual projected book without reserving funds or recording a refusal.
#[must_use]
pub fn candidate_refusal(
    wallet: Option<&Wallet>,
    projected: Result<crate::economy::quote::types::QuoteRequest, String>,
    rules: &impl crate::economy::quote::validate::ValidateBook,
) -> Option<String> {
    let wallet = wallet?;
    let request = match projected {
        Ok(request) => request,
        Err(error) => return Some(format!("Refused before deal: {error}")),
    };
    let result = wallet
        .preview(&request, rules)
        .map_err(crate::economy::owner::EconomyError::from)
        .and_then(|quote| wallet.preflight(&quote, rules));
    match result {
        Ok(verdict) => refusal(&verdict),
        Err(error) => Some(format!("Refused before deal: {error}")),
    }
}

/// One wording for a read-only admission refusal, including its actual numeric limit.
#[must_use]
pub fn refusal(verdict: &crate::economy::admission::Verdict) -> Option<String> {
    use crate::economy::admission::Verdict;
    match verdict {
        Verdict::Accept(_) => None,
        Verdict::Refuse { reason, live_limit } => Some(refusal_message(*reason, *live_limit)),
    }
}

fn refusal_message(
    reason: crate::economy::journal::events::RefusalReason,
    limit: Option<crate::economy::units::Cents>,
) -> String {
    let reason = crate::economy::adapter::refusal_reason(reason);
    let Some(maximum) = limit else {
        return format!("Refused before deal: {reason}");
    };
    let capacity = if maximum == crate::economy::units::Cents::ZERO {
        " · unavailable at current house capacity"
    } else {
        ""
    };
    format!(
        "Refused before deal: {reason} · max {}{capacity}",
        crate::presentation::money(maximum.0)
    )
}

use crate::{
    economy::{
        adapter::{PreviewError, Wallet},
        quote::types::{Eligibility, Quote},
    },
    presentation::{GOLD, MUTED},
};
use ratatui::{style::Style, text::Line};

/// The aggregate book comes from the adapter, including its mandatory fees and joint law.
#[must_use]
pub fn book_line(preview: &Result<Quote, PreviewError>, width: u16) -> Line<'static> {
    let text = match preview {
        Ok(quote) => {
            let terms = &quote.terms;
            let stake = terms.stake.checked_add(terms.fees).map_or_else(
                || "see F5".into(),
                |total| crate::presentation::money(total.0),
            );
            let cost = terms
                .pricing
                .cost()
                .map_or_else(|| "unpriced".into(), format::cost_amount);
            let earning = match terms.eligibility {
                Eligibility::Earns => format!("earns ≈{} EDGE", format::cost(terms.credit)),
                Eligibility::NoEdge(_)
                | Eligibility::TestnetOnly(_)
                | Eligibility::NotOfferedForValue(_) => "no EDGE".into(),
            };
            let full = format!("Book {stake} · cost {cost} · {earning}");
            if Line::from(full.as_str()).width() <= usize::from(width) {
                full
            } else {
                format!(
                    "Book {stake} · C {cost} · {}",
                    earning.replace("earns ", "+")
                )
            }
        }
        Err(PreviewError::Quote(crate::economy::quote::QuoteError::EmptyBook)) => {
            "Book empty".into()
        }
        Err(_) => "Book unpriced · F5 for reason".into(),
    };
    let text = if Line::from(text.as_str()).width() <= usize::from(width) {
        text
    } else {
        "Book figures · F5".into()
    };
    Line::from(text).style(Style::default().fg(GOLD))
}

/// The two menu rows describe a real quote; they never issue credit or write events.
#[derive(Clone)]
pub struct QuoteRows {
    cost: String,
    compact: String,
    essential: String,
    brief: String,
    disclosure: String,
    details: Vec<String>,
}

impl QuoteRows {
    /// Projects a game's existing preview result. Missing prices remain explicitly unknown.
    #[must_use]
    pub fn new(preview: &Result<Quote, PreviewError>, wallet: Option<&Wallet>) -> Self {
        match preview {
            Ok(quote) => {
                let mut rows = Self::quoted(quote);
                rows.details = terms::details(quote, wallet);
                let disclosures = disclosures::all(quote, wallet);
                rows.details.extend(disclosures.iter().cloned());
                rows.disclosure = disclosures.join("\n");
                rows
            }
            Err(error) => Self {
                cost: "Cost unpriced · no EDGE · F5 for reason".into(),
                compact: "unpriced · no EDGE · F5".into(),
                essential: "unpriced · no EDGE · F5".into(),
                brief: "unpriced · no EDGE · F5".into(),
                disclosure: error.to_string(),
                details: vec![error.to_string()],
            },
        }
    }

    fn quoted(quote: &Quote) -> Self {
        let terms = &quote.terms;
        let cost = terms
            .pricing
            .cost()
            .map_or_else(|| "unpriced".into(), format::cost_amount);
        let rate = terms.rate_all_in.map_or_else(
            || "unknown edge".into(),
            |rate| format!("{}%", format::percent(rate)),
        );
        let rate = if terms.fees.0 > 0 {
            let stake_rate = terms.rate_stake.map_or_else(
                || "unknown".into(),
                |rate| format!("{}%", format::percent(rate)),
            );
            format!("{rate} all-in · {stake_rate} stake")
        } else {
            rate
        };
        let earning = disclosures::eligibility(terms.eligibility).map_or_else(
            || format!("earns ≈{} EDGE", format::cost(terms.credit)),
            |reason| format!("no EDGE · {reason}"),
        );
        Self {
            cost: format!("Cost {cost} · {rate} · {earning}"),
            compact: format!("{cost} · {rate} · {}", earning.replace("earns ", "+")),
            essential: format!("{cost} · {earning} · F5"),
            brief: format!(
                "{cost} · {} · F5",
                if terms.eligibility == Eligibility::Earns {
                    "earns EDGE; complete figures"
                } else {
                    "no EDGE"
                }
            ),
            disclosure: disclosures::authored(terms.game).map_or_else(
                || "F5 · full pre-commit quote".into(),
                |model| format!("AUTHORED {model}"),
            ),
            details: Vec::new(),
        }
    }

    /// Complete rows only: an oversized value moves to F5 instead of being clipped.
    #[must_use]
    pub fn lines(&self, available_width: u16) -> [Line<'static>; 2] {
        let width = usize::from(available_width);
        let row = if Line::from(self.cost.as_str()).width() <= width {
            self.cost.clone()
        } else if Line::from(self.compact.as_str()).width() <= width {
            self.compact.clone()
        } else if Line::from(self.essential.as_str()).width() <= width {
            self.essential.clone()
        } else if Line::from(self.brief.as_str()).width() <= width {
            self.brief.clone()
        } else {
            "Cost and EDGE · F5 for complete figures".into()
        };
        let disclosure = disclosures::row(&self.disclosure, width);
        [
            Line::from(row).style(Style::default().fg(GOLD)),
            Line::from(disclosure).style(Style::default().fg(MUTED)),
        ]
    }
}

/// Complete read-only first-round terms, house context and current per-target limits.
#[must_use]
pub fn precommit_rows(
    quote: &Quote,
    wallet: &Wallet,
    rules: &dyn crate::economy::quote::validate::ValidateBook,
) -> Vec<String> {
    let mut rows = terms::details(quote, Some(wallet));
    rows.extend(limits::rows(quote, wallet, rules));
    rows
}
