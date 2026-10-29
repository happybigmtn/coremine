//! Policy names and authored benchmarks do not replace the sealed current-book price.
use crate::economy::{
    adapter::Wallet,
    quote::{
        registry::Sources,
        types::{DecisionPolicy, GameId, Quote},
    },
    ratio::Ratio,
};
use serde_json::Value;
use std::sync::OnceLock;

struct Benchmarks {
    hint: Ratio,
    basic: Ratio,
}

fn benchmark(model: &Value, policy: &str) -> Option<Ratio> {
    // Cargo enables arbitrary_precision: preserve the model's decimal literal exactly,
    // then use integer rational formatting. No binary float enters financial presentation.
    model
        .get(policy)?
        .get("edge_per_main_plus_fee")?
        .get("decimal")?
        .as_number()?
        .to_string()
        .parse()
        .ok()
}

pub(super) fn hint() -> String {
    static BENCHMARKS: OnceLock<Option<Benchmarks>> = OnceLock::new();
    let rates = BENCHMARKS.get_or_init(|| {
        let model = serde_json::from_str(Sources::EMBEDDED.lightning_blackjack).ok()?;
        Some(Benchmarks {
            hint: benchmark(&model, "multiplier_aware")?,
            basic: benchmark(&model, "conventional_basic_strategy")?,
        })
    });
    rates.as_ref().map_or_else(
        || "assumes hint (t) · benchmark unavailable".into(),
        |rates| {
            format!(
                "assumes hint (t) ≈{}% · basic ≈{}%",
                super::format::precise_percent(rates.hint),
                super::format::precise_percent(rates.basic)
            )
        },
    )
}

pub(super) fn details(quote: &Quote, wallet: Option<&Wallet>) -> Vec<String> {
    let decision = match quote.terms.decision_policy {
        DecisionPolicy::NoDecisions => "no decisions",
        DecisionPolicy::BlackjackBasicStrategyEstimate => "basic-strategy estimate (unqualified)",
        DecisionPolicy::LightningBlackjackHint => "multiplier-aware hint (t)",
    };
    let mut rows = vec![format!("Decision policy: {decision}")];
    if let Some(wallet) = wallet {
        rows.push(format!(
            "Policy: {} · sealed policy hash above",
            wallet.economy().quotes().policy().name
        ));
    }
    if quote.terms.game == GameId::LightningBlackjack {
        rows.push(hint());
        rows.push(
            "All-in stationary benchmarks; current exact C above includes carry value".into(),
        );
        rows.extend(carry(wallet));
    }
    rows
}

fn carry(wallet: Option<&Wallet>) -> Vec<String> {
    let Some(wallet) = wallet else {
        return vec!["Live carry unavailable: detached replay".into()];
    };
    wallet.open_carry().map_or_else(
        || vec!["Carry: none · no continuation right reserved".into()],
        |(open, remaining)| {
            vec![
                format!(
                    "Carry multiplier: {} · eligible limit: {}",
                    open.carry.multiplier.0,
                    crate::presentation::money(open.carry.limit.0)
                ),
                format!(
                    "Continuation payable: {} · {remaining} epochs left · forfeits at close {}",
                    crate::presentation::money(open.payable.0),
                    open.forfeit_at.0
                ),
            ]
        },
    )
}
