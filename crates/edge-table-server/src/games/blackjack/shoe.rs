//! Blackjack's shoe (BJ ADR 0003; grill Q62-Q74, G1, G6, G7): the hole-safe public view of
//! the crate's eight-deck shoe, and where a reshuffle falls among a stage's draws.
//!
//! The crate deals its shoe to the last card and reshuffles a fresh one at whichever draw
//! finds it empty, usually inside a round (`Table::draw`). It keeps no shoe counter, so the
//! module reads the cards remaining (the sum of `unseen()`) before and after each operation:
//! a shuffle happened exactly when the count rose, and then the first *r* of the stage's draws
//! (the count before) came from the old shoe. A split's moved card is not a draw (G7).
//!
//! The view's `unseen` is the current shoe's composition less the cards from it seen face up,
//! never the crate's `unseen()` alone: while the hole card is down the crate's shoe no longer
//! holds it, and publishing `unseen()` would name it by subtraction (G1). Between rounds the two
//! agree, except on an exactly empty shoe, where the next round is dealt from a full fresh
//! shoe and that is what the view carries (G6). The commit's quote is the economy's own
//! (`Variant::request` on the live table, which the owner re-derives), so on an exactly empty
//! shoe it still conditions on the empty composition until CR-BJ6 lands in the economics lane.
use super::stage;
use crate::{cards::ShoeView, seat::Step};
use craps_terminal::{
    blackjack::rules::{Phase, Table},
    economy::quote::shoe::ShoeState,
};
use serde_json::Value;

/// Classic Blackjack's shoe: eight decks.
pub const DECKS: u16 = 8;
/// The cards in a full shoe.
pub const SIZE: u32 = 416;

/// The cards still in the crate's shoe.
#[must_use]
pub fn remaining(table: &Table) -> u32 {
    total(&table.unseen())
}

fn total(shoe: &ShoeState) -> u32 {
    shoe.counts
        .iter()
        .flatten()
        .map(|&count| u32::from(count))
        .sum()
}

/// A full eight-deck composition: what the crate's `shuffle` builds.
#[must_use]
pub fn fresh() -> ShoeState {
    ShoeState {
        counts: [[DECKS; 4]; 13],
    }
}

/// The cut reserve: the cards a cut card would leave behind. The crate deals to the last card
/// (ADR 0003), so there is none; CR-BJ1, if the economics lane lands it, gives the crate one
/// and this reads it, so the presentation changes by data only.
#[must_use]
pub const fn cut_reserve(_table: &Table) -> Option<u32> {
    None
}

/// Whether the round on `table` waits for the players (the hole card is down).
const fn deciding(table: &Table) -> bool {
    matches!(table.phase, Phase::Insurance | Phase::Player)
}

/// The module's count of the shoe beside the crate's table: which shoe this is, and which shoe
/// the face-down hole card came from. Kept with the table for the server's life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    /// The shoe's number at this table, from 1.
    number: u32,
    /// The shoe the hole card was drawn from, while it is face down.
    hole: Option<u32>,
}

impl Default for Count {
    fn default() -> Self {
        Self {
            number: 1,
            hole: None,
        }
    }
}

impl Count {
    /// The shoe's number at this table, from 1.
    #[must_use]
    pub const fn number(&self) -> u32 {
        self.number
    }

    /// The public view of `table`'s shoe.
    #[must_use]
    pub fn view(&self, table: &Table) -> ShoeView {
        let left = remaining(table);
        let mut unseen = table.unseen();
        if deciding(table) {
            // G1: the hole card left the shoe at the deal but has not been seen.
            if let (Some(shoe), Some(hole)) = (self.hole, table.dealer.get(1)) {
                if shoe == self.number {
                    add(&mut unseen, hole.rank, hole.suit);
                }
            }
        } else if left == 0 {
            unseen = fresh();
        }
        let reserve = cut_reserve(table);
        ShoeView {
            decks: DECKS,
            remaining: left,
            dealt: SIZE.saturating_sub(left),
            burned: 0,
            burn_card: None,
            cut_reached: reserve.is_some_and(|reserve| left < reserve),
            shoe: self.number,
            unseen: stage::FAMILY.unseen(&unseen),
        }
    }

    /// A fresh shoe's view, at the draw that reshuffled it.
    fn fresh_view(&self) -> ShoeView {
        ShoeView {
            decks: DECKS,
            remaining: SIZE,
            dealt: 0,
            burned: 0,
            burn_card: None,
            cut_reached: false,
            shoe: self.number,
            unseen: stage::FAMILY.unseen(&fresh()),
        }
    }

    /// Places a stage's shoe steps once the crate has moved `table` (G7). `before` is the
    /// cards the shoe held before the stage; the stage's first `moves` `dealt` steps move a
    /// card already on the felt (a split's) and are not draws; `deal` marks the deal stage,
    /// whose last draw is the hole card. A reshuffle puts the fresh shoe's view between the
    /// `before`-th and the next draw; a stage that drew, or turned the hole card, shows the
    /// view it leaves before its last game state; each game state carries the shoe number and
    /// the cut reserve.
    pub fn stage(
        &mut self,
        table: &Table,
        before: u32,
        moves: usize,
        deal: bool,
        steps: &mut Vec<Step>,
    ) {
        let after = remaining(table);
        let drawn: Vec<usize> = steps
            .iter()
            .enumerate()
            .filter(|(_, step)| matches!(step, Step::Dealt { .. }))
            .map(|(at, _)| at)
            .skip(moves)
            .collect();
        if after > before {
            self.number += 1;
            let draw = usize::try_from(before).unwrap_or(usize::MAX);
            let (at, offset) = drawn
                .get(draw)
                .map_or((steps.len(), None), |&at| (at, offset_of(&steps[at])));
            steps.insert(
                at,
                Step::Shoe {
                    view: self.fresh_view(),
                    offset_ms: offset,
                },
            );
        }
        if deal {
            self.hole = deciding(table).then_some(self.number);
        } else if !deciding(table) {
            self.hole = None;
        }
        // The table's last state before the outcome: a settling stage's settled state follows
        // the outcome, and the shoe moves with the cards, not the payout (BJ-08 order).
        let outcome = steps
            .iter()
            .position(|step| matches!(step, Step::Outcome { .. }))
            .unwrap_or(steps.len());
        let last_state = steps[..outcome]
            .iter()
            .rposition(|step| matches!(step, Step::GameState { .. }));
        // A stage that drew, or that turned the hole card (the round left the players), changes
        // the view; one that only answered a decision does not.
        if !drawn.is_empty() || !deciding(table) {
            let (at, offset) =
                last_state.map_or((steps.len(), None), |at| (at, offset_of(&steps[at])));
            steps.insert(
                at,
                Step::Shoe {
                    view: self.view(table),
                    offset_ms: offset,
                },
            );
        }
        for step in steps.iter_mut() {
            if let Step::GameState { state, .. } = step {
                self.stamp(table, state);
            }
        }
    }

    /// Adds the shoe number and the cut reserve to a game state.
    pub fn stamp(&self, table: &Table, state: &mut Value) {
        if let Some(fields) = state.as_object_mut() {
            fields.insert("shoe".into(), self.number.into());
            fields.insert("cut_reserve".into(), cut_reserve(table).into());
        }
    }
}

fn offset_of(step: &Step) -> Option<u64> {
    match step {
        Step::Dealt { offset_ms, .. } => Some(*offset_ms),
        Step::GameState { offset_ms, .. } => *offset_ms,
        _ => None,
    }
}

fn add(shoe: &mut ShoeState, rank: u8, suit: u8) {
    if let Some(count) = shoe
        .counts
        .get_mut(usize::from(rank.saturating_sub(1)))
        .and_then(|ranks| ranks.get_mut(usize::from(suit)))
    {
        *count = count.saturating_add(1);
    }
}
