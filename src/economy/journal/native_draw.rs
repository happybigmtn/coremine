//! Seeded native books freeze chance at acceptance, without sampling during acceptance.
use super::{
    events::{Accepted, Settled},
    ledger::{BookRecord, BookStatus, DomainError, LedgerState},
};
use crate::economy::{
    quote::types::QuoteRequest,
    run_draw::DrawPlan,
    units::{AtomicPerChip, BookId},
};

fn invalid(book: BookId, detail: &'static str) -> DomainError {
    DomainError::NativeDraw { book, detail }
}

pub(super) fn check_unit(unit: u64, book: BookId, plan: &DrawPlan) -> Result<(), DomainError> {
    let declared = plan
        .atomic_per_chip()
        .map_err(|_| invalid(book, "invalid frozen native inputs"))?;
    if unit != declared.get() {
        let detail = if declared == AtomicPerChip::CENTS {
            "native v1 plans require 100 atomic units per CHIP"
        } else {
            "native plan denomination differs from the ledger"
        };
        return Err(invalid(book, detail));
    }
    Ok(())
}

pub(super) fn boundary(state: &LedgerState) -> Result<(), DomainError> {
    for (book, record) in &state.books {
        if record.chance_is_frozen() && requires_finalization(state, *book, record)? {
            return Err(invalid(
                *book,
                "known native chance must finalize before a boundary",
            ));
        }
    }
    Ok(())
}

fn requires_finalization(
    state: &LedgerState,
    book: BookId,
    record: &BookRecord,
) -> Result<bool, DomainError> {
    match record.status {
        BookStatus::Accepted => {
            let Some(plan) = &record.blackjack_continuation else {
                return Ok(true);
            };
            plan.validate_record(state.atomic_per_chip, book, record)?;
            // A live decision right has no known terminal outcome yet. It crosses time
            // with its original quote; the eventual terminal draw uses its actual epoch.
            Ok(plan.gross(&record.blackjack_actions)?.is_some())
        }
        BookStatus::Settled { .. } => Ok(true),
        BookStatus::Finalized { .. } | BookStatus::Voided { .. } => Ok(false),
    }
}

pub(super) fn accept(state: &LedgerState, event: &Accepted) -> Result<(), DomainError> {
    if let Some(plan) = &event.blackjack_continuation {
        return plan.validate_accept(state, event);
    }
    if let Some(plan) = &event.boosted_continuation {
        return plan.validate_accept(state, event);
    }
    if let Some(plan) = &event.baccarat_continuation {
        return plan.validate_accept(state, event);
    }
    if let Some(plan) = &event.dragon_continuation {
        return plan.validate_accept(state, event);
    }
    let Some(plan) = &event.draw_plan else {
        return Ok(());
    };
    accept_draw(state, event, plan)
}

fn accept_draw(state: &LedgerState, event: &Accepted, plan: &DrawPlan) -> Result<(), DomainError> {
    check_unit(state.atomic_per_chip, event.book, plan)?;
    if state.books.values().any(|record| {
        record
            .draw_plan
            .as_ref()
            .is_some_and(|prior| prior.seed() == plan.seed())
    }) {
        return Err(invalid(event.book, "native seed was already committed"));
    }
    let terms = &event.quote.terms;
    if terms.model_id.as_str() != financial_model(event)? || terms.max_contingent_stake.0 != 0 {
        return Err(invalid(
            event.book,
            "financial model differs from the native sampler",
        ));
    }
    let request = QuoteRequest::from_terms(terms)
        .map_err(|_| invalid(event.book, "cannot reconstruct frozen request"))?;
    plan.validate(&request)
        .map_err(|_| invalid(event.book, "invalid frozen native inputs"))
}

fn financial_model(event: &Accepted) -> Result<&'static str, DomainError> {
    match event.quote.terms.game {
        crate::economy::quote::types::GameId::AmericanRoulette => Ok("captured:american-roulette"),
        crate::economy::quote::types::GameId::DreamCatcher => Ok("captured:dream-catcher"),
        crate::economy::quote::types::GameId::XxxtremeLightningRoulette => {
            Ok(crate::xxxtreme_lightning_roulette::rules::MODEL_ID)
        }
        crate::economy::quote::types::GameId::MegaBall => Ok(crate::mega_ball::rules::MODEL_ID),
        crate::economy::quote::types::GameId::Craps
        | crate::economy::quote::types::GameId::Baccarat
        | crate::economy::quote::types::GameId::Blackjack
        | crate::economy::quote::types::GameId::LightningBaccarat
        | crate::economy::quote::types::GameId::GoldenWealthBaccarat
        | crate::economy::quote::types::GameId::LightningBlackjack
        | crate::economy::quote::types::GameId::DragonTiger => {
            Err(invalid(event.book, "unsupported financial model"))
        }
    }
}

pub(super) fn immutable(book: BookId, record: &BookRecord) -> Result<(), DomainError> {
    if record.chance_is_frozen() {
        return Err(invalid(book, "chance is frozen; resolve the accepted plan"));
    }
    Ok(())
}

pub(super) fn settle(event: &Settled, record: &BookRecord) -> Result<(), DomainError> {
    if let Some(plan) = &record.blackjack_continuation {
        return check_blackjack_gross(plan, record, event);
    }
    if record.boosted_continuation.is_some() {
        return settle_boosted(event, record);
    }
    if record.baccarat_continuation.is_some() {
        return settle_baccarat(event, record);
    }
    if record.dragon_continuation.is_some() {
        return settle_dragon(event, record);
    }
    settle_draw(event, record)
}

fn settle_baccarat(event: &Settled, record: &BookRecord) -> Result<(), DomainError> {
    if let Some(plan) = &record.baccarat_continuation {
        if event.gross != plan.gross()? || event.earned_carry.is_some() {
            return Err(invalid(event.book, "Baccarat gross differs"));
        }
    }
    Ok(())
}

fn settle_dragon(event: &Settled, record: &BookRecord) -> Result<(), DomainError> {
    if let Some(plan) = &record.dragon_continuation {
        if event.gross != plan.gross()? || event.earned_carry.is_some() {
            return Err(invalid(
                event.book,
                "settlement differs from accepted Dragon chance",
            ));
        }
    }
    Ok(())
}

fn settle_draw(event: &Settled, record: &BookRecord) -> Result<(), DomainError> {
    let Some(plan) = &record.draw_plan else {
        return Ok(());
    };
    let resolved = plan
        .resolve(plan.request())
        .map_err(|_| invalid(event.book, "cannot resolve accepted native inputs"))?;
    if event.gross != resolved.gross() || event.earned_carry.is_some() {
        return Err(invalid(
            event.book,
            "settlement differs from the accepted native draw",
        ));
    }
    Ok(())
}

fn settle_boosted(event: &Settled, record: &BookRecord) -> Result<(), DomainError> {
    if let Some(plan) = &record.boosted_continuation {
        if event.gross != plan.gross()? || event.earned_carry.is_some() {
            return Err(invalid(event.book, "Boosted gross differs"));
        }
    }
    Ok(())
}

fn check_blackjack_gross(
    plan: &crate::economy::blackjack_continuation::BlackjackContinuation,
    r: &BookRecord,
    e: &Settled,
) -> Result<(), DomainError> {
    if Some(e.gross) != plan.gross(&r.blackjack_actions)?
        || e.earned_carry.map(|award| award.carry.multiplier)
            != plan.earned(&r.blackjack_actions)?
    {
        return Err(invalid(e.book, "Blackjack original decision gross differs"));
    }
    Ok(())
}
