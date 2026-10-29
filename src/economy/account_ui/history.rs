use super::{format, AccountSnapshot, EpochHistory};

pub(super) fn text(snapshot: &AccountSnapshot) -> String {
    if let Some(observed) = &snapshot.observed {
        return super::observed::text(observed);
    }
    let Some(details) = &snapshot.details else {
        return "History unavailable · missing values are not zero".into();
    };
    if details.history.is_empty() {
        return "History unavailable · no observed epochs supplied".into();
    }
    let mut lines = vec!["· Expected −ΣC · • Actual game P&L · + Distributions".into()];
    for row in &details.history {
        lines.push(row_text(row));
        if let Some(open) = row.open_expectation {
            lines.push(format!(
                "Open expectation {} (settlement-aligned)",
                format::money(open)
            ));
        }
    }
    lines.push(
        concat!(
            "Actual game P&L excludes deposits (mined or transferred), withdrawals, ",
            "distributions and capital events.",
        )
        .into(),
    );
    lines.join("\n")
}

fn row_text(row: &EpochHistory) -> String {
    format!(
        "Epoch {} · Expected {} · Actual {} · Distributions {} · Rebate {}",
        row.epoch.0,
        format::optional_money(row.expected, false),
        format::optional_money(row.actual, false),
        format::optional_money(row.distributions, true),
        format::percent(row.rebate)
    )
}
