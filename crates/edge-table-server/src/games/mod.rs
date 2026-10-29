//! Every game's slot (ADR 0001): one module per game, each in a directory the game owns,
//! registered in lobby order. American Roulette keeps its module at
//! [`crate::american_roulette`]. This file and `web/src/games/registry.ts` are the two
//! registries; no other shared file names a game.
use crate::game::GameRegistry;

pub mod baccarat;
pub mod blackjack;
pub mod craps;
pub mod dragon_tiger;
pub mod dream_catcher;
pub mod golden_wealth_baccarat;
pub mod lightning_baccarat;
pub mod lightning_blackjack;
pub mod mega_ball;
pub mod xxxtreme_lightning_roulette;

/// Registers every game in lobby order.
pub fn register_all(registry: &mut GameRegistry) {
    crate::american_roulette::module::register(registry);
    xxxtreme_lightning_roulette::register(registry);
    dream_catcher::register(registry);
    mega_ball::register(registry);
    craps::register(registry);
    baccarat::register(registry);
    golden_wealth_baccarat::register(registry);
    lightning_baccarat::register(registry);
    dragon_tiger::register(registry);
    blackjack::register(registry);
    lightning_blackjack::register(registry);
}
