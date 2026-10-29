//! Source-bound replay of an actual classic deal and its acknowledged public decisions.
use crate::blackjack::{
    economy::{Boost, Variant},
    rules::{Bet, Decision, Phase, Table, SEATS},
};
use crate::economy::quote::types::QuoteRequest;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundScript {
    available: i64,
    bets: [[i64; 3]; SEATS],
    decisions: Vec<Decision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lightning: Option<Boost>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedDeal {
    seed: u64,
    previous: Vec<RoundScript>,
    current: RoundScript,
}

fn finish(table: &mut Table) -> Result<(), String> {
    if table.phase == Phase::Dealer {
        table.complete_dealer()?;
        table.settle()?;
    }
    Ok(())
}
fn replay_round(table: &mut Table, round: &RoundScript) -> Result<(), String> {
    begin_round(table, round)?;
    for decision in &round.decisions {
        table.decide(*decision)?;
        finish(table)?;
    }
    Ok(())
}
fn place_round(table: &mut Table, round: &RoundScript) -> Result<(), String> {
    if table.phase == Phase::Settled {
        table.clear()?;
    }
    table.balance = round.available;
    place(table, &round.bets)?;
    if round.lightning.is_some() {
        table.balance = table
            .balance
            .checked_sub(table.active())
            .ok_or("fee overflow")?;
    }
    Ok(())
}
fn begin_round(table: &mut Table, round: &RoundScript) -> Result<(), String> {
    place_round(table, round)?;
    table.deal()?;
    table.reveal_opening()?;
    finish(table)
}
fn round_script(table: &Table, variant: Variant) -> Result<RoundScript, String> {
    let lightning = match variant {
        Variant::Classic => None,
        Variant::Lightning(boost) => Some(boost),
    };
    let fee = lightning.map_or(0, |boost| boost.stake);
    let reserved = table
        .active()
        .checked_add(fee)
        .ok_or("reservation overflow")?;
    let available = table
        .balance
        .checked_add(reserved)
        .ok_or("balance overflow")?;
    Ok(RoundScript {
        available,
        bets: std::array::from_fn(|seat| table.seats[seat].stakes),
        decisions: Vec::new(),
        lightning,
    })
}

fn place(table: &mut Table, bets: &[[i64; 3]; SEATS]) -> Result<(), String> {
    for (seat, stakes) in bets.iter().enumerate() {
        for bet in Bet::ALL {
            let amount = stakes[bet.index()];
            if amount != 0 {
                table.place(seat, bet, amount)?;
            }
        }
    }
    Ok(())
}
impl PreparedDeal {
    /// Stages the real table's next deal without changing it or revealing its cards.
    /// # Errors
    /// A stale/private shoe, nonclassic rules, unfinished prior round or overflow.
    pub fn prepare(table: &Table, prior: Option<(&Self, &[Decision])>) -> Result<Self, String> {
        Self::prepare_variant(table, Variant::Classic, prior)
    }
    /// Freezes an actual classic or Lightning deal and its already selected offer.
    /// # Errors
    /// A changed private cursor, malformed offer or different predecessor variant.
    pub fn prepare_variant(
        table: &Table,
        variant: Variant,
        prior: Option<(&Self, &[Decision])>,
    ) -> Result<Self, String> {
        let (seed, previous) = match prior {
            None => (table.origin_seed(), Vec::new()),
            Some((prior, decisions)) => (prior.seed, prior.completed(decisions)?),
        };
        let current = round_script(table, variant)?;
        let prepared = Self {
            seed,
            previous,
            current,
        };
        prepared.validate_table(table)?;
        Ok(prepared)
    }
    fn validate_table(&self, table: &Table) -> Result<(), String> {
        if self.before()?.continuation_identity() != table.continuation_identity() {
            return Err("Blackjack table differs from its original private cursor".into());
        }
        self.restore(&[])?;
        Ok(())
    }
    fn previous_table(&self) -> Result<Table, String> {
        let mut table = Table::new(self.seed);
        if self.current.lightning.is_some() {
            table.max_hands = crate::lightning_blackjack::rules::MAX_HANDS;
            table.double_after_split = false;
            table.reshuffle_every_round = true;
        }
        for round in &self.previous {
            replay_round(&mut table, round)?;
            if let Some(boost) = round.lightning {
                crate::lightning_blackjack::rules::Lightning::restore_frozen(
                    self.seed,
                    table.round,
                    boost,
                )
                .settle(&mut table);
            }
            if table.phase != Phase::Settled {
                return Err("prior Blackjack round remains live".into());
            }
        }
        Ok(table)
    }
    pub(crate) fn before(&self) -> Result<Table, String> {
        let mut table = self.previous_table()?;
        place_round(&mut table, &self.current)?;
        Ok(table)
    }
    pub(crate) fn request(&self) -> Result<QuoteRequest, String> {
        Ok(self.variant().request(&self.before()?))
    }
    /// Restores only the recorded deal and decisions, using the original rules and seed.
    /// # Errors
    /// A malformed or unreachable decision, unfinished predecessor or changed rules.
    pub fn restore(&self, decisions: &[Decision]) -> Result<Table, String> {
        self.validate_lightning()?;
        let mut table = self.previous_table()?;
        let mut current = self.current.clone();
        current.decisions = decisions.to_vec();
        replay_round(&mut table, &current)?;
        Ok(table)
    }
    fn completed(&self, decisions: &[Decision]) -> Result<Vec<RoundScript>, String> {
        if self.restore(decisions)?.phase != Phase::Settled {
            return Err("Blackjack cannot deal over an unfinished original hand".into());
        }
        let mut previous = self.previous.clone();
        let mut current = self.current.clone();
        current.decisions = decisions.to_vec();
        previous.push(current);
        Ok(previous)
    }
    pub(crate) fn follows(&self, prior: &Self, decisions: &[Decision]) -> Result<(), String> {
        if self.variant().game() != prior.variant().game()
            || self.seed != prior.seed
            || self.previous != prior.completed(decisions)?
        {
            return Err("Blackjack predecessor or decision cursor differs".into());
        }
        Ok(())
    }
    pub(crate) fn variant(&self) -> Variant {
        match self.current.lightning {
            Some(boost) => Variant::Lightning(boost),
            None => Variant::Classic,
        }
    }
    pub(crate) fn lightning(&self) -> Option<crate::lightning_blackjack::rules::Lightning> {
        self.current.lightning.map(|boost| {
            crate::lightning_blackjack::rules::Lightning::restore_frozen(
                self.seed,
                self.previous.len() + 1,
                boost,
            )
        })
    }
    fn validate_lightning(&self) -> Result<(), String> {
        let Some(boost) = self.current.lightning else {
            return Ok(());
        };
        let restored = crate::lightning_blackjack::rules::Lightning::restore_frozen(
            self.seed,
            self.previous.len() + 1,
            boost,
        );
        let carry = boost.carry();
        if (boost.multiplier, boost.limit) != (carry.multiplier.0, carry.limit.0) {
            return Err("Lightning carry is not canonical".into());
        }
        let stake = self.current.bets[0][0];
        if restored.quotes != boost.offer
            || boost.stake != stake
            || boost.eligible != stake.min(boost.limit)
        {
            return Err("Lightning offer or eligible Main differs".into());
        }
        Ok(())
    }
    pub(crate) fn is_initial(&self) -> bool {
        self.previous.is_empty()
    }
}
