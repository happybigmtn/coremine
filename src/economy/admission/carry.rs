//! Admission of Lightning Blackjack rounds around their carry (ECONOMY §14 "Lightning
//! Blackjack fix", items 2 and 3; ticket 34).
//!
//! - A round's quote freezes the carry it redeems, which must be the account's open carry
//!   (or none without one); a quote that names another is stale.
//! - The redeeming round was pre-admitted when its carry was booked: a Main up to the carry's
//!   limit skips A1–A6, so admission never refuses a carry already paid for.
//! - A5 and A6 read the round's potential-adjusted gain (round net + h(next) − h(current)),
//!   the carry model's law for its carry and Main (`quote::carry`).
use crate::economy::{
    admission::draw::DrawRisk,
    journal::ledger::LedgerState,
    owner::BookRequest,
    quote::{
        types::{Carry, QuoteTerms},
        QuoteService,
    },
    units::AccountId,
};
use edge_math::Fixed;

/// The account's open carry, or `Carry::NONE`.
fn open_carry(state: &LedgerState, book: &BookRequest) -> Carry {
    state
        .exposure
        .carries
        .get(&book.account)
        .map_or(Carry::NONE, |open| open.carry)
}

/// Whether the book names its account's open carry (always true off Lightning Blackjack).
pub(super) fn names_open_carry(state: &LedgerState, book: &BookRequest) -> bool {
    book.quote
        .terms
        .redeemed_carry()
        .is_none_or(|carry| carry == open_carry(state, book))
}

/// Whether the book redeems its account's open carry with a Main up to the carry's limit.
pub(super) fn pre_admitted(state: &LedgerState, book: &BookRequest) -> bool {
    pre_admitted_terms(state, book.account, &book.quote.terms)
}

/// A limit projection needs the same account-bound paid right as an actual commit.
pub(super) fn pre_admitted_terms(
    state: &LedgerState,
    account: AccountId,
    terms: &QuoteTerms,
) -> bool {
    state.redeems_reserved_carry(account, terms)
}

/// The mean, variance and cumulant of the round's potential-adjusted house gain, or `None`
/// when the quote is not a Lightning Blackjack round or the arithmetic leaves its types.
pub(super) fn risk(terms: &QuoteTerms, quotes: &QuoteService, rate: Fixed) -> Option<DrawRisk> {
    let model = quotes.registry().lightning_carry();
    let mut worst = round_risk(model, terms.redeemed_carry()?, terms.stake, rate)?;
    // Every redemption pays another mandatory fee. Certify the entire reachable chain
    // before the initial fee is sold. A smaller subsequent Main can only reduce its limit;
    // at that limit, test every reachable multiplier, including no carry.
    for multiplier in model.multipliers() {
        let carry = if multiplier.0 == 1 {
            Carry::NONE
        } else {
            Carry {
                multiplier,
                limit: terms.stake,
            }
        };
        let risk = round_risk(model, carry, terms.stake, rate)?;
        worst.mean = worst.mean.min(risk.mean);
        worst.variance = worst.variance.max(risk.variance);
        worst.cumulant = worst.cumulant.max(risk.cumulant);
    }
    Some(worst)
}

fn round_risk(
    model: &crate::economy::quote::carry::CarryModel,
    carry: Carry,
    main: crate::economy::units::Cents,
    rate: Fixed,
) -> Option<DrawRisk> {
    let law = model.risk_law(carry, main).ok()?;
    Some(DrawRisk {
        mean: law.mean,
        variance: law.variance,
        cumulant: law.cumulant_up(rate).ok()?,
    })
}
