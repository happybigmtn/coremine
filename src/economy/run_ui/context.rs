//! Read-only projections; preparation and all money authority remain in the owner.
use crate::economy::{
    adapter::Wallet,
    quote::types::QuoteRequest,
    run_preflight::{RunPreflight, RunPreflightError},
    run_pricing::RunQuote,
    run_session::RunError,
};

pub(super) fn rows(wallet: &Wallet, request: &QuoteRequest, quote: &RunQuote) -> Vec<String> {
    let owner = wallet.economy();
    if owner.requires_reopen() {
        return vec!["Whole Run unavailable: reopen the uncertain journal before preview".into()];
    }
    let checked = owner.preview_run(wallet.account(), request, &quote.policy);
    if let Err(error @ RunError::Preflight(RunPreflightError::NeedsCatchUp)) = &checked {
        return vec![refusal(error)];
    }
    let mut rows = whole_run(checked);
    if let Some(first) = quote.rounds.first() {
        match crate::economy::run_preflight::rules(request.game) {
            Ok(rules) => {
                rows.push("First-round terms and live per-target limits:".into());
                rows.extend(crate::economy::quote_ui::precommit_rows(
                    first,
                    wallet,
                    rules.as_ref(),
                ));
            }
            Err(error) => rows.push(format!("Live limits unavailable: {error}")),
        }
    }
    rows.push("No funds reserved; acceptance catches up and rechecks the whole Run".into());
    rows
}

fn whole_run(result: Result<RunPreflight, RunError>) -> Vec<String> {
    match result {
        Ok(checked) => vec![
            "Whole Run: passes current applied-state funds and capacity checks".into(),
            format!(
                "Available for Run: {}",
                crate::presentation::money(checked.unreserved().0)
            ),
            format!(
                "Ordinary A2 room before other Run holds: {}",
                crate::presentation::money(checked.hour_profit_room().0)
            ),
            "Other Run holds are included in the whole-Run verdict above".into(),
        ],
        Err(error) => vec![refusal(&error)],
    }
}

fn refusal(error: &RunError) -> String {
    match error {
        RunError::Preflight(RunPreflightError::Refused {
            reason,
            live_limit,
            check,
        }) => {
            let reason = crate::economy::adapter::refusal_reason(*reason);
            let limit = live_limit.map_or_else(String::new, |limit| {
                format!(" · live limit {}", crate::presentation::money(limit.0))
            });
            format!("Whole Run refused before acceptance: {reason}{limit} · {check:?}")
        }
        RunError::Economy(_)
        | RunError::Pricing(_)
        | RunError::Preflight(_)
        | RunError::AlreadyActive
        | RunError::NoActiveRun
        | RunError::WrongToken
        | RunError::AwaitingSettlement(_)
        | RunError::PricingChanged
        | RunError::Overflow => format!("Whole Run unavailable before acceptance: {error}"),
    }
}
