//! Private deterministic continuation of the real shoe and virtual selector.
use crate::{
    boosted_baccarat::{
        economy,
        rules::{Round, Rules, Table},
    },
    economy::quote::{
        shoe::ShoeState,
        types::{GameId, TableState},
    },
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Variant {
    Lightning,
    Golden,
}
impl Variant {
    pub const fn rules(self) -> &'static Rules {
        match self {
            Self::Lightning => &crate::lightning_baccarat::rules::RULES,
            Self::Golden => &crate::golden_wealth_baccarat::rules::RULES,
        }
    }
    pub const fn game(self) -> GameId {
        self.rules().game
    }
    fn of(rules: &Rules) -> Result<Self, String> {
        if rules.game == GameId::LightningBaccarat {
            return Ok(Self::Lightning);
        }
        if rules.game == GameId::GoldenWealthBaccarat {
            return Ok(Self::Golden);
        }
        Err("Unsupported boosted Baccarat variant".into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShoeContinuation {
    origin_seed: u64,
    rounds: u64,
    variant: Variant,
}
impl ShoeContinuation {
    pub const fn variant(&self) -> Variant {
        self.variant
    }
    pub const fn revision(&self) -> u64 {
        self.rounds
    }
    fn regenerate(&self) -> Result<Table, String> {
        let mut table = Table::new(self.origin_seed, self.variant.rules());
        for _ in 0..self.rounds {
            let round = table.next_round();
            table.settle(round)?;
        }
        Ok(table)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedContinuation {
    before: ShoeContinuation,
    after: ShoeContinuation,
    round: Round,
    quote_shoe: ShoeState,
}
impl PreparedContinuation {
    pub const fn before(&self) -> &ShoeContinuation {
        &self.before
    }
    pub const fn after(&self) -> &ShoeContinuation {
        &self.after
    }
    pub const fn round(&self) -> &Round {
        &self.round
    }
    pub const fn quote_shoe(&self) -> ShoeState {
        self.quote_shoe
    }
    fn stage(before: ShoeContinuation) -> Result<Self, String> {
        let mut table = before.regenerate()?;
        table.reshuffle_if_short();
        let TableState::Shoe { shoe } =
            economy::table_state(&table).map_err(|error| error.to_string())?
        else {
            return Err("Invalid boosted shoe quote".into());
        };
        let round = table.next_round();
        let after = ShoeContinuation {
            rounds: before
                .rounds
                .checked_add(1)
                .ok_or("Boosted cursor overflow")?,
            ..before.clone()
        };
        Ok(Self {
            before,
            after,
            round,
            quote_shoe: shoe,
        })
    }
    pub fn validate(&self) -> Result<(), String> {
        if *self != Self::stage(self.before.clone())? {
            return Err("Invalid boosted shoe or virtual selection".into());
        }
        Ok(())
    }
    pub fn follows(&self, prior: &Self) -> Result<(), String> {
        self.validate()?;
        prior.validate()?;
        if self.before.origin_seed != prior.after.origin_seed
            || self.before.variant != prior.after.variant
            || self.before.rounds < prior.after.rounds
        {
            return Err("Stale boosted Baccarat continuation".into());
        }
        Ok(())
    }
}
impl Table {
    fn descriptor(&self) -> Result<ShoeContinuation, String> {
        Ok(ShoeContinuation {
            origin_seed: self.origin_seed,
            rounds: self.rounds,
            variant: Variant::of(self.rules)?,
        })
    }
    fn matches_private(&self, other: &Self) -> bool {
        self.shoe == other.shoe
            && self.burned == other.burned
            && self.cards_dealt == other.cards_dealt
            && self.rounds == other.rounds
            && self.rules.game == other.rules.game
    }
    pub fn prepare_continuation(&self) -> Result<PreparedContinuation, String> {
        let before = self.descriptor()?;
        if !self.matches_private(&before.regenerate()?) {
            return Err("Boosted shoe differs from original chance".into());
        }
        PreparedContinuation::stage(before)
    }
    pub fn install_continuation(&mut self, plan: &PreparedContinuation) -> Result<Round, String> {
        plan.validate()?;
        if self.descriptor()? != plan.before || !self.matches_private(&plan.before.regenerate()?) {
            return Err("Stale boosted prestate".into());
        }
        self.install_private(&plan.after)?;
        Ok(plan.round.clone())
    }
    fn install_private(&mut self, state: &ShoeContinuation) -> Result<(), String> {
        let original = state.regenerate()?;
        if self.rules.game != state.variant.game() {
            return Err("Wrong boosted variant".into());
        }
        self.shoe = original.shoe;
        self.burned = original.burned;
        self.rng = original.rng;
        self.origin_seed = original.origin_seed;
        self.cards_dealt = original.cards_dealt;
        Ok(())
    }
    pub fn restore_presentation(&mut self, plan: &PreparedContinuation) -> Result<(), String> {
        plan.validate()?;
        let original = plan.before.regenerate()?;
        self.install_private(&plan.after)?;
        self.rounds = original.rounds;
        self.history = original.history;
        Ok(())
    }
}
