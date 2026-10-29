//! Exact quote fields and live, read-only ledger projections for F5.
use super::format;
use crate::{
    economy::{adapter::Wallet, journal::events::HouseBand, quote::types::Quote, ratio::Ratio},
    presentation::money,
};

pub(super) fn details(quote: &Quote, wallet: Option<&Wallet>) -> Vec<String> {
    let terms = &quote.terms;
    let cost = terms.pricing.cost().map_or_else(
        || "unpriced".into(),
        |cost| match cost.checked_div(Ratio::integer(100)) {
            Ok(coremine) => format!(
                "{coremine} {} (exact; {cost} hundredths)",
                crate::economy::units::LOCAL_CURRENCY_SYMBOL
            ),
            Err(error) => format!("unavailable: {error}; exact hundredths {cost}"),
        },
    );
    let mut rows = vec![
        format!("Model ID: {}", terms.model_id),
        format!("Exact C: {cost}"),
        format!("All-in edge: {}", rate(terms.rate_all_in)),
        format!("Stake edge: {}", rate(terms.rate_stake)),
        format!(
            "Stake: {} · mandatory fees: {}",
            money(terms.stake.0),
            money(terms.fees.0)
        ),
        format!("Maximum profit: {}", money(terms.max_profit.0)),
        format!("Policy hash: {}", terms.policy_hash),
        format!(
            "Exact EDGE entitlement: {} hundredths · ≈{} EDGE",
            terms.credit,
            format::cost(terms.credit)
        ),
    ];
    rows.extend(terms.legs.iter().map(|leg| {
        format!(
            "Wager ledger: {} / {} / {:?}",
            terms.game, leg.family, leg.target
        )
    }));
    rows.extend(super::policy::details(quote, wallet));
    rows.extend(house(wallet));
    rows.extend([
        concat!(
            "expected cost is already built into the payout; it is not an extra charge, ",
            "and a fee is counted once"
        )
        .into(),
        concat!(
            "EDGE credited: C at κ = 1, plus up to (m − 1)·C boost, shared pro rata at the ",
            "epoch close if the boost budget binds"
        )
        .into(),
        concat!(
            "your stake is never queued; a win may wait in order behind earlier wins; ",
            "it is paid as house income and the listed backstops allow"
        )
        .into(),
    ]);
    rows.push("Par sheet: docs/ECONOMY.md §4".into());
    rows
}

fn rate(value: Option<Ratio>) -> String {
    value.map_or_else(
        || "unpriced".into(),
        |rate| {
            format::percent_value(rate).map_or_else(
                || format!("percentage unavailable (exact fraction {rate})"),
                |percent| format!("{percent}% (exact fraction {rate})"),
            )
        },
    )
}

fn house(wallet: Option<&Wallet>) -> Vec<String> {
    let Some(wallet) = wallet else {
        return vec!["Live house context unavailable: detached replay".into()];
    };
    let economy = wallet.economy();
    let state = economy.state();
    let multiplier = state.clock.posted_multiplier.0;
    vec![
        format!(
            "κ = {} · m = {}.{:02}",
            economy.quotes().policy().kappa,
            multiplier / 100,
            multiplier % 100
        ),
        format!(
            "Band: {}",
            state
                .band()
                .map_or_else(|error| format!("unavailable: {error}"), band)
        ),
        format!("Queue debt: {}", amount(state.queue_debt())),
        format!("Queue fund: {}", money(state.custody.queue_fund.0)),
        format!("Notes left: {}", amount(state.note_facility_left())),
        format!("Standby room: {}", amount(state.standby_room())),
        format!("Treasury spare: {}", amount(state.treasury_spare())),
    ]
}

fn amount(
    value: Result<crate::economy::units::Cents, crate::economy::journal::ledger::DomainError>,
) -> String {
    value.map_or_else(
        |error| format!("unavailable: {error}"),
        |amount| money(amount.0),
    )
}

fn band(band: HouseBand) -> String {
    match band {
        HouseBand::Stalled => "Stalled",
        HouseBand::Queued => "Queued",
        HouseBand::Underwater => "Underwater",
        HouseBand::Rebuilding => "Rebuilding",
        HouseBand::BuildingBuffer => "Building buffer",
        HouseBand::Healthy => "Healthy",
    }
    .into()
}

#[cfg(test)]
mod displayed_edge_repair_tests {
    use super::{format, rate};
    use crate::economy::ratio::Ratio;

    const SEED: u64 = 0xd15e_1a7e_c401_0001;
    const RANDOM_CASES: usize = 20_000;

    fn fraction(value: Ratio) -> String {
        if value.denom() == 1 {
            value.numer().to_string()
        } else {
            format!("{}/{}", value.numer(), value.denom())
        }
    }

    fn gcd(mut left: i128, mut right: i128) -> i128 {
        while right != 0 {
            (left, right) = (right, left % right);
        }
        left
    }

    /// Independent operational oracle for the numeric percentage. It uses only
    /// checked integer arithmetic over the normalized numerator and denominator;
    /// it does not call Ratio arithmetic or any production formatter.
    fn reference_percent(value: Ratio) -> Option<String> {
        let cancellation = gcd(100, value.denom());
        let scaled_numerator = value.numer().checked_mul(100 / cancellation)?;
        let scaled_denominator = value.denom() / cancellation;
        let negative = scaled_numerator < 0;
        let magnitude = if negative {
            scaled_numerator.checked_neg()?
        } else {
            scaled_numerator
        };

        let mut whole = magnitude / scaled_denominator;
        let mut remainder = magnitude % scaled_denominator;
        for _ in 0..2 {
            remainder = remainder.checked_mul(10)?;
            let digit = remainder / scaled_denominator;
            remainder %= scaled_denominator;
            whole = whole.checked_mul(10)?.checked_add(digit)?;
        }

        if whole == 0 && !value.is_zero() {
            return Some(if negative { ">-0.01" } else { "<0.01" }.into());
        }
        Some(format!(
            "{}{}.{:02}",
            if negative { "-" } else { "" },
            whole / 100,
            whole % 100
        ))
    }

    fn next(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    fn wide_positive(state: &mut u64) -> i128 {
        let bits = (u128::from(next(state)) << 64) | u128::from(next(state));
        i128::try_from(bits & (i128::MAX as u128)).unwrap()
    }

    fn check(value: Ratio, index: usize, mismatches: &mut Vec<String>) {
        let expected = reference_percent(value);
        let actual_numeric = format::percent_value(value);
        let actual_rate = rate(Some(value));
        let exact_suffix = format!("(exact fraction {})", fraction(value));

        let numeric_agrees = match (&expected, &actual_numeric) {
            (Some(expected), Some(actual)) => {
                actual.strip_prefix('≈').unwrap_or(actual) == expected
            }
            (None, None) => true,
            _ => false,
        };
        let rate_agrees = match &expected {
            Some(expected) => {
                let plain = format!("{expected}% {exact_suffix}");
                let approximate = format!("≈{expected}% {exact_suffix}");
                actual_rate == plain || actual_rate == approximate
            }
            None => {
                actual_rate.contains("percentage unavailable")
                    && !actual_rate.contains('%')
                    && actual_rate.ends_with(&exact_suffix)
            }
        };

        if (!numeric_agrees || !rate_agrees) && mismatches.len() < 24 {
            mismatches.push(format!(
                "case #{index} {}/{}: expected numeric {expected:?}, got helper {actual_numeric:?}, rate {actual_rate:?}",
                value.numer(),
                value.denom()
            ));
        }
    }

    #[test]
    fn tiny_negative_rate_uses_a_numeric_lower_bound() {
        assert_eq!(
            rate(Some(Ratio::new(-1, 10_001).unwrap())),
            ">-0.01% (exact fraction -1/10001)"
        );
    }

    #[test]
    fn unavailable_percentage_is_not_presented_as_a_percentage() {
        let value = Ratio::integer(i128::MAX);
        assert_eq!(format::percent_value(value), None);
        let actual = rate(Some(value));
        assert!(actual.contains("percentage unavailable"), "{actual}");
        assert!(!actual.contains('%'), "{actual}");
        assert!(
            actual.ends_with(&format!("(exact fraction {})", i128::MAX)),
            "{actual}"
        );
    }

    #[test]
    fn shared_decimal_bounds_preserve_tiny_signs() {
        assert_eq!(format::percent(Ratio::new(1, 10_001).unwrap()), "<0.01");
        assert_eq!(format::percent(Ratio::new(-1, 10_001).unwrap()), ">-0.01");
        assert_eq!(format::cost(Ratio::new(1, 101).unwrap()), "<0.0001");
        assert_eq!(format::cost(Ratio::new(-1, 101).unwrap()), ">-0.0001");
    }

    #[test]
    fn independent_rational_campaign() {
        assert_eq!(rate(None), "unpriced");
        let max_safe_integer = i128::MAX / 10_000;
        let directed = [
            Ratio::ZERO,
            Ratio::ONE,
            Ratio::integer(-1),
            Ratio::new(1, 4).unwrap(),
            Ratio::new(-1, 4).unwrap(),
            Ratio::new(1, 3).unwrap(),
            Ratio::new(-1, 3).unwrap(),
            Ratio::new(2, 3).unwrap(),
            Ratio::new(-2, 3).unwrap(),
            Ratio::new(1, 10_000).unwrap(),
            Ratio::new(-1, 10_000).unwrap(),
            Ratio::new(1, 10_001).unwrap(),
            Ratio::new(-1, 10_001).unwrap(),
            Ratio::new(1, 20_000).unwrap(),
            Ratio::new(-1, 20_000).unwrap(),
            Ratio::integer(max_safe_integer),
            Ratio::integer(-max_safe_integer),
            Ratio::integer(max_safe_integer + 1),
            Ratio::integer(-(max_safe_integer + 1)),
            Ratio::integer(i128::MAX),
            Ratio::integer(i128::MIN),
            Ratio::new(i128::MAX - 1, i128::MAX).unwrap(),
        ];

        let mut mismatches = Vec::new();
        for (index, value) in directed.into_iter().enumerate() {
            check(value, index, &mut mismatches);
        }

        let mut state = SEED;
        for offset in 0..RANDOM_CASES {
            let value = if offset % 4 == 0 {
                let magnitude = wide_positive(&mut state);
                let numerator = if next(&mut state) & 1 == 0 {
                    magnitude
                } else {
                    -magnitude
                };
                let denominator = wide_positive(&mut state).max(1);
                Ratio::new(numerator, denominator).unwrap()
            } else {
                let numerator = i128::from(next(&mut state) as i64);
                let denominator = i128::from(next(&mut state) % 1_000_000 + 1);
                Ratio::new(numerator, denominator).unwrap()
            };
            check(value, directed.len() + offset, &mut mismatches);
        }

        let observations = 1 + directed.len() + RANDOM_CASES;
        println!(
            "independent rational campaign: observations={observations} directed={} random={RANDOM_CASES} seed={SEED:#018x}",
            directed.len()
        );
        assert!(
            mismatches.is_empty(),
            "{} mismatches (showing at most 24):\n{}",
            mismatches.len(),
            mismatches.join("\n")
        );
    }
}
