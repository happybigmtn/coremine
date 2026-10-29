//! Disclosure identities come from the same authored constants as their games.
use crate::economy::quote::types::{
    Eligibility, GameId, NoEdgeReason, NotOfferedReason, UnpricedReason,
};

pub(super) fn all(
    quote: &crate::economy::quote::types::Quote,
    wallet: Option<&crate::economy::adapter::Wallet>,
) -> Vec<String> {
    let mut rows = Vec::new();
    if let Some(wallet) = wallet {
        let multiplier = wallet.economy().state().clock.posted_multiplier.0;
        if multiplier > 100 {
            rows.push(format!(
                "m {}.{:02} underwater boost, frozen for this book",
                multiplier / 100,
                multiplier % 100
            ));
        }
    }
    if let Some(pair) = pair_exception(quote) {
        rows.push(pair);
    }
    if quote.terms.game == GameId::LightningBlackjack {
        rows.push(super::policy::hint());
        rows.push(crate::lightning_blackjack::rules::CARRY_DISCLOSURE.into());
    }
    if let Some(reason) = eligibility(quote.terms.eligibility) {
        rows.push(reason);
    }
    if let Some(model) = authored(quote.terms.game) {
        rows.push(format!("AUTHORED {model}"));
    }
    rows
}

fn pair_exception(quote: &crate::economy::quote::types::Quote) -> Option<String> {
    if !matches!(
        quote.terms.game,
        GameId::LightningBaccarat | GameId::GoldenWealthBaccarat
    ) || !quote
        .terms
        .legs
        .iter()
        .any(|leg| matches!(leg.family.as_str(), "PlayerPair" | "BankerPair"))
    {
        return None;
    }
    Some(quote.terms.rate_all_in.map_or_else(
        || "Pair exception · cost unpriced".into(),
        |rate| format!("Pair exception · {}% all-in", super::format::percent(rate)),
    ))
}

pub(super) fn row(disclosures: &str, width: usize) -> String {
    let rows: Vec<_> = disclosures.lines().collect();
    let Some(first) = rows.first() else {
        return "F5 · full pre-commit quote".into();
    };
    let suffix = if rows.len() > 1 {
        format!(" · +{} · F5", rows.len() - 1)
    } else {
        String::new()
    };
    let full = format!("{first}{suffix}");
    if ratatui::text::Line::from(full.as_str()).width() <= width {
        return full;
    }
    let short = if first.starts_with("not offered for value") {
        "not offered for value"
    } else if first.starts_with("testnet only") {
        "testnet only"
    } else if first.starts_with("AUTHORED") {
        "AUTHORED"
    } else {
        "Complete disclosure"
    };
    format!("{short}{suffix} · F5")
}

pub(super) fn eligibility(value: Eligibility) -> Option<String> {
    match value {
        Eligibility::Earns => None,
        Eligibility::NoEdge(reason) => Some(no_edge(reason).into()),
        Eligibility::TestnetOnly(reason) => Some(format!("testnet only: {}", not_offered(reason))),
        Eligibility::NotOfferedForValue(reason) => {
            Some(format!("not offered for value: {}", not_offered(reason)))
        }
    }
}

fn no_edge(reason: NoEdgeReason) -> &'static str {
    match reason {
        NoEdgeReason::NonPositiveCost => "non-positive cost",
        NoEdgeReason::OddsWithoutCost => "true odds",
        NoEdgeReason::CapBasisOpen => "cap basis open",
        NoEdgeReason::Unpriced(reason) => unpriced(reason),
    }
}

fn not_offered(reason: NotOfferedReason) -> &'static str {
    match reason {
        NotOfferedReason::ShoeSideBet => "shoe side bet",
        NotOfferedReason::LightningBlackjackCarry => "carry qualification pending (issue 35)",
        NotOfferedReason::DecisionPolicyUnqualified => "solver not qualified",
    }
}

pub(super) fn unpriced(reason: UnpricedReason) -> &'static str {
    match reason {
        UnpricedReason::PolicyEstimate => "policy estimate",
        UnpricedReason::RemainingShoeLawOpen => "remaining-shoe law open",
        UnpricedReason::RoundCapMayBind => "round cap may bind",
        UnpricedReason::CapLawNotTabulated => "capped law not tabulated",
        UnpricedReason::ContractStateNotPriced => "contract state not priced",
        UnpricedReason::ShoeTooSmall => "shoe too small",
    }
}

pub(super) fn authored(game: GameId) -> Option<&'static str> {
    match game {
        GameId::XxxtremeLightningRoulette => {
            Some(crate::xxxtreme_lightning_roulette::rules::MODEL_ID)
        }
        GameId::LightningBlackjack => Some(crate::lightning_blackjack::rules::MODEL_ID),
        GameId::MegaBall => Some(crate::mega_ball::rules::MODEL_ID),
        GameId::LightningBaccarat => Some(crate::lightning_baccarat::rules::MODEL.id),
        GameId::GoldenWealthBaccarat => Some(crate::golden_wealth_baccarat::rules::MODEL.id),
        GameId::Craps
        | GameId::Baccarat
        | GameId::AmericanRoulette
        | GameId::Blackjack
        | GameId::DragonTiger
        | GameId::DreamCatcher => None,
    }
}
