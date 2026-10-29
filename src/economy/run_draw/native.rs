use super::{DrawError, DrawPlan, NativeInputs, NativeRound, ResolvedDraw};
use crate::{
    american_roulette, dream_catcher,
    economy::{quote::types::GameId, units::Cents},
    mega_ball, xxxtreme_lightning_roulette,
};

pub(super) fn resolve(plan: &DrawPlan) -> Result<ResolvedDraw, DrawError> {
    match plan.request.game {
        GameId::AmericanRoulette => american(plan),
        GameId::XxxtremeLightningRoulette => xxxtreme(plan),
        GameId::DreamCatcher => dream(plan),
        GameId::MegaBall => mega(plan),
        GameId::Craps
        | GameId::Baccarat
        | GameId::Blackjack
        | GameId::LightningBaccarat
        | GameId::GoldenWealthBaccarat
        | GameId::LightningBlackjack
        | GameId::DragonTiger => Err(DrawError::Unsupported(plan.request.game)),
    }
}

fn sum_gross(values: impl IntoIterator<Item = Result<i64, DrawError>>) -> Result<Cents, DrawError> {
    values.into_iter().try_fold(Cents(0), |total, value| {
        total
            .0
            .checked_add(value?)
            .map(Cents)
            .ok_or(DrawError::Overflow)
    })
}

fn american(plan: &DrawPlan) -> Result<ResolvedDraw, DrawError> {
    use american_roulette::{
        economy::wager,
        rules::{Bet, Table},
    };
    let round = Table::new(plan.seed.value()).demonstration_round();
    round.validate().map_err(DrawError::Native)?;
    let roster = Bet::roster();
    let gross = sum_gross(plan.request.legs.iter().map(|leg| {
        let bet = roster
            .iter()
            .find(|bet| wager(**bet) == (leg.family.as_str(), leg.target))
            .ok_or(DrawError::Request)?;
        leg.stake
            .0
            .checked_mul(i64::from(round.return_multiple(*bet)))
            .ok_or(DrawError::Overflow)
    }))?;
    Ok(ResolvedDraw {
        round: NativeRound::American(round),
        gross,
    })
}

fn xxxtreme(plan: &DrawPlan) -> Result<ResolvedDraw, DrawError> {
    use xxxtreme_lightning_roulette::{
        economy::wager,
        rules::{Bet, Table},
    };
    let round = Table::new(plan.seed.value()).demonstration_round();
    round.validate().map_err(DrawError::Native)?;
    let roster = Bet::roster();
    let gross = sum_gross(plan.request.legs.iter().map(|leg| {
        let bet = roster
            .iter()
            .find(|bet| wager(**bet) == (leg.family.as_str(), leg.target))
            .ok_or(DrawError::Request)?;
        leg.stake
            .0
            .checked_mul(i64::from(round.return_multiple(*bet)))
            .ok_or(DrawError::Overflow)
    }))?;
    Ok(ResolvedDraw {
        round: NativeRound::Xxxtreme(round),
        gross,
    })
}

fn dream(plan: &DrawPlan) -> Result<ResolvedDraw, DrawError> {
    use dream_catcher::{
        economy::family,
        rules::{Bet, Table},
    };
    let round = Table::new(plan.seed.value()).demonstration_round();
    round.validate().map_err(DrawError::Native)?;
    let gross = sum_gross(plan.request.legs.iter().map(|leg| {
        let bet = Bet::ALL
            .iter()
            .find(|bet| family(**bet) == leg.family)
            .ok_or(DrawError::Request)?;
        // The native method applies its authored/captured multiplier and profit caps.
        Ok(round.gross(*bet, leg.stake.0))
    }))?;
    Ok(ResolvedDraw {
        round: NativeRound::Dream(round),
        gross,
    })
}

fn mega(plan: &DrawPlan) -> Result<ResolvedDraw, DrawError> {
    let NativeInputs::MegaCards(cards) = &plan.inputs else {
        return Err(DrawError::Context);
    };
    let price = plan.request.legs.first().ok_or(DrawError::Request)?.stake.0;
    let round = mega_ball::rules::Generator::new(plan.seed.value()).round(cards.clone(), price);
    let gross = Cents(round.gross().map_err(DrawError::Native)?);
    Ok(ResolvedDraw {
        round: NativeRound::Mega(round),
        gross,
    })
}
