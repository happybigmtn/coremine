use super::super::{format, AccountSnapshot};

pub(super) fn text(snapshot: &AccountSnapshot) -> String {
    let edge = &snapshot.edge;
    let mut lines = vec![
        format!(
            "ACCOUNT · {} · sequence {:?}",
            format::band(snapshot.band),
            edge.seq
        ),
        "EDGE: non-transferable · auto-staked".into(),
        format!(
            "Pending (unfinalized) {} EDGE",
            format::credit(edge.unfinalized)
        ),
        format!("Earned (lifetime) {} EDGE", format::atomic(edge.earned.0)),
        format!("Eligible {} EDGE", format::atomic(edge.eligible.0)),
        format!("Supply {} eligible EDGE", format::atomic(edge.supply.0)),
        format!(
            "Balance {} · Principal at risk {}",
            format::money(snapshot.available),
            format::money(snapshot.at_risk)
        ),
        format!("Distributions claimable {}", format::money(edge.claimable)),
    ];
    lines.push(edge.ownership.map_or_else(
        || "own – · no eligible supply yet".into(),
        |share| {
            format!(
                "Ownership {} (exact share {}/{}; same sequence)",
                format::ownership(share, edge.eligible),
                edge.eligible.0,
                edge.supply.0
            )
        },
    ));
    for bucket in &edge.pending {
        lines.push(format!(
            "Bucket epoch {}: {} EDGE · activates at close of epoch {}",
            bucket.epoch.0,
            format::atomic(bucket.units.0),
            bucket.activates_at.0
        ));
    }
    let details = snapshot.details.as_ref();
    lines.push(format!(
        "Credited profit {}",
        format::optional_money(details.and_then(|details| details.credited_profit), false)
    ));
    lines.push(format!(
        "Unpaid queue claims {}",
        format::optional_money(details.and_then(|details| details.unpaid_queue), false)
    ));
    lines.push(format!(
        "Boost credit {} EDGE · Coupon credit {} EDGE",
        format::credit(edge.boost),
        format::credit(snapshot.coupons)
    ));
    lines.push("F2 / Esc close · Claim to COREMINE (owner command)".into());
    lines.join("\n")
}
