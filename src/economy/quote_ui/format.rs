//! Integer-only formatting of exact quote rationals. Costs arrive in cents.
use crate::economy::ratio::Ratio;

fn decimal(value: Ratio, digits: u32) -> Option<String> {
    let negative = value.numer() < 0;
    let magnitude = if negative {
        value.checked_neg().ok()?
    } else {
        value
    };
    let (raw, _) = magnitude.floor_shifted(digits).ok()?;
    let scale = 10_i128.checked_pow(digits)?;
    if raw == 0 && !value.is_zero() {
        let bound = if negative { ">-" } else { "<" };
        return Some(format!(
            "{bound}0.{:0width$}1",
            0,
            width = digits as usize - 1
        ));
    }
    let sign = if negative { "-" } else { "" };
    Some(format!(
        "{sign}{}.{:0width$}",
        raw / scale,
        raw % scale,
        width = digits as usize
    ))
}

/// Hundredths as a four-place figure (`0.0106`), when it can be shown.
fn four_place(hundredths: Ratio) -> Option<String> {
    hundredths
        .checked_div(Ratio::integer(100))
        .ok()
        .and_then(|whole| decimal(whole, 4))
}

pub(super) fn cost(hundredths: Ratio) -> String {
    four_place(hundredths).unwrap_or_else(|| "see F5 (exact)".into())
}

/// A cost in hundredths as four-place COREMINE with the currency symbol (`0.0106 CMLOC`);
/// an amount too large to show points to F5 without a symbol.
pub(super) fn cost_amount(hundredths: Ratio) -> String {
    four_place(hundredths).map_or_else(
        || "see F5 (exact)".into(),
        |figure| format!("{figure} {}", crate::economy::units::LOCAL_CURRENCY_SYMBOL),
    )
}

pub(super) fn percent_value(rate: Ratio) -> Option<String> {
    rate.checked_mul(Ratio::integer(100))
        .ok()
        .and_then(|percent| decimal(percent, 2))
}

pub(super) fn percent(rate: Ratio) -> String {
    percent_value(rate).unwrap_or_else(|| "see F5 (exact)".into())
}

/// Four-place authored benchmark disclosure, distinct from the current exact quote.
pub(super) fn precise_percent(rate: Ratio) -> String {
    rate.checked_mul(Ratio::integer(100))
        .ok()
        .and_then(|percent| decimal(percent, 4))
        .unwrap_or_else(|| "unavailable".into())
}
