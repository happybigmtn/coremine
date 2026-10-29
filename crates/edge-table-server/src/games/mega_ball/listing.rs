//! Gilt Ball's listing probe (MB-27): whether the house behind a seat admits the table's
//! smallest book, one card at the lowest price, writing nothing. It is step 3 of MB-03's
//! admission (`admission`), the house, alone: the table's rules always admit that book and the
//! identity's balance is left to the purchase. On the stock local ledger A1 refuses it
//! (CR-MB1), and the lobby lists the table unavailable with that rule.
//!
//! The verdict is the house's whatever the identity holds (MB-33): where the economy answers
//! `InsufficientBalance` before A1–A8, the economy's own `admission::admit` judges the same
//! quote against the house alone. The ledger is first brought to the command's economic
//! time, as an account read does, so an hour's A2 allowance returns when the hour does.
use super::admission::{refusal_words, request};
use crate::{
    protocol::Refusal,
    seat::{rule_name, TableSeat},
};
use craps_terminal::{
    economy::{
        admission::{self, Verdict},
        journal::events::RefusalReason,
        quote::types::Quote,
        units::DrawKey,
    },
    mega_ball::{economy, rules::STAKES},
};

fn economy_error(error: impl std::fmt::Display) -> Refusal {
    Refusal::new("economy_error", format!("Economy error: {error}"), None)
}

/// The economy's quote and admission of one card at the lowest price on `seat`'s ledger, at
/// the command's economic time, in the words MB-03's admission refuses a purchase with. A
/// balance refusal is the purchase's to give, not the listing's: the house judges alone.
pub(super) fn admits_smallest_book(seat: &TableSeat) -> Result<(), Refusal> {
    let (cards, price) = (1, STAKES[0]);
    let wallet = seat.wallet();
    // The boundaries the clock has passed, as an account read emits them; none otherwise.
    wallet.tick().map_err(economy_error)?;
    let request = request(cards, price)?;
    let rules = economy::bundle_rules();
    let quote = wallet.preview(&request, &rules).map_err(economy_error)?;
    let verdict = match wallet.preflight(&quote, &rules).map_err(economy_error)? {
        Verdict::Refuse {
            reason: RefusalReason::InsufficientBalance,
            ..
        } => house_alone(&wallet.economy(), &quote)?,
        verdict => verdict,
    };
    match verdict {
        Verdict::Accept(_) => Ok(()),
        Verdict::Refuse { reason, live_limit } => Err(Refusal::new(
            &rule_name(reason),
            refusal_words(reason, cards, price),
            live_limit.map(|cents| cents.0),
        )),
    }
}

/// The economy's A1–A8 for `quote` on the ledger's next draw (the draw `preflight` judges
/// at), without the player's balance: `admission::admit`, read-only.
fn house_alone(
    economy: &craps_terminal::economy::owner::Economy,
    quote: &Quote,
) -> Result<Verdict, Refusal> {
    let next = economy.journal().head().map_or(1, |(seq, _)| seq.0 + 1);
    let draw = DrawKey::new(format!("{}:draw:{next}", quote.terms.game)).map_err(economy_error)?;
    admission::admit(economy.state(), economy.quotes(), quote, &draw).map_err(economy_error)
}
