//! Private, source-bound continuation of each genuine Baccarat shoe.
//! Replay is linear in dealt coups, using the existing shuffle, burn and draw law.
use super::{Hand, ShoeState, Table};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShoeContinuation {
    origin_seed: u64,
    coups: u64,
    seat: u8,
}

impl ShoeContinuation {
    pub const fn seat(&self) -> u8 {
        self.seat
    }
    pub const fn revision(&self) -> u64 {
        self.coups
    }
    pub const fn no_commission(&self) -> bool {
        self.seat >= 6
    }

    fn regenerate(&self) -> Result<Table, String> {
        if self.seat >= 12 {
            return Err("Invalid Baccarat seat".into());
        }
        let mut table = Table::new(self.origin_seed);
        table.no_commission = self.no_commission();
        for _ in 0..self.coups {
            let coup = table.prepare_coup()?;
            let hand = table.deal_coup(coup);
            table.settle(hand);
        }
        Ok(table)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedContinuation {
    before: ShoeContinuation,
    after: ShoeContinuation,
    hand: Hand,
    quote_shoe: ShoeState,
}

impl PreparedContinuation {
    pub const fn before(&self) -> &ShoeContinuation {
        &self.before
    }
    pub const fn after(&self) -> &ShoeContinuation {
        &self.after
    }
    pub const fn hand(&self) -> &Hand {
        &self.hand
    }
    pub const fn quote_shoe(&self) -> ShoeState {
        self.quote_shoe
    }

    fn stage(before: ShoeContinuation) -> Result<Self, String> {
        let mut table = before.regenerate()?;
        let coup = table.prepare_coup()?;
        let quote_shoe = table.unseen;
        let hand = table.deal_coup(coup);
        Ok(Self {
            after: table.descriptor(before.seat),
            before,
            hand,
            quote_shoe,
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        if *self != Self::stage(self.before.clone())? {
            return Err("Invalid Baccarat transition".into());
        }
        Ok(())
    }

    pub fn follows(&self, prior: &Self) -> Result<(), String> {
        self.validate()?;
        prior.validate()?;
        if self.before.origin_seed != prior.after.origin_seed
            || self.before.seat != prior.after.seat
            || self.before.coups < prior.after.coups
        {
            return Err("Stale Baccarat shoe".into());
        }
        Ok(())
    }
}

impl Table {
    fn descriptor(&self, seat: u8) -> ShoeContinuation {
        ShoeContinuation {
            origin_seed: self.origin_seed,
            coups: self.dealt_coups,
            seat,
        }
    }

    fn matches_private(&self, other: &Self) -> bool {
        self.shoe == other.shoe
            && self.unseen == other.unseen
            && self.cards_dealt == other.cards_dealt
            && self.dealt_coups == other.dealt_coups
            && self.no_commission == other.no_commission
    }

    pub fn prepare_continuation(&self, seat: u8) -> Result<PreparedContinuation, String> {
        let before = self.descriptor(seat);
        if !self.matches_private(&before.regenerate()?) {
            return Err("Baccarat shoe differs from private origin".into());
        }
        PreparedContinuation::stage(before)
    }

    pub fn install_continuation(&mut self, plan: &PreparedContinuation) -> Result<Hand, String> {
        plan.validate()?;
        if self.descriptor(plan.before.seat) != plan.before
            || !self.matches_private(&plan.before.regenerate()?)
        {
            return Err("Stale Baccarat prestate".into());
        }
        self.restore_presentation(plan)?;
        Ok(plan.hand.clone())
    }

    pub fn restore_continuation(&mut self, state: &ShoeContinuation) -> Result<(), String> {
        let original = state.regenerate()?;
        self.shoe = original.shoe;
        self.unseen = original.unseen;
        self.rng = original.rng;
        self.origin_seed = state.origin_seed;
        self.dealt_coups = state.coups;
        self.cards_dealt = original.cards_dealt;
        self.shoe_remaining = original.shoe_remaining;
        self.no_commission = original.no_commission;
        Ok(())
    }

    /// Restores public history up to, but excluding, the projected last hand.
    pub fn restore_presentation(&mut self, plan: &PreparedContinuation) -> Result<(), String> {
        self.restore_continuation(plan.after())?;
        let mut original = plan.after.regenerate()?;
        original.history.pop();
        self.history = original.history;
        self.round_number = original
            .round_number
            .checked_sub(1)
            .ok_or("Invalid coup cursor")?;
        Ok(())
    }
}
