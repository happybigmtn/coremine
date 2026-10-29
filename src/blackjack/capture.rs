//! Sanitized ordinary-game fixture, reviewed separately from synthetic tests.
use super::rules::{Bet, Card, CashOutOffer, Decision, Phase, Table};
use serde::Deserialize;
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedCashOutOffer {
    pub seat: usize,
    pub hand: usize,
    pub stake_cents: i64,
    pub gross_cents: i64,
    pub eligible: bool,
    pub dealer_hole_revealed: bool,
    pub public_cards: Vec<String>,
    pub decision: String,
    pub phase: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedCashOutAcceptance {
    pub decision_type: String,
    pub gross_cents: i64,
    pub final_hand_status: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedSettlementRow {
    pub bet: String,
    pub stake_cents: i64,
    pub gross_cents: i64,
    pub multiplier: i64,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CaptureFixture {
    pub schema_version: u8,
    pub game_id: String,
    pub fixture_id: String,
    pub observation_mode: String,
    pub seat: usize,
    pub initial_balance_cents: i64,
    pub stake_cents: i64,
    pub after_place_balance_cents: i64,
    pub player_cards: Vec<String>,
    pub dealer_cards: Vec<String>,
    pub decisions: Vec<String>,
    #[serde(default)]
    pub player_draw_cards: Vec<String>,
    #[serde(default)]
    pub draw_sequence: Vec<String>,
    #[serde(default)]
    pub additional_stake_cents: i64,
    #[serde(default)]
    pub after_decision_balance_cents: Option<i64>,
    #[serde(default)]
    pub settlement_rows: Vec<CapturedSettlementRow>,
    pub gross_cents: i64,
    pub net_cents: i64,
    pub final_balance_cents: i64,
    #[serde(default)]
    pub cash_out_offer: Option<CapturedCashOutOffer>,
    #[serde(default)]
    pub cash_out_acceptance: Option<CapturedCashOutAcceptance>,
    #[serde(default)]
    pub journey: Option<super::journey::CapturedJourney>,
}
impl CaptureFixture {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version == 5 {
            return self
                .journey
                .as_ref()
                .ok_or("Multi-seat journey absent")?
                .validate(self);
        }
        if self.journey.is_some() {
            return Err("Multi-seat evidence requires schema5".into());
        }
        let stand = self.schema_version == 1
            && self.decisions == ["stand"]
            && self.cash_out_offer.is_none()
            && self.cash_out_acceptance.is_none();
        let cash_out = self.schema_version == 2
            && self.decisions == ["decline-insurance", "early-cash-out"]
            && self.cash_out_offer.is_some()
            && self.cash_out_acceptance.is_some();
        let double = self.schema_version == 3
            && self.decisions == ["double"]
            && self.cash_out_offer.is_none()
            && self.cash_out_acceptance.is_none()
            && self.player_draw_cards.len() == 1
            && self.additional_stake_cents == self.stake_cents
            && self
                .after_place_balance_cents
                .checked_sub(self.additional_stake_cents)
                == self.after_decision_balance_cents;
        // Schema4 carries the ordinary one-Hit bust witness. Further Hit/Stand
        // and Split traces need their own observed decision/card contracts.
        let hit = self.schema_version == 4
            && self.decisions == ["hit"]
            && self.cash_out_offer.is_some()
            && self.cash_out_acceptance.is_none()
            && self.player_draw_cards.len() == 1
            && self.additional_stake_cents == 0
            && self.after_decision_balance_cents == Some(self.after_place_balance_cents)
            && self.settlement_rows.len() == 1
            && self.settlement_rows[0].bet == "Main"
            && self.settlement_rows[0].stake_cents == self.stake_cents
            && self.settlement_rows[0].gross_cents == self.gross_cents
            && self.settlement_rows[0].multiplier == 0
            && self.gross_cents == 0;
        let decision_balance = if double || hit {
            self.after_decision_balance_cents
        } else {
            Some(self.after_place_balance_cents)
        };
        let total_stake = self.stake_cents.checked_add(self.additional_stake_cents);
        if (!stand && !cash_out && !double && !hit)
            || (!double
                && !hit
                && (!self.player_draw_cards.is_empty()
                    || !self.draw_sequence.is_empty()
                    || self.additional_stake_cents != 0
                    || self.after_decision_balance_cents.is_some()))
            || self.game_id != "blackjack"
            || self.observation_mode != "normal-demo"
            || self.seat >= 5
            || self.stake_cents < 50
            || self.player_cards.len() != 2
            || self.dealer_cards.len() < 2
            || self.initial_balance_cents.checked_sub(self.stake_cents)
                != Some(self.after_place_balance_cents)
            || decision_balance.and_then(|b| b.checked_add(self.gross_cents))
                != Some(self.final_balance_cents)
            || total_stake.and_then(|s| self.gross_cents.checked_sub(s)) != Some(self.net_cents)
        {
            return Err("Invalid ordinary Blackjack projection".into());
        }
        let mut probe = Table::new(0);
        probe.balance = self.initial_balance_cents;
        probe.replay_cards(self.card_sequence()?)?;
        probe.place(self.seat, Bet::Main, self.stake_cents)?;
        probe.deal()?;
        probe.reveal_opening()?;
        if hit {
            probe.install_cash_out_offer(
                self.supplied_offer(probe.round)?
                    .ok_or("Opening Cash Out offer absent")?,
            )?;
        }
        if cash_out {
            if probe.phase != Phase::Insurance || self.dealer_cards.len() != 2 {
                return Err("This cash-out witness requires the recorded insurance opening".into());
            }
            probe.decide(Decision::DeclineInsurance)?;
            probe.install_cash_out_offer(
                self.supplied_offer(probe.round)?
                    .ok_or("Captured offer absent")?,
            )?;
            let accepted = self
                .cash_out_acceptance
                .as_ref()
                .ok_or("Captured acceptance absent")?;
            if accepted.decision_type != "EarlyCashOut"
                || accepted.final_hand_status != "EarlyCashOut"
                || accepted.gross_cents != self.gross_cents
            {
                return Err("Cash-out receipt and captured quote disagree".into());
            }
            probe.decide(Decision::CashOut)?;
        } else {
            if probe.phase != Phase::Player {
                return Err("This fixture requires the recorded ordinary player decision".into());
            }
            probe.decide(if hit {
                Decision::Hit
            } else if double {
                Decision::Double
            } else {
                Decision::Stand
            })?;
            if double && Some(probe.balance) != self.after_decision_balance_cents {
                return Err("Recorded Double debit disagrees with accepted decision".into());
            }
            if hit && (probe.phase != Phase::Dealer || self.dealer_cards.len() != 2) {
                return Err("This Hit witness closes a bust hand without dealer draws".into());
            }
        }
        while probe.dealer_draw()? {}
        probe.settle()?;
        if probe.last_gross != self.gross_cents
            || probe.last_net != self.net_cents
            || probe.balance != self.final_balance_cents
            || probe.seats[self.seat].hands[0].cards
                != self
                    .player_cards
                    .iter()
                    .chain(&self.player_draw_cards)
                    .map(|s| Card::parse(s))
                    .collect::<Result<Vec<_>, _>>()?
            || probe.dealer
                != self
                    .dealer_cards
                    .iter()
                    .map(|s| Card::parse(s))
                    .collect::<Result<Vec<_>, _>>()?
        {
            return Err("Recorded cards and decision disagree with claimed settlement".into());
        }
        Ok(())
    }
    pub fn recorded_decision(&self, index: usize) -> Option<Decision> {
        if let Some(journey) = &self.journey {
            return journey.steps.get(index)?.decision();
        }
        match self.decisions.get(index)?.as_str() {
            "stand" => Some(Decision::Stand),
            "double" => Some(Decision::Double),
            "hit" => Some(Decision::Hit),
            "decline-insurance" => Some(Decision::DeclineInsurance),
            "early-cash-out" => Some(Decision::CashOut),
            _ => None,
        }
    }
    pub fn supplied_offer(&self, round: usize) -> Result<Option<CashOutOffer>, String> {
        let Some(offer) = &self.cash_out_offer else {
            return Ok(None);
        };
        let mut public = self.player_cards.clone();
        public.push(
            self.dealer_cards
                .first()
                .ok_or("Dealer upcard absent")?
                .clone(),
        );
        if offer.seat != self.seat
            || offer.hand != 0
            || offer.stake_cents != self.stake_cents
            || (self.schema_version != 4 && offer.gross_cents != self.gross_cents)
            || !offer.eligible
            || offer.dealer_hole_revealed
            || offer.public_cards != public
            || offer.decision != "EarlyCashOut"
            || offer.phase
                != if self.schema_version == 4 {
                    "player-decision-opening"
                } else {
                    "player-decision-after-insurance-decline"
                }
        {
            return Err("Invalid public cash-out offer binding".into());
        }
        Ok(Some(CashOutOffer {
            round,
            seat: offer.seat,
            hand: offer.hand,
            stake_cents: offer.stake_cents,
            gross_cents: offer.gross_cents,
            public_player_cards: self
                .player_cards
                .iter()
                .map(|c| Card::parse(c))
                .collect::<Result<_, _>>()?,
            dealer_upcard: Card::parse(self.dealer_cards.first().ok_or("Dealer upcard absent")?)?,
        }))
    }
    pub fn card_sequence(&self) -> Result<Vec<Card>, String> {
        if let Some(journey) = &self.journey {
            return journey.card_sequence(self);
        }
        if self.player_cards.len() < 2 || self.dealer_cards.len() < 2 {
            return Err("Incomplete opening cards".into());
        }
        let ordered = [
            &self.player_cards[0],
            &self.dealer_cards[0],
            &self.player_cards[1],
            &self.dealer_cards[1],
        ]
        .into_iter()
        .chain(self.player_draw_cards.iter())
        .chain(self.dealer_cards.iter().skip(2))
        .map(|s| Card::parse(s))
        .collect::<Result<Vec<_>, _>>()?;
        if matches!(self.schema_version, 3 | 4)
            && ordered
                != self
                    .draw_sequence
                    .iter()
                    .map(|s| Card::parse(s))
                    .collect::<Result<Vec<_>, _>>()?
        {
            return Err("Explicit draw sequence disagrees with opening and decision draws".into());
        }
        Ok(ordered)
    }
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let f: Self = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        f.validate()?;
        Ok(f)
    }
}
