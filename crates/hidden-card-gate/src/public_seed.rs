//! The public instance: one public seed fixes every hand's deck (ONCHAIN §8.2).
//!
//! This is what a public chain can host. Every observer reads the seed, so the mechanics
//! (pending-action lock, retry, records, timeout default) can be right while the hole card
//! and the future shoe are open to anyone who still has a decision to make.

use std::collections::BTreeMap;

use crate::domain::{
    Action, Availability, Card, ComputationRecord, DeckPos, Disclosure, DomainError, DomainFacts,
    Fault, HandId, Observer, Outcome, PrivateDomain, Seed, Settlement, Ticket, View, DECK_LEN,
    FIRST_DRAW, HOLE, OPEN_CARDS,
};

/// The public deck of `hand` under `seed`: a Fisher–Yates shuffle driven by `SplitMix64`.
///
/// It is the public specification the reconstruction attacker replays.
#[must_use]
pub fn public_deck(seed: &Seed, hand: HandId) -> [Card; DECK_LEN] {
    let mut state = u64::from(hand.0).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for chunk in seed.0.chunks_exact(8) {
        let mut word = [0u8; 8];
        word.copy_from_slice(chunk);
        state ^= u64::from_le_bytes(word);
        splitmix(&mut state);
    }
    let mut deck = [Card(0); DECK_LEN];
    for (index, card) in (0u8..).zip(deck.iter_mut()) {
        *card = Card(index);
    }
    for top in (1..DECK_LEN).rev() {
        let pick = uniform_below(&mut state, top + 1);
        deck.swap(top, pick);
    }
    deck
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A uniform draw in `0..bound` by rejection, without modulo bias.
fn uniform_below(state: &mut u64, bound: usize) -> usize {
    let bound = bound as u64;
    let zone = u64::MAX - u64::MAX % bound;
    loop {
        let draw = splitmix(state);
        if draw < zone {
            // `draw % bound < bound <= DECK_LEN`, so the conversion is lossless.
            return usize::try_from(draw % bound).unwrap_or(0);
        }
    }
}

#[derive(Clone, Debug)]
struct HandState {
    deck: [Card; DECK_LEN],
    next_draw: DeckPos,
    drawn: Vec<DeckPos>,
    pending: Option<(Ticket, Action)>,
    failed: Option<(Ticket, Action)>,
    stood: bool,
    settled: bool,
}

impl HandState {
    fn card(&self, pos: DeckPos) -> Card {
        self.deck[usize::from(pos.0)]
    }

    fn take_pending(&mut self, ticket: Ticket) -> Result<Action, DomainError> {
        match self.pending {
            Some((pending, action)) if pending == ticket => {
                self.pending = None;
                Ok(action)
            }
            Some(_) | None => Err(DomainError::UnknownTicket(ticket)),
        }
    }
}

/// The public-seed domain: every observer reads `seed`.
#[derive(Clone, Debug)]
pub struct PublicSeed {
    seed: Seed,
    hands: BTreeMap<HandId, HandState>,
    records: Vec<ComputationRecord>,
    next_ticket: u64,
}

impl PublicSeed {
    /// A public instance whose decks all derive from `seed`.
    #[must_use]
    pub fn new(seed: Seed) -> Self {
        Self {
            seed,
            hands: BTreeMap::new(),
            records: Vec::new(),
            next_ticket: 1,
        }
    }

    fn hand_mut(&mut self, hand: HandId) -> Result<&mut HandState, DomainError> {
        self.hands
            .get_mut(&hand)
            .ok_or(DomainError::HandNotOpen(hand))
    }

    fn queue(&mut self, hand: HandId, action: Action) -> Result<Ticket, DomainError> {
        let ticket = Ticket(self.next_ticket);
        let state = self.hand_mut(hand)?;
        state.pending = Some((ticket, action));
        self.next_ticket += 1;
        Ok(ticket)
    }

    fn record(&mut self, hand: HandId, ticket: Ticket, action: Action, outcome: Outcome) {
        self.records.push(ComputationRecord {
            hand,
            ticket,
            action,
            outcome,
        });
    }
}

impl PrivateDomain for PublicSeed {
    fn open(&mut self, hand: HandId) -> Result<(), DomainError> {
        if self.hands.contains_key(&hand) {
            return Err(DomainError::HandAlreadyOpen(hand));
        }
        let state = HandState {
            deck: public_deck(&self.seed, hand),
            next_draw: FIRST_DRAW,
            drawn: OPEN_CARDS.to_vec(),
            pending: None,
            failed: None,
            stood: false,
            settled: false,
        };
        self.hands.insert(hand, state);
        Ok(())
    }

    /// Every observer sees the same thing: the public seed and every dealt face.
    fn view(&self, hand: HandId, _observer: Observer) -> View {
        let cards = self.hands.get(&hand).map_or_else(Vec::new, |state| {
            state
                .drawn
                .iter()
                .map(|&pos| (pos, state.card(pos)))
                .collect()
        });
        View {
            entropy: vec![self.seed],
            cards,
        }
    }

    fn submit(&mut self, hand: HandId, action: Action) -> Result<Ticket, DomainError> {
        let state = self.hand_mut(hand)?;
        if state.stood || state.settled {
            return Err(DomainError::HandClosed(hand));
        }
        if state.pending.is_some() || state.failed.is_some() {
            return Err(DomainError::PendingAction(hand));
        }
        if action == Action::Hit && usize::from(state.next_draw.0) >= DECK_LEN {
            return Err(DomainError::DeckExhausted(hand));
        }
        self.queue(hand, action)
    }

    fn callback(&mut self, hand: HandId, ticket: Ticket) -> Result<Disclosure, DomainError> {
        let state = self.hand_mut(hand)?;
        let action = state.take_pending(ticket)?;
        let disclosure = match action {
            Action::Hit => {
                let pos = state.next_draw;
                state.next_draw = DeckPos(pos.0 + 1);
                state.drawn.push(pos);
                Disclosure::Card(pos, state.card(pos))
            }
            Action::Stand => {
                state.stood = true;
                Disclosure::Stood
            }
        };
        self.record(hand, ticket, action, Outcome::Completed);
        Ok(disclosure)
    }

    /// A public program computes every answer itself; nobody may sign one in.
    fn operator_answer(
        &mut self,
        _hand: HandId,
        ticket: Ticket,
        _answer: Disclosure,
    ) -> Result<(), DomainError> {
        Err(DomainError::Unauthorized(ticket))
    }

    fn fault(&mut self, hand: HandId, ticket: Ticket, fault: Fault) -> Result<(), DomainError> {
        let state = self.hand_mut(hand)?;
        let action = state.take_pending(ticket)?;
        state.failed = Some((ticket, action));
        self.record(hand, ticket, action, Outcome::Failed(fault));
        Ok(())
    }

    fn retry(&mut self, hand: HandId, ticket: Ticket) -> Result<Ticket, DomainError> {
        let state = self.hand_mut(hand)?;
        let action = match state.failed {
            Some((failed, action)) if failed == ticket => action,
            Some(_) | None => return Err(DomainError::UnknownTicket(ticket)),
        };
        state.failed = None;
        self.queue(hand, action)
    }

    /// The accepted legal default of a silent player is Stand.
    fn timeout(&mut self, hand: HandId) -> Result<Action, DomainError> {
        let state = self.hand_mut(hand)?;
        if state.stood || state.settled {
            return Err(DomainError::HandClosed(hand));
        }
        if state.pending.is_some() || state.failed.is_some() {
            return Err(DomainError::PendingAction(hand));
        }
        state.stood = true;
        Ok(Action::Stand)
    }

    /// A public program has no nodes to lose.
    fn lose_nodes(&mut self, _count: u8) -> Availability {
        Availability::Available
    }

    /// A public program has no cluster; open hands stay where they are.
    fn migrate(&mut self) -> Result<(), DomainError> {
        Ok(())
    }

    fn settle(&mut self, hand: HandId) -> Result<Settlement, DomainError> {
        let state = self.hand_mut(hand)?;
        if state.settled {
            return Err(DomainError::HandClosed(hand));
        }
        if state.pending.is_some() || state.failed.is_some() {
            return Err(DomainError::PendingAction(hand));
        }
        state.settled = true;
        state.drawn.push(HOLE);
        state.drawn.sort();
        let cards = state
            .drawn
            .iter()
            .map(|&pos| (pos, state.card(pos)))
            .collect();
        Ok(Settlement { cards })
    }

    fn records(&self) -> Vec<ComputationRecord> {
        self.records.clone()
    }

    fn facts(&self) -> DomainFacts {
        DomainFacts {
            membership: Some("none: one public program, no computation members"),
            code_and_version: Some("the edge-core release ELF, hashed in the release report"),
            upgrade_and_migration_powers: Some("none: upgrade authority revoked at genesis"),
            threshold: Some("none: no secret is shared"),
            data_availability: Some("the chain itself; the seed is public state"),
        }
    }
}
