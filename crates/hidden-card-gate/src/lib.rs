//! The B7 hidden-card gate as an executable fixture (ONCHAIN §8.2, §11 B7).
//!
//! [`PrivateDomain`] models a private domain for one Blackjack hole-card hand of hit/stand
//! decisions. [`run_attack_set`] runs B7's attack set against any implementation and names
//! each failure. [`PublicSeed`] is the public instance: a seed every observer can read. It
//! fails the attack set, so Blackjack and Lightning Blackjack stay out of every onchain game
//! set, and `edge-core` genesis refuses them.

mod attacks;
mod domain;
mod public_seed;

pub use attacks::{guess_card, run_attack_set, Attack, AttackResult, Failure, GateReport, Verdict};
pub use domain::{
    Action, Availability, Card, ComputationRecord, DeckPos, Disclosure, DomainError, DomainFacts,
    Fault, HandId, Observer, Outcome, PrivateDomain, Seed, Settlement, Ticket, View, DECK_LEN,
    FIRST_DRAW, HOLE, OPEN_CARDS,
};
pub use public_seed::{public_deck, PublicSeed};
