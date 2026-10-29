use crate::economy::{ratio::Ratio, units::Cents};

/// An amount in hundredths of a COREMINE, as the shared quote panel prints it
/// (`10.00 CMLOC`; CM-05, restated here by CM-50).
pub(super) fn money(value: Cents) -> String {
    crate::presentation::money(value.0)
}
pub(super) fn chips(value: Ratio) -> String {
    match value.checked_div(Ratio::integer(100)) {
        Ok(coins) => format!(
            "{coins} {} (exact)",
            crate::economy::units::LOCAL_CURRENCY_SYMBOL
        ),
        Err(_) => format!(
            "{value} hundredths (exact; {} conversion overflow)",
            crate::economy::units::LOCAL_CURRENCY_SYMBOL
        ),
    }
}
pub(super) fn amount(value: Ratio) -> String {
    if value.denom() == 1 {
        if let Ok(raw) = i64::try_from(value.numer()) {
            return money(Cents(raw));
        }
    }
    chips(value)
}
pub(super) fn rate(value: Ratio) -> String {
    let sign = if value.numer() < 0 { "-" } else { "" };
    let absolute = if value.numer() < 0 {
        value.checked_neg()
    } else {
        Ok(value)
    };
    let percent = absolute.and_then(|v| v.checked_mul(Ratio::integer(100)));
    let Ok((raw, remainder)) = percent.and_then(|p| p.floor_shifted(2)) else {
        return format!("exact rate {value}; percentage conversion overflow");
    };
    let marker = if remainder.is_zero() { "" } else { "≈" };
    let magnitude = raw.unsigned_abs();
    if raw == 0 && !value.is_zero() {
        return format!("{sign}<0.01% (exact rate {value})");
    }
    format!(
        "{marker}{sign}{}.{:02}% (exact rate {value})",
        magnitude / 100,
        magnitude % 100
    )
}
