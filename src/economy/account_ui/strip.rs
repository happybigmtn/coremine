use super::{format, AccountSnapshot, StripContext};
use ratatui::text::Line;

fn prefix(snapshot: &AccountSnapshot) -> String {
    if snapshot.queue_open {
        let reason = if snapshot.band == crate::economy::journal::events::HouseBand::Stalled {
            "STALLED"
        } else {
            "distributions paused"
        };
        format!("PAYOUT QUEUE · {reason} · ")
    } else {
        format!("{} · ", format::band(snapshot.band))
    }
}

pub(super) fn line(snapshot: &AccountSnapshot, context: &StripContext, width: u16) -> String {
    if width < 100 {
        return compact(snapshot, context, width);
    }
    let ownership = snapshot.edge.ownership.map_or_else(
        || "own –".into(),
        |share| format!("own {}", format::ownership(share, snapshot.edge.eligible)),
    );
    let position = format!(
        "EDGE {} (+{} pending)",
        format::atomic(snapshot.edge.earned.0),
        format::credit(snapshot.edge.unfinalized),
    );
    let prefix = prefix(snapshot);
    let boost = if snapshot.multiplier.0 > 100 {
        format!(
            " · boost next epoch m {}.{:02}",
            snapshot.multiplier.0 / 100,
            snapshot.multiplier.0 % 100
        )
    } else {
        String::new()
    };
    let full = format!(
        "{prefix}{position} · {ownership} of {} eligible · {}{boost}",
        format::atomic(snapshot.edge.supply.0),
        format::money(snapshot.available),
    );
    fit(
        &[
            full,
            format!("{prefix}{position}{boost} · F2"),
            format!("{prefix}F2"),
        ],
        width,
    )
}

fn compact(snapshot: &AccountSnapshot, context: &StripContext, width: u16) -> String {
    let last = context.last_round.as_deref().unwrap_or("–");
    let net = context
        .net
        .map_or_else(|| "unavailable".into(), format::money);
    let edge = if snapshot.queue_open {
        "PAYOUT QUEUE".into()
    } else {
        format!(
            "EDGE {} +{}",
            format::atomic(snapshot.edge.earned.0),
            format::credit(snapshot.edge.unfinalized)
        )
    };
    fit(
        &[
            format!("Last {last} · Net {net} · {edge}"),
            format!("{edge} · F2"),
            "Account · F2".into(),
        ],
        width,
    )
}

fn fit(choices: &[String], width: u16) -> String {
    choices
        .iter()
        .find(|text| Line::from(text.as_str()).width() <= usize::from(width))
        .cloned()
        .unwrap_or_default()
}
