use crate::economy::{
    journal::events::HouseBand,
    units::{Cents, SubAtomic, LOCAL_CURRENCY_SYMBOL, SUB_ATOMIC_PER_ATOMIC},
};

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut text = String::new();
    for (position, digit) in digits.chars().enumerate() {
        if position > 0 && (digits.len() - position).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

pub(super) fn atomic(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.unsigned_abs();
    format!("{sign}{}.{:02}", grouped(magnitude / 100), magnitude % 100)
}

/// A grouped amount in hundredths, sign first and the currency symbol last
/// (`-1,000.00 CMLOC`; CLIENT §2.2 "Money").
pub(super) fn money(value: Cents) -> String {
    format!("{} {LOCAL_CURRENCY_SYMBOL}", atomic(value.0))
}

pub(super) fn credit(value: SubAtomic) -> String {
    if value.0 > 0 && value.0 < SUB_ATOMIC_PER_ATOMIC {
        return "<0.01".into();
    }
    let atomic = value.0 / SUB_ATOMIC_PER_ATOMIC;
    format!("{}.{:02}", atomic / 100, atomic % 100)
}

pub(super) fn band(band: HouseBand) -> &'static str {
    match band {
        HouseBand::Healthy => "HEALTHY",
        HouseBand::BuildingBuffer => "BUILDING BUFFER",
        HouseBand::Rebuilding => "REBUILDING",
        HouseBand::Underwater => "UNDERWATER",
        HouseBand::Queued => "PAYOUT QUEUE",
        HouseBand::Stalled => "STALLED",
    }
}

pub(super) fn ratio(value: crate::economy::ratio::Ratio) -> String {
    format!("{}/{}", value.numer(), value.denom())
}

fn decimal(value: crate::economy::ratio::Ratio, digits: u32) -> Option<(String, bool)> {
    let negative = value.numer() < 0;
    let magnitude = if negative {
        value.checked_neg().ok()?
    } else {
        value
    };
    let (raw, remainder) = magnitude.floor_shifted(digits).ok()?;
    let scale = 10_i128.checked_pow(digits)?;
    let sign = if negative { "-" } else { "" };
    if raw == 0 && !value.is_zero() {
        let bound = if negative { ">-" } else { "<" };
        return Some((
            format!(
                "{bound}0.{:0width$}1",
                0,
                width = usize::try_from(digits.checked_sub(1)?).ok()?
            ),
            true,
        ));
    }
    Some((
        format!(
            "{sign}{}.{:0width$}",
            raw / scale,
            raw % scale,
            width = digits as usize
        ),
        !remainder.is_zero(),
    ))
}

pub(super) fn exact(value: crate::economy::ratio::Ratio, digits: u32) -> String {
    decimal(value, digits).map_or_else(
        || format!("exact {}", ratio(value)),
        |(text, rounded)| {
            let mark = if rounded { "≈" } else { "" };
            format!("{mark}{text} (exact {})", ratio(value))
        },
    )
}

pub(super) fn percent(value: Option<crate::economy::ratio::Ratio>) -> String {
    let Some(value) = value else {
        return "unavailable".into();
    };
    value
        .checked_mul(crate::economy::ratio::Ratio::integer(100))
        .ok()
        .and_then(|percent| decimal(percent, 2))
        .map_or_else(
            || format!("exact {} (fraction of 1)", ratio(value)),
            |(text, rounded)| {
                let mark = if rounded { "≈" } else { "" };
                format!("{mark}{text}% (exact {})", ratio(value))
            },
        )
}

pub(super) fn ownership(
    share: crate::economy::journal::edge::Ownership,
    eligible: crate::economy::units::Edge,
) -> String {
    if share.0 == 0 && eligible.0 > 0 {
        "<0.01 bp".into()
    } else {
        format!("{}.{:02} bp", share.0 / 100, share.0 % 100)
    }
}

pub(super) fn optional_money(value: Option<Cents>, positive_sign: bool) -> String {
    value.map_or_else(
        || "unavailable".into(),
        |value| {
            let sign = if positive_sign && value.0 > 0 {
                "+"
            } else {
                ""
            };
            format!("{sign}{}", money(value))
        },
    )
}
