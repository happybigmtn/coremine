use super::{format, AccountSnapshot, DistributionPoint};
use crate::economy::ratio::Ratio;

pub(super) fn text(snapshot: &AccountSnapshot) -> String {
    let Some(returns) = snapshot
        .details
        .as_ref()
        .and_then(|details| details.returns.as_ref())
    else {
        return concat!(
            "Returns unavailable\nDistributions per COREMINE of C: unavailable\n",
            "Actual holder fraction ½·S/(S + S_v): unavailable\n",
            "Fixed cohort: unavailable\nVintage: unavailable\nRebate unavailable\n",
            "there is no target or guaranteed return",
        )
        .into();
    };
    let mut lines = vec![
        format!(
            "Distributions per COREMINE of C: {}",
            number(returns.distributions_per_cost)
        ),
        format!(
            "Actual holder fraction ½·S/(S + S_v): {}",
            format::percent(returns.holder_fraction)
        ),
        format!(
            "Rebate {} (distributions ÷ own expected cost)",
            format::percent(returns.rebate)
        ),
        "there is no target or guaranteed return".into(),
    ];
    lines.extend(series("Fixed cohort", &returns.fixed_cohort));
    lines.extend(series("Vintage", &returns.vintages));
    lines.join("\n")
}

fn number(value: Option<Ratio>) -> String {
    value.map_or_else(|| "unavailable".into(), |value| format::exact(value, 4))
}

fn series(label: &str, points: &[DistributionPoint]) -> Vec<String> {
    if points.is_empty() {
        return vec![format!("{label}: unavailable")];
    }
    points
        .iter()
        .map(|point| {
            format!(
                "{label} epoch {}: {} CMLOC per eligible EDGE",
                point.epoch.0,
                number(point.per_unit)
            )
        })
        .collect()
}
