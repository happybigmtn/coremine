//! Exact observations supplied by the guarded production account provider.
use crate::economy::{
    account_queue::QueueProjection,
    ratio::Ratio,
    units::{AccountId, Cents, Epoch, Seq},
};

/// Cumulative finalized-book performance at an actual daily-close or current prefix.
#[derive(Clone, Debug)]
pub struct ObservedEpoch {
    pub epoch: Epoch,
    /// Cents, exact; unavailable when the comparable prefix includes an unpriced book.
    pub expected: Option<Ratio>,
    pub actual: Cents,
    /// Cents, including fractions and already including amounts subsequently claimed.
    pub distributions: Ratio,
    pub open_expected: Option<Ratio>,
}

#[derive(Clone, Debug)]
pub struct ObservedDetails {
    pub account: AccountId,
    pub seq: Option<Seq>,
    pub history: Vec<ObservedEpoch>,
    pub queue: QueueProjection,
    pub share_change_total: Option<Ratio>,
}

pub(super) fn money(value: Option<Ratio>) -> String {
    let Some(value) = value else {
        return "unavailable".into();
    };
    match value.checked_div(Ratio::integer(100)) {
        Ok(coremine) => format!(
            "{} {}",
            super::format::exact(coremine, 4),
            crate::economy::units::LOCAL_CURRENCY_SYMBOL
        ),
        Err(
            crate::economy::ratio::RatioError::Overflow
            | crate::economy::ratio::RatioError::ZeroDenominator
            | crate::economy::ratio::RatioError::Parse(_),
        ) => format!("exact {} hundredths", super::format::ratio(value)),
    }
}

pub(super) fn text(observed: &ObservedDetails) -> String {
    let mut lines = vec![
        "· Expected −ΣC · • Actual game P&L · + Distributions".into(),
        "Book outcomes are aligned to their Finalized epoch, not animation time.".into(),
    ];
    for row in &observed.history {
        lines.push(format!(
            "Epoch {} · Expected {} · Actual {} · Distributions {}",
            row.epoch.0,
            money(row.expected),
            super::format::money(row.actual),
            money(Some(row.distributions))
        ));
        lines.push(format!(
            "Open expectation {} · Rebate {}",
            money(row.open_expected),
            rebate(row)
        ));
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

fn rebate(row: &ObservedEpoch) -> String {
    let ratio = row
        .expected
        .and_then(|expected| expected.checked_neg().ok())
        .filter(|cost| cost.is_positive())
        .and_then(|cost| row.distributions.checked_div(cost).ok());
    super::format::percent(ratio)
}
