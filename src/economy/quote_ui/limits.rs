//! Live per-target limits read the wallet's commit context and the game's real rules.
use crate::economy::{
    adapter::Wallet,
    admission::{LiveLimit, Wager},
    quote::{
        types::{Quote, QuoteRequest, Target},
        validate::ValidateBook,
    },
};
use crate::presentation::money;

pub(super) fn rows(quote: &Quote, wallet: &Wallet, rules: &dyn ValidateBook) -> Vec<String> {
    read(quote, |wager| wallet.live_limit(wager, rules))
}

pub(super) fn seat_rows(quote: &Quote, seat: &crate::craps::economy::Seat) -> Vec<String> {
    read(quote, |wager| seat.live_limit(wager))
}

fn read(
    quote: &Quote,
    limit: impl Fn(&Wager) -> Result<LiveLimit, crate::economy::owner::EconomyError>,
) -> Vec<String> {
    let request = match QuoteRequest::from_terms(&quote.terms) {
        Ok(request) => request,
        Err(error) => return vec![format!("Live limits unavailable: {error}")],
    };
    request
        .legs
        .iter()
        .map(|leg| {
            let wager = Wager {
                game: request.game,
                family: leg.family.clone(),
                target: leg.target,
                table: request.table.clone(),
            };
            let target = if leg.target == Target::None {
                leg.family.clone()
            } else {
                format!("{} {:?}", leg.family, leg.target)
            };
            match limit(&wager) {
                Ok(LiveLimit::Available { stake, rule }) => {
                    format!("Live maximum {target}: {} · {rule:?}", money(stake.0))
                }
                Ok(LiveLimit::Unavailable {
                    stake,
                    rule,
                    minimum,
                }) => format!(
                    concat!(
                        "Live maximum {}: unavailable at current house capacity · {} · ",
                        "{:?} · minimum {}"
                    ),
                    target,
                    money(stake.0),
                    rule,
                    money(minimum.0),
                ),
                Err(error) => format!("Live maximum {target}: unavailable: {error}"),
            }
        })
        .collect()
}
