//! Meridian Dragon Tiger's compose disclosures (DT-04; grill Q33, Q34, Q35, C3, C14; seam gaps
//! G7, G8): what the economy says of the book being composed and of each leg on the next hand's
//! shoe, in EDGE's words, published as the table's game state (`{"compose": ...}`) so the
//! browser and an agent read the same served text and compute nothing.
//!
//! - `legs`: each target the economy cannot price alone on the next hand's shoe, with the
//!   economy's code and EDGE's text (a running-shoe Suited Tie: "remaining-shoe law open").
//! - `refused`: each target the selected chip would be refused on, with the table's own code
//!   and words (`target_limit`, `insufficient_balance`), for the bet menu (grill Q137).
//! - `notes`: why the book earns no EDGE, when it holds a leg not offered for value (a tie leg).
//! - `admission`: the economy's refusal the book would meet at the deal, as a warning. Admission
//!   never refuses a placement (C3); only the commit is refused.
//!
//! Every figure is the economy's quote and preflight of the same request the deal quotes
//! (`round::request`); quoting writes nothing.
use super::{book::BookModel, roster::target_id};
use crate::protocol::Refusal;
use crate::seat::rule_name;
use craps_terminal::{
    dragon_tiger::{
        economy,
        rules::{Bet, STAKE_QUANTUM},
    },
    economy::{
        adapter::{refusal_reason, Wallet},
        admission::Verdict,
        quote::types::{Eligibility, NotOfferedReason, Pricing, UnpricedReason},
    },
};
use serde_json::{json, Map, Value};

/// EDGE's text for a leg the economy cannot price (C14). Only the reasons this table can meet
/// are worded; another reason is served by its code alone.
fn unpriced_text(bet: Bet, reason: UnpricedReason) -> Option<String> {
    match reason {
        UnpricedReason::RemainingShoeLawOpen => {
            Some(format!("{} · not priced on a running shoe", bet.name()))
        }
        _ => None,
    }
}

fn code<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// The compose state of `model`'s book and of each leg on its next hand's shoe.
#[must_use]
pub fn compose(wallet: &Wallet, model: &BookModel) -> Value {
    let shoe = model.table().next_coup_shoe();
    let economy_view = wallet.economy();
    let quotes = economy_view.quotes();
    let mut legs = Map::new();
    for bet in Bet::ALL {
        let alone = economy::request([(&bet, &STAKE_QUANTUM)], shoe);
        if let Ok(quote) = quotes.quote(&alone) {
            if let Pricing::Unpriced { reason } = quote.terms.pricing {
                let mut leg = json!({ "code": code(&reason) });
                if let Some(text) = unpriced_text(bet, reason) {
                    leg["text"] = Value::String(text);
                }
                legs.insert(target_id(bet).into(), leg);
            }
        }
    }
    let mut refused = Map::new();
    for bet in Bet::ALL {
        if let Err(refusal) = model.added(bet) {
            let Refusal {
                rule,
                reason,
                live_limit,
                ..
            } = refusal.into();
            refused.insert(
                target_id(bet).into(),
                json!({ "rule": rule, "reason": reason, "live_limit": live_limit }),
            );
        }
    }
    let mut notes = Vec::new();
    let mut admission = Value::Null;
    if !model.stakes().is_empty() {
        let request = economy::request(model.stakes(), shoe);
        if let Ok(quote) = quotes.quote(&request) {
            if let Eligibility::TestnetOnly(reason) | Eligibility::NotOfferedForValue(reason) =
                quote.terms.eligibility
            {
                if reason == NotOfferedReason::ShoeSideBet {
                    notes.push(json!({ "code": code(&reason), "text": "ties earn no EDGE" }));
                }
            }
            if let Ok(Verdict::Refuse { reason, live_limit }) =
                wallet.preflight(&quote, &economy::rules())
            {
                admission = json!({
                    "rule": rule_name(reason),
                    "reason": refusal_reason(reason),
                    "live_limit": live_limit.map(|cents| cents.0),
                    "text": format!(
                        "The house would refuse this book at the deal: {}",
                        refusal_reason(reason)
                    ),
                });
            }
        }
    }
    json!({ "compose": {
        "legs": legs,
        "refused": refused,
        "notes": notes,
        "admission": admission,
    } })
}
