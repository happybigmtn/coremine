//! Presentation of an already-published award; no fee, payout or readiness authority.
use super::{app::App, rules::Lightning};
use crate::{
    blackjack::rules::{score, Phase},
    rendering::{Motion, MotionState},
};
use std::time::Duration;
use tachyonfx::Interpolation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandBook {
    pub principal: i64,
    pub qualified: i64,
    pub fee: i64,
    pub multiplier: u8,
    pub historical: bool,
}

impl HandBook {
    pub fn public(app: &App) -> Self {
        let historical = app.cards.table.phase == Phase::Settled;
        let committed = !app.cards.table.betting();
        let lightning = &app.lightning;
        let (principal, qualified, fee, multiplier) = if historical || committed {
            // Decisions can add principal after the fee/carry snapshot. Settled
            // hands clear their live stakes, so their public receipts own the
            // historical exposure. Match the existing per-hand qualification
            // arithmetic without changing its provisional split/double policy.
            let exposure = |(principal, qualified), stake| {
                let portion = if lightning.round_stake > 0 {
                    stake * lightning.round_lightning / lightning.round_stake
                } else {
                    0
                };
                (principal + stake, qualified + portion)
            };
            let (principal, qualified) = if historical {
                app.cards
                    .table
                    .settlements
                    .iter()
                    .filter(|row| row.seat == 0 && row.hand.is_some())
                    .map(|row| row.stake)
                    .fold((0, 0), exposure)
            } else {
                app.cards.table.seats[0]
                    .hands
                    .iter()
                    .map(|hand| hand.stake)
                    .fold((0, 0), exposure)
            };
            (
                principal,
                qualified,
                lightning.round_fee,
                lightning.round_multiplier,
            )
        } else {
            (
                app.cards.table.seats[0].stakes[0],
                lightning.allocated_lightning,
                lightning.pending_fee,
                lightning.carried_multiplier,
            )
        };
        Self {
            principal,
            qualified,
            fee,
            multiplier,
            historical,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Award {
    pub round: usize,
    pub category: usize,
    pub multiplier: u8,
    pub eligible: i64,
    age: Duration,
    travel: Motion,
}

impl Award {
    /// Called only after Lightning::settle has published this round's receipt.
    pub fn from_public_receipt(app: &App) -> Option<Self> {
        let lightning: &Lightning = &app.lightning;
        if app.cards.table.phase != Phase::Settled || lightning.eligible_limit == 0 {
            return None;
        }
        let category = app
            .cards
            .table
            .settlements
            .iter()
            .filter_map(|receipt| {
                let hand = receipt.hand?;
                match receipt.label.as_str() {
                    "BLACKJACK" => Some(5),
                    "WIN" => Some(match score(&app.cards.public_player_cards(0, hand)).0 {
                        0..=17 => 0,
                        18 => 1,
                        19 => 2,
                        20 => 3,
                        _ => 4,
                    }),
                    _ => None,
                }
            })
            .max()?;
        Some(Self {
            round: app.cards.table.round,
            category,
            multiplier: lightning.carried_multiplier,
            eligible: lightning.eligible_limit,
            age: Duration::ZERO,
            travel: Motion::new(Duration::from_millis(650), Interpolation::SineOut),
        })
    }

    pub fn tick(&mut self, dt: Duration) {
        self.age = self.age.saturating_add(dt);
        self.travel.advance_to(self.age);
    }

    pub fn cancel(&mut self) {
        self.travel.cancel();
    }

    pub fn progress(&self) -> Option<f32> {
        (self.travel.state() == MotionState::Active).then(|| self.travel.progress())
    }

    pub fn impact(&self) -> bool {
        self.travel.state() == MotionState::Complete && self.age < Duration::from_millis(950)
    }
}
