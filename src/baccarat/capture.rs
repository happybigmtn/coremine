//! A sanitized recorded hand; never a replacement result in a browser session.
use super::rules::{deal, payout, Bet, BettingPolicy, Hand, Table};
use serde::Deserialize;
use std::collections::BTreeMap;
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedBet {
    pub target_id: String,
    pub stake_cents: i64,
}
#[derive(Clone, Debug, Deserialize)]
pub struct AmountState {
    pub balance_cents: i64,
    pub active_cents: i64,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedSettlement {
    pub gross_cents: i64,
    pub net_cents: i64,
    pub balance_cents: i64,
    pub active_cents: i64,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedPlacement {
    pub target_id: String,
    pub requested_cents: i64,
    pub effective_cents: i64,
    pub balance_cents: i64,
    pub active_cents: i64,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedWagerSettlement {
    pub target_id: String,
    pub stake_cents: i64,
    pub gross_cents: i64,
    pub net_cents: i64,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedFreshRound {
    pub initial: usize,
    #[serde(rename = "final")]
    pub final_round: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturedTable {
    CommissionA,
    NoCommissionG,
}
/// Fresh-shoe bookkeeping. The burn count is derived from the recorded final
/// count and dealt cards; it does not identify or reveal the burn card.
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedFreshShoe {
    pub deck_cards: usize,
    pub burned_cards: usize,
}
impl CapturedTable {
    pub fn index(self) -> usize {
        match self {
            Self::CommissionA => 0,
            Self::NoCommissionG => 6,
        }
    }
    pub fn no_commission(self) -> bool {
        match self {
            Self::CommissionA => false,
            Self::NoCommissionG => true,
        }
    }
}
#[derive(Clone, Debug, Deserialize)]
pub struct CaptureFixture {
    pub schema_version: u8,
    pub game_id: String,
    pub fixture_id: String,
    pub observation_mode: String,
    pub configuration: String,
    pub initial_balance_cents: i64,
    pub initial_round_number: usize,
    #[serde(default)]
    pub fresh_round: Option<CapturedFreshRound>,
    #[serde(default)]
    pub shoe_name: Option<String>,
    #[serde(default)]
    pub bet: Option<CapturedBet>,
    #[serde(default)]
    pub placements: Vec<CapturedPlacement>,
    #[serde(default)]
    pub submitted_bets: Vec<CapturedBet>,
    #[serde(default)]
    pub wager_settlements: Vec<CapturedWagerSettlement>,
    #[serde(default)]
    pub betting_policy: Option<BettingPolicy>,
    #[serde(default)]
    pub after_submit: Option<AmountState>,
    #[serde(default)]
    pub shoe_cards_before: Option<usize>,
    #[serde(default)]
    pub shoe_cards_after: Option<usize>,
    #[serde(default)]
    pub fresh_shoe: Option<CapturedFreshShoe>,
    pub after_place: AmountState,
    pub hand: Hand,
    pub settlement: CapturedSettlement,
}
impl CaptureFixture {
    /// Resolve the independently captured configuration and shoe together.
    pub fn table(&self) -> Result<CapturedTable, String> {
        if self.configuration == "commission"
            && (self.schema_version == 1
                || (self.schema_version == 2 && self.shoe_name.as_deref() == Some("A")))
        {
            return Ok(CapturedTable::CommissionA);
        }
        if (self.schema_version == 2 || self.schema_version == 3)
            && self.configuration == "no-commission"
            && self.shoe_name.as_deref() == Some("G")
        {
            return Ok(CapturedTable::NoCommissionG);
        }
        Err("Unsupported captured Baccarat configuration/shoe binding".into())
    }
    fn target(id: &str) -> Result<Bet, String> {
        match id {
            "player" => Ok(Bet::Player),
            "banker" => Ok(Bet::Banker),
            "tie" => Ok(Bet::Tie),
            "player-pair" => Ok(Bet::PlayerPair),
            "banker-pair" => Ok(Bet::BankerPair),
            "perfect-pair" => Ok(Bet::PerfectPair),
            "either-pair" => Ok(Bet::EitherPair),
            "player-bonus" => Ok(Bet::PlayerBonus),
            "banker-bonus" => Ok(Bet::BankerBonus),
            "super-six" => Ok(Bet::SuperSix),
            _ => Err("Unsupported captured Baccarat bet target".into()),
        }
    }
    pub fn preview_book(&self) -> Result<BTreeMap<Bet, i64>, String> {
        let mut book = BTreeMap::new();
        if self.schema_version == 1 {
            let bet = self.bet.as_ref().ok_or("Missing legacy captured bet")?;
            book.insert(Self::target(&bet.target_id)?, bet.stake_cents);
        } else {
            for p in &self.placements {
                let total: &mut i64 = book.entry(Self::target(&p.target_id)?).or_default();
                *total = total
                    .checked_add(p.effective_cents)
                    .ok_or("Captured stake overflow")?;
            }
        }
        Ok(book)
    }
    pub fn initial_chip(&self) -> Result<i64, String> {
        if self.schema_version == 1 {
            Ok(self
                .bet
                .as_ref()
                .ok_or("Missing legacy captured bet")?
                .stake_cents)
        } else {
            Ok(self
                .placements
                .first()
                .ok_or("Missing captured placement")?
                .requested_cents)
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if (self.schema_version != 1 && self.schema_version != 2 && self.schema_version != 3)
            || self.game_id != "baccarat"
            || self.observation_mode != "normal-demo"
        {
            return Err("Unsupported Baccarat capture projection".into());
        }
        if (self.schema_version == 3) != self.fresh_shoe.is_some() {
            return Err("Fresh-shoe capture requires its own schema and transition".into());
        }
        let configuration = self.table()?;
        let next_round = self
            .initial_round_number
            .checked_add(1)
            .ok_or("Captured round overflow")?;
        if self
            .fresh_round
            .as_ref()
            .is_some_and(|r| r.initial != self.initial_round_number || r.final_round != next_round)
        {
            return Err("Captured fresh round does not advance exactly once".into());
        }
        if self.hand.player.len() < 2
            || self.hand.banker.len() < 2
            || self.hand.player.len() > 3
            || self.hand.banker.len() > 3
            || self
                .hand
                .player
                .iter()
                .chain(&self.hand.banker)
                .any(|c| c.rank < 1 || c.rank > 13 || c.suit > 3)
        {
            return Err("Invalid recorded cards".into());
        }
        let mut sequence = vec![
            self.hand.player[0],
            self.hand.banker[0],
            self.hand.player[1],
            self.hand.banker[1],
        ];
        sequence.extend(self.hand.player.iter().skip(2));
        sequence.extend(self.hand.banker.iter().skip(2));
        let expected = deal(&mut sequence.into_iter())?;
        if expected != self.hand {
            return Err("Captured hand violates the configured draw rules".into());
        }
        let mut table = Table::new(0);
        table.no_commission = configuration.no_commission();
        table.balance = self.initial_balance_cents;
        if self.initial_balance_cents < 0 {
            return Err("Invalid captured initial balance".into());
        }
        if self.schema_version == 1 {
            let bet = self.bet.as_ref().ok_or("Missing legacy captured bet")?;
            if bet.target_id != "player"
                || bet.stake_cents < 100
                || !self.placements.is_empty()
                || !self.submitted_bets.is_empty()
                || !self.wager_settlements.is_empty()
                || self.betting_policy.is_some()
                || self.after_submit.is_some()
                || self.shoe_cards_before.is_some()
                || self.shoe_cards_after.is_some()
            {
                return Err("Unsupported legacy Baccarat projection".into());
            }
            table.place(Bet::Player, bet.stake_cents)?;
            // Legacy projections must never acquire capped placement semantics.
            if table.active() != bet.stake_cents {
                return Err("Captured legacy stake was clipped".into());
            }
        } else {
            let policy = self
                .betting_policy
                .as_ref()
                .ok_or("Missing captured shoe policy")?;
            if self.bet.is_some()
                || self.fresh_round.is_none()
                || self.placements.is_empty()
                || self.submitted_bets.is_empty()
                || policy
                    .limits
                    .values()
                    .any(|&(min, max)| min <= 0 || max < min)
                || policy.coefficients.values().any(|&(n, d)| n < 0 || d <= 0)
            {
                return Err("Invalid captured book or shoe policy".into());
            }
            table.policy = policy.clone();
            for p in &self.placements {
                let bet = Self::target(&p.target_id)?;
                let quote = table.quote(bet, p.requested_cents)?;
                if quote.effective != p.effective_cents || p.effective_cents <= 0 {
                    return Err("Captured effective increment does not reconcile".into());
                }
                table.place(bet, p.requested_cents)?;
                if table.balance != p.balance_cents || table.active() != p.active_cents {
                    return Err("Captured placement stage does not reconcile".into());
                }
            }
        }
        if table.balance != self.after_place.balance_cents
            || table.active() != self.after_place.active_cents
            || table.stakes != self.preview_book()?
        {
            return Err("Captured preview debit does not reconcile".into());
        }
        table.submit()?;
        if self.schema_version >= 2 {
            let after = self
                .after_submit
                .as_ref()
                .ok_or("Missing captured submitted state")?;
            let mut submitted = BTreeMap::new();
            for b in &self.submitted_bets {
                if b.stake_cents <= 0
                    || submitted
                        .insert(Self::target(&b.target_id)?, b.stake_cents)
                        .is_some()
                {
                    return Err("Invalid or duplicate captured submitted bet".into());
                }
            }
            if table.stakes != submitted
                || table.balance != after.balance_cents
                || table.active() != after.active_cents
            {
                return Err("Captured submitted book or refund does not reconcile".into());
            }
            self.validate_shoe()?;
        }
        let principal = table.active();
        let mut gross: i64 = 0;
        let mut rows = BTreeMap::new();
        for (&bet, &stake) in &table.stakes {
            let (ratio, push) = payout(bet, &self.hand, table.no_commission);
            let returned = if ratio.0 > 0 {
                stake
                    .checked_add(
                        stake
                            .checked_mul(ratio.0)
                            .ok_or("Captured payout overflow")?
                            / ratio.1,
                    )
                    .ok_or("Captured payout overflow")?
            } else if push {
                stake
            } else {
                0
            };
            gross = gross
                .checked_add(returned)
                .ok_or("Captured return overflow")?;
            rows.insert(bet, (stake, returned, returned - stake));
        }
        if self.schema_version >= 2 {
            let mut captured_rows = BTreeMap::new();
            for r in &self.wager_settlements {
                if captured_rows
                    .insert(
                        Self::target(&r.target_id)?,
                        (r.stake_cents, r.gross_cents, r.net_cents),
                    )
                    .is_some()
                {
                    return Err("Duplicate captured settlement target".into());
                }
            }
            if captured_rows != rows {
                return Err("Captured per-wager settlement does not reconcile".into());
            }
        }
        if gross != self.settlement.gross_cents
            || gross - principal != self.settlement.net_cents
            || table.balance.checked_add(gross) != Some(self.settlement.balance_cents)
            || self.settlement.active_cents != 0
        {
            return Err("Captured settlement does not reconcile".into());
        }
        Ok(())
    }
    fn validate_shoe(&self) -> Result<(), String> {
        let before = self
            .shoe_cards_before
            .ok_or("Missing captured shoe count")?;
        let after = self
            .shoe_cards_after
            .ok_or("Missing captured remaining shoe count")?;
        let played = self.hand.player.len() + self.hand.banker.len();
        if let Some(fresh) = &self.fresh_shoe {
            return self.validate_fresh_shoe(fresh, after, played);
        }
        if before > 416 || before.checked_sub(after) != Some(played) {
            return Err("Captured shoe transition does not reconcile".into());
        }
        Ok(())
    }
    fn validate_fresh_shoe(
        &self,
        fresh: &CapturedFreshShoe,
        after: usize,
        played: usize,
    ) -> Result<(), String> {
        if self.table()? != CapturedTable::NoCommissionG
            || self.initial_round_number != 0
            || self.shoe_cards_before != Some(0)
            || fresh.deck_cards != 416
            || !(2..=11).contains(&fresh.burned_cards)
        {
            return Err("Unsupported captured fresh-shoe start".into());
        }
        let consumed = after
            .checked_add(played)
            .and_then(|count| count.checked_add(fresh.burned_cards));
        if consumed != Some(fresh.deck_cards) {
            return Err("Captured fresh-shoe count does not reconcile".into());
        }
        Ok(())
    }
}
