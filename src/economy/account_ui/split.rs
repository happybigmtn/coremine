use super::{format, AccountSnapshot};
use crate::economy::journal::split::SUNSET;

pub(super) fn text(snapshot: &AccountSnapshot) -> String {
    let split = &snapshot.split;
    let mut lines = vec![
        "Today's split · current close projection".into(),
        format!("X {}", format::money(split.distributable)),
        format!(
            "Treasury {} · Holders {} · Retained {}",
            format::money(split.treasury_part),
            format::money(split.holder_part),
            format::money(split.retained)
        ),
        reason(snapshot).into(),
        format!(
            "Sunset epoch {} · {} UTC",
            SUNSET.0,
            date(snapshot.origin.0.div_euclid(86_400) + i64::from(SUNSET.0))
        ),
    ];
    if let Some(total) = snapshot
        .observed
        .as_ref()
        .and_then(|view| view.share_change_total)
    {
        lines.push(share("Total ownership change", total));
    }
    if let Some(change) = snapshot
        .details
        .as_ref()
        .and_then(|details| details.share_change.as_ref())
    {
        lines.push(
            concat!(
                "Base-only attribution: dilute previous units at new supply, then add ",
                "own eligible units.",
            )
            .into(),
        );
        lines.extend([
            share("Own credit", change.own_credit),
            share("κ = 1 dilution", change.kappa_one_dilution),
            share("Boost dilution", change.boost_dilution),
            share("Coupon dilution", change.coupon_dilution),
        ]);
    } else {
        lines.push(
            "Share change unavailable: own credit, κ = 1 dilution, boost dilution, coupon dilution"
                .into(),
        );
    }
    lines.join("\n")
}

fn reason(snapshot: &AccountSnapshot) -> &'static str {
    if snapshot.queue_open {
        return "Paused: payout queue holds outstanding rights";
    }
    if snapshot.winddown {
        return "Wind-down distribution policy applies";
    }
    if snapshot.split.distributable.0 == 0 {
        return "No distributable surplus";
    }
    if snapshot.halved {
        return "Building buffer: half-rule retains half the surplus before the split";
    }
    "Surplus split: 50% treasury, 50% holder half"
}

fn share(label: &str, value: crate::economy::ratio::Ratio) -> String {
    format!("{label} {} bp", format::exact(value, 4))
}

// Gregorian civil date from days since 1970, using only integer display arithmetic.
fn date(days: i64) -> String {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day = shifted - era * 146_097;
    let year_of_era = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day_of_month = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = month_index + if month_index < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day_of_month:02}")
}
