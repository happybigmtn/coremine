use super::identity::fingerprint;
use super::{DrawError, DrawPlan, NativeInputs, ALGORITHM, SCHEMA};
use crate::{
    american_roulette, dream_catcher,
    economy::quote::{
        types::{GameId, QuoteRequest, TableState},
        validate::{InvalidBook, ValidateBook},
    },
    mega_ball, xxxtreme_lightning_roulette,
};
use sha2::{Digest, Sha256};

pub(super) fn model(game: GameId) -> Result<&'static str, DrawError> {
    match game {
        GameId::AmericanRoulette => Ok("american-native-captured-v1"),
        GameId::XxxtremeLightningRoulette => Ok(xxxtreme_lightning_roulette::rules::MODEL_ID),
        GameId::DreamCatcher => Ok("dream-native-captured-v1"),
        GameId::MegaBall => Ok(mega_ball::rules::MODEL_ID),
        GameId::Craps
        | GameId::Baccarat
        | GameId::Blackjack
        | GameId::LightningBaccarat
        | GameId::GoldenWealthBaccarat
        | GameId::LightningBlackjack
        | GameId::DragonTiger => Err(DrawError::Unsupported(game)),
    }
}

pub(super) fn book(request: &QuoteRequest, inputs: &NativeInputs) -> Result<(), DrawError> {
    model(request.game)?;
    if request.table != TableState::Stateless {
        return Err(DrawError::Table);
    }
    if request.legs.is_empty() {
        return Err(InvalidBook::Rule("a native demo requires a nonempty book".into()).into());
    }
    match (request.game, inputs) {
        (GameId::AmericanRoulette, NativeInputs::FreshIndependent) => {
            american_roulette::economy::rules().validate_book(request)?;
        }
        (GameId::XxxtremeLightningRoulette, NativeInputs::FreshIndependent) => {
            xxxtreme_lightning_roulette::economy::rules().validate_book(request)?;
        }
        (GameId::DreamCatcher, NativeInputs::FreshIndependent) => {
            dream_catcher::economy::rules().validate_book(request)?;
        }
        (GameId::MegaBall, NativeInputs::MegaCards(cards)) => {
            mega_ball::economy::rules(cards).validate_book(request)?;
        }
        (
            GameId::AmericanRoulette | GameId::XxxtremeLightningRoulette | GameId::DreamCatcher,
            NativeInputs::MegaCards(_),
        )
        | (GameId::MegaBall, NativeInputs::FreshIndependent) => return Err(DrawError::Context),
        (
            GameId::Craps
            | GameId::Baccarat
            | GameId::Blackjack
            | GameId::LightningBaccarat
            | GameId::GoldenWealthBaccarat
            | GameId::LightningBlackjack
            | GameId::DragonTiger,
            NativeInputs::FreshIndependent | NativeInputs::MegaCards(_),
        ) => return Err(DrawError::Unsupported(request.game)),
    }
    Ok(())
}

pub(super) fn plan(plan: &DrawPlan, expected: &QuoteRequest) -> Result<(), DrawError> {
    if plan.schema != SCHEMA || plan.atomic_per_chip.is_some() {
        return Err(DrawError::Schema);
    }
    if plan.algorithm != ALGORITHM {
        return Err(DrawError::Algorithm);
    }
    if plan.model != model(plan.request.game)? {
        return Err(DrawError::Model);
    }
    if plan.fingerprint != fingerprint(plan.request.game)? {
        return Err(DrawError::Fingerprint);
    }
    if &plan.request != expected {
        return Err(DrawError::Request);
    }
    book(&plan.request, &plan.inputs)?;
    if plan.binding != binding(plan)? {
        return Err(DrawError::Binding);
    }
    Ok(())
}

pub(super) fn binding(plan: &DrawPlan) -> Result<[u8; 32], DrawError> {
    let bytes = serde_json::to_vec(&(
        plan.schema,
        &plan.algorithm,
        &plan.model,
        plan.fingerprint,
        &plan.request,
        plan.seed,
        &plan.inputs,
    ))?;
    Ok(Sha256::digest(bytes).into())
}
