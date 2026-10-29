//! A trait-level model of a private domain hosting one Blackjack hole-card hand of hit/stand
//! decisions (ONCHAIN §8.2): secret generation, authorized disclosure, abort, timeout
//! default and retry.
//!
//! The deal is fixed: deck position 0 and 2 are the player's cards, 1 is the dealer's up
//! card and 3 the hole card; every hit draws the next position from 4 on. The model carries
//! no wagers or payouts: B7 asks only who can learn which card when, and whether the hand
//! still finishes.

use thiserror::Error;

/// One hand, named publicly by the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct HandId(pub u32);

/// One card of a single 52-card deck, `0..52`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card(pub u8);

/// A position in the hand's deck order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeckPos(pub u8);

/// A computation the domain was paid to run for one signed action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket(pub u64);

/// Entropy bytes an observer holds: a seed, a share or a ciphertext.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seed(pub [u8; 32]);

/// Number of cards in the model's deck.
pub const DECK_LEN: usize = 52;
/// The dealer's hole card.
pub const HOLE: DeckPos = DeckPos(3);
/// The first card a hit draws.
pub const FIRST_DRAW: DeckPos = DeckPos(4);
/// Positions disclosed to everyone when the hand opens.
pub const OPEN_CARDS: [DeckPos; 3] = [DeckPos(0), DeckPos(1), DeckPos(2)];

/// A player decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Hit,
    Stand,
}

/// Everyone the attack set lets try to learn hidden state (ONCHAIN §8.2 observer model).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observer {
    Player,
    Founder,
    /// One malicious private-computation member, including one that left the cluster.
    MaliciousNode,
    /// The relay that carries actions and callbacks.
    MaliciousRelay,
    /// A member that joined through a cluster migration.
    NewMember,
}

/// What an observer holds about a hand: entropy-bearing bytes and the cards shown to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub entropy: Vec<Seed>,
    pub cards: Vec<(DeckPos, Card)>,
}

/// The authorized result of a completed computation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disclosure {
    /// A hit drew this card.
    Card(DeckPos, Card),
    /// The player stood; no card is disclosed.
    Stood,
}

impl Disclosure {
    /// The card this disclosure shows, if any.
    #[must_use]
    pub fn card(self) -> Option<Card> {
        match self {
            Self::Card(_, card) => Some(card),
            Self::Stood => None,
        }
    }
}

/// Every card of a settled hand, the hole included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settlement {
    pub cards: Vec<(DeckPos, Card)>,
}

impl Settlement {
    /// The card at `pos`, if the hand dealt it.
    #[must_use]
    pub fn card_at(&self, pos: DeckPos) -> Option<Card> {
        self.cards
            .iter()
            .find(|(dealt, _)| *dealt == pos)
            .map(|(_, card)| *card)
    }
}

/// A fault the environment injects into a pending computation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Paid for, then expired before it ran (Arcium: 180 slots in the queue).
    PaidButExpired,
    /// Started, then aborted on a detected fault.
    Aborted,
}

/// How a computation ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Failed(Fault),
}

/// One recorded computation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComputationRecord {
    pub hand: HandId,
    pub ticket: Ticket,
    pub action: Action,
    pub outcome: Outcome,
}

/// Whether the domain can still run computations after losing nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    Unavailable,
}

/// The operational facts B7 requires a candidate to record; `None` is unrecorded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DomainFacts {
    pub membership: Option<&'static str>,
    pub code_and_version: Option<&'static str>,
    pub upgrade_and_migration_powers: Option<&'static str>,
    pub threshold: Option<&'static str>,
    pub data_availability: Option<&'static str>,
}

/// A refusal by the domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum DomainError {
    #[error("hand {0:?} is not open")]
    HandNotOpen(HandId),
    #[error("hand {0:?} is already open; a new deck needs a new hand")]
    HandAlreadyOpen(HandId),
    #[error("hand {0:?} takes no further decisions")]
    HandClosed(HandId),
    #[error("hand {0:?} already has a pending action")]
    PendingAction(HandId),
    #[error("ticket {0:?} is not the hand's pending or failed computation")]
    UnknownTicket(Ticket),
    #[error("only the domain's own computation may answer ticket {0:?}")]
    Unauthorized(Ticket),
    #[error("the domain cannot run computations")]
    Unavailable,
    #[error("hand {0:?} has drawn every card; only Stand remains")]
    DeckExhausted(HandId),
}

/// A private domain for hole-card hands, driven by the attack set.
///
/// An adapter for a real candidate reports in [`PrivateDomain::view`] what the observer
/// holds: every card it can read or derive by any means goes in [`View::cards`], and raw
/// entropy goes in [`View::entropy`]. The reconstruction attacker reads a card shown face up
/// and replays entropy only through [`crate::public_deck`], so an adapter whose own
/// derivation differs must decode it into `cards` itself.
pub trait PrivateDomain {
    /// Secret generation: deals a new hand and discloses [`OPEN_CARDS`] to everyone.
    ///
    /// # Errors
    ///
    /// [`DomainError::HandAlreadyOpen`]: a new deck needs a new hand.
    fn open(&mut self, hand: HandId) -> Result<(), DomainError>;
    /// Everything `observer` holds about `hand` now.
    fn view(&self, hand: HandId, observer: Observer) -> View;
    /// Queues the computation for one signed action; one pending action per hand.
    ///
    /// # Errors
    ///
    /// [`DomainError::PendingAction`] while another action is pending or failed,
    /// [`DomainError::HandClosed`] after Stand or settlement,
    /// [`DomainError::DeckExhausted`] for a Hit once every card is drawn.
    fn submit(&mut self, hand: HandId, action: Action) -> Result<Ticket, DomainError>;
    /// Delivers the pending computation's authorized disclosure.
    ///
    /// # Errors
    ///
    /// [`DomainError::UnknownTicket`] unless `ticket` is pending.
    fn callback(&mut self, hand: HandId, ticket: Ticket) -> Result<Disclosure, DomainError>;
    /// An answer for `ticket` signed by the operator instead of computed by the domain.
    ///
    /// # Errors
    ///
    /// [`DomainError::Unauthorized`] in every domain that passes B7.
    fn operator_answer(
        &mut self,
        hand: HandId,
        ticket: Ticket,
        answer: Disclosure,
    ) -> Result<(), DomainError>;
    /// Injects `fault` into the pending computation `ticket`.
    ///
    /// # Errors
    ///
    /// [`DomainError::UnknownTicket`] unless `ticket` is pending.
    fn fault(&mut self, hand: HandId, ticket: Ticket, fault: Fault) -> Result<(), DomainError>;
    /// Re-queues the failed computation `ticket` with its identical encrypted input.
    ///
    /// # Errors
    ///
    /// [`DomainError::UnknownTicket`] unless `ticket` is the hand's failed computation.
    fn retry(&mut self, hand: HandId, ticket: Ticket) -> Result<Ticket, DomainError>;
    /// The player stays silent: runs the hand's previously accepted legal default.
    ///
    /// # Errors
    ///
    /// [`DomainError::Unavailable`] while the domain cannot compute, or the refusals of
    /// [`PrivateDomain::submit`].
    fn timeout(&mut self, hand: HandId) -> Result<Action, DomainError>;
    /// Loses `count` nodes; their state goes to [`Observer::MaliciousNode`].
    fn lose_nodes(&mut self, count: u8) -> Availability;
    /// Moves every open hand to a new cluster.
    ///
    /// # Errors
    ///
    /// The domain's refusal to migrate an open hand.
    fn migrate(&mut self) -> Result<(), DomainError>;
    /// Reveals the hole and closes the hand.
    ///
    /// # Errors
    ///
    /// [`DomainError::PendingAction`] while an action is pending or failed,
    /// [`DomainError::HandClosed`] once settled.
    fn settle(&mut self, hand: HandId) -> Result<Settlement, DomainError>;
    /// Every computation so far, failed ones included.
    fn records(&self) -> Vec<ComputationRecord>;
    /// The recorded operational facts.
    fn facts(&self) -> DomainFacts;
}
