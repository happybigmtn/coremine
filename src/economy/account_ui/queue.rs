use super::{format, AccountSnapshot};

pub(super) const QUEUE_PROMISE: &str = concat!(
    "Claims are paid in order as house income and the listed backstops ",
    "allow. The backstops are capped at the amounts shown. If play stops ",
    "and the backstops are used up, a claim can stay unpaid. No rule cuts a",
    " claim.",
);
pub(super) const SELF_REPAYMENT: &str = concat!(
    "If you keep playing, your losses repay the claim at the head of the ",
    "queue; if that is yours, you are repaying yourself.",
);

pub(super) fn text(snapshot: &AccountSnapshot) -> String {
    let mut lines = Vec::new();
    for entry in &snapshot.queue.entries {
        lines.push(format!(
            "Window {} · Rank {} · Ahead {}",
            entry.tranche.0,
            entry.rank,
            format::money(entry.ahead)
        ));
        lines.push(format!(
            "Owed {} · Claimed {} · Claimable {}",
            format::money(entry.owed),
            format::money(entry.claimed),
            format::money(entry.claimable)
        ));
        lines.extend(eta(snapshot, entry.tranche));
    }
    if snapshot.queue.entries.is_empty() {
        lines.push("No outstanding queue entry for this account".into());
    }
    if let Some(head) = snapshot.queue.head {
        lines.push(format!(
            "Head paid {} · unpaid {}",
            format::money(head.paid),
            format::money(head.unpaid)
        ));
    }
    let room = &snapshot.backstops;
    lines.extend([
        format!(
            "Fund {} · cap {}",
            format::money(room.fund),
            format::money(room.fund_cap)
        ),
        format!(
            "Treasury spare {} · balance {}",
            format::money(room.treasury_spare),
            format::money(room.treasury)
        ),
        format!(
            "Note room {} · lifetime cap {}",
            format::money(room.note_room),
            format::money(room.note_cap)
        ),
        format!(
            "Standby room {} (remaining cap)",
            format::money(room.standby_room)
        ),
        QUEUE_PROMISE.into(),
        SELF_REPAYMENT.into(),
    ]);
    lines.join("\n")
}

fn eta(snapshot: &AccountSnapshot, tranche: crate::economy::units::Tranche) -> [String; 2] {
    if let Some(observed) = &snapshot.observed {
        return observed_eta(&observed.queue, tranche);
    }
    let eta = snapshot
        .details
        .as_ref()
        .and_then(|details| details.queue_eta.get(&tranche));
    let backstop = eta.and_then(|eta| eta.backstop_close).map_or_else(
        || "unavailable".into(),
        |epoch| {
            if epoch == snapshot.edge.open_epoch {
                "next close".into()
            } else {
                format!("close of epoch {}", epoch.0)
            }
        },
    );
    let income = if snapshot.queue.inflow_24h.0 == 0 {
        "no ETA if play stops".into()
    } else {
        eta.and_then(|eta| eta.income_only_days).map_or_else(
            || "unavailable; no ETA if play stops".into(),
            |days| format!("{} days; no ETA if play stops", format::ratio(days)),
        )
    };
    [
        format!("Backstop ETA: {backstop}"),
        format!("Income-only ETA: upper estimate; {income}"),
    ]
}

fn observed_eta(
    queue: &crate::economy::account_queue::QueueProjection,
    tranche: crate::economy::units::Tranche,
) -> [String; 2] {
    use crate::economy::account_queue::{Forecast, FundedStatus};
    let Some(row) = queue
        .entries
        .iter()
        .find(|row| row.entry.tranche == tranche)
    else {
        return [
            "Queue forecast unavailable".into(),
            "Missing values are not zero".into(),
        ];
    };
    let funded = match row.funded {
        FundedStatus::None => "No funded unpulled part".into(),
        FundedStatus::WaitingSeal(amount) => {
            format!("Funded {} waiting for window seal", format::money(amount))
        }
        FundedStatus::PayableNow(amount) => format!("Funded {} payable now", format::money(amount)),
    };
    let forecast = match row.forecast {
        Forecast::NotNeeded => "No unfunded right; no ETA needed".into(),
        Forecast::NeedsCatchUp => "ETA unavailable until owner clock catches up".into(),
        Forecast::Ahead(ahead) => ahead_text(ahead),
    };
    [
        format!("{funded} · Unfunded {}", format::money(row.unfunded)),
        forecast,
    ]
}

fn ahead_text(ahead: crate::economy::account_queue::AheadEstimate) -> String {
    let backstop = ahead.backstop_close.map_or_else(
        || "unavailable; no ETA if play stops".into(),
        |close| {
            format!(
                "close of epoch {} at Unix {} ({} seconds from observation)",
                close.epoch.0, close.at.0, close.wait_seconds,
            )
        },
    );
    let income = ahead.income_only_days.map_or_else(
        || "unavailable".into(),
        |days| format!("{} days", format::exact(days, 4)),
    );
    format!(
        "Backstop ETA for amount ahead: {backstop}\n\
         Income-only ETA: upper estimate; {income}; no ETA if play stops",
    )
}
