//! Replays acceptance with the same public table-rule boundary as the keyboard.
use super::AgentError;
use crate::economy::{
    quote::{
        types::{GameId, QuoteRequest, TableState},
        validate::ValidateBook,
        QuoteService,
    },
    ratio::Ratio,
};
pub(super) fn rules(request: &QuoteRequest) -> Result<Box<dyn ValidateBook>, AgentError> {
    use crate::{
        american_roulette, blackjack, boosted_baccarat, craps, dragon_tiger, dream_catcher,
        golden_wealth_baccarat, lightning_baccarat, mega_ball, xxxtreme_lightning_roulette,
    };
    let validators: [(GameId, Box<dyn ValidateBook>); 11] = [
        (GameId::Craps, Box::new(craps::economy::rules())),
        (GameId::Baccarat, baccarat_rules(request)),
        (
            GameId::Blackjack,
            Box::new(blackjack::economy::Variant::Classic.rules()),
        ),
        (
            GameId::LightningBlackjack,
            Box::new(
                blackjack::economy::Variant::Lightning(blackjack::economy::Boost::default())
                    .rules(),
            ),
        ),
        (
            GameId::LightningBaccarat,
            Box::new(boosted_baccarat::economy::rules(
                &lightning_baccarat::rules::RULES,
            )),
        ),
        (
            GameId::GoldenWealthBaccarat,
            Box::new(boosted_baccarat::economy::rules(
                &golden_wealth_baccarat::rules::RULES,
            )),
        ),
        (
            GameId::AmericanRoulette,
            Box::new(american_roulette::economy::rules()),
        ),
        (
            GameId::XxxtremeLightningRoulette,
            Box::new(xxxtreme_lightning_roulette::economy::rules()),
        ),
        (
            GameId::DragonTiger,
            Box::new(dragon_tiger::economy::rules()),
        ),
        (
            GameId::DreamCatcher,
            Box::new(dream_catcher::economy::rules()),
        ),
        (
            GameId::MegaBall,
            Box::new(mega_ball::economy::bundle_rules()),
        ),
    ];
    validators
        .into_iter()
        .find(|(game, _)| *game == request.game)
        .map(|(_, rules)| rules)
        .ok_or_else(|| AgentError::Config("missing game validator".into()))
}
fn baccarat_rules(request: &QuoteRequest) -> Box<dyn ValidateBook> {
    // Only immutable public limits/mode are consulted. The generated shoe is never read.
    let mut metadata = crate::baccarat::rules::Table::new(0);
    if let TableState::Baccarat { no_commission, .. } = request.table {
        metadata.no_commission = no_commission;
    }
    Box::new(crate::baccarat::economy::rules(&metadata))
}

pub(super) fn authored_odds(quotes: &QuoteService) -> Result<bool, AgentError> {
    let cap = Ratio::new(1, 20).map_err(crate::economy::journal::ledger::DomainError::from)?;
    let exceptions = [
        "lightning-baccarat.player_pair.authored_v3",
        "lightning-baccarat.banker_pair.authored_v3",
        "golden-wealth-baccarat.player_pair.authored_v3",
        "golden-wealth-baccarat.banker_pair.authored_v3",
    ];
    for row in quotes
        .registry()
        .rows()
        .filter(|r| r.id.contains(".authored_v") || r.id == "lightning-blackjack.main.reshuffle_v2")
    {
        let Some(edge) = row.edge else {
            return Ok(false);
        };
        if !edge.is_positive() || (edge > cap && !exceptions.contains(&row.id.as_str())) {
            return Ok(false);
        }
    }
    Ok(true)
}
