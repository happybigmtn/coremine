//! The public-seed domain's refusals and dealing, through the `PrivateDomain` interface.

// Tests: a failed setup step aborts the test with its context.
#![expect(clippy::expect_used)]

use hidden_card_gate::{
    Action, DeckPos, Disclosure, DomainError, Fault, HandId, Observer, PrivateDomain, PublicSeed,
    Seed, Ticket, DECK_LEN, FIRST_DRAW, HOLE,
};

const HAND: HandId = HandId(9);

fn opened() -> PublicSeed {
    let mut domain = PublicSeed::new(Seed([3; 32]));
    assert_eq!(domain.open(HAND), Ok(()));
    domain
}

#[test]
fn a_hand_that_was_never_opened_is_refused_everywhere() {
    let mut domain = PublicSeed::new(Seed([3; 32]));
    let missing = DomainError::HandNotOpen(HAND);
    assert_eq!(domain.submit(HAND, Action::Hit), Err(missing));
    assert_eq!(domain.timeout(HAND), Err(missing));
    assert_eq!(domain.settle(HAND), Err(missing));
    assert_eq!(domain.callback(HAND, Ticket(1)), Err(missing));
    assert_eq!(domain.fault(HAND, Ticket(1), Fault::Aborted), Err(missing));
    assert_eq!(domain.retry(HAND, Ticket(1)), Err(missing));
    assert_eq!(domain.view(HAND, Observer::Player).cards, []);
}

#[test]
fn tickets_other_than_the_pending_or_failed_one_are_refused() {
    let mut domain = opened();
    let ticket = domain.submit(HAND, Action::Hit).expect("hit");
    let stranger = Ticket(ticket.0 + 100);
    let unknown = DomainError::UnknownTicket(stranger);
    assert_eq!(domain.callback(HAND, stranger), Err(unknown));
    assert_eq!(domain.fault(HAND, stranger, Fault::Aborted), Err(unknown));
    assert_eq!(
        domain.retry(HAND, ticket),
        Err(DomainError::UnknownTicket(ticket))
    );
}

#[test]
fn a_pending_or_failed_action_blocks_timeout_settle_and_new_actions() {
    let mut domain = opened();
    let ticket = domain.submit(HAND, Action::Hit).expect("hit");
    let pending = DomainError::PendingAction(HAND);
    assert_eq!(domain.timeout(HAND), Err(pending));
    assert_eq!(domain.settle(HAND), Err(pending));
    domain
        .fault(HAND, ticket, Fault::PaidButExpired)
        .expect("fault");
    assert_eq!(domain.submit(HAND, Action::Stand), Err(pending));
    assert_eq!(domain.timeout(HAND), Err(pending));
    assert_eq!(domain.settle(HAND), Err(pending));
}

#[test]
fn a_stood_or_settled_hand_takes_no_further_decisions() {
    let mut domain = opened();
    let stand = domain.submit(HAND, Action::Stand).expect("stand");
    assert_eq!(domain.callback(HAND, stand), Ok(Disclosure::Stood));
    let closed = DomainError::HandClosed(HAND);
    assert_eq!(domain.submit(HAND, Action::Hit), Err(closed));
    assert_eq!(domain.timeout(HAND), Err(closed));
    domain.settle(HAND).expect("settle");
    assert_eq!(domain.settle(HAND), Err(closed));
}

#[test]
fn a_hit_past_the_last_card_is_refused_and_the_hand_can_still_stand() {
    let mut domain = opened();
    let hits = DECK_LEN - usize::from(FIRST_DRAW.0);
    for _ in 0..hits {
        let ticket = domain.submit(HAND, Action::Hit).expect("hit");
        domain.callback(HAND, ticket).expect("callback");
    }
    assert_eq!(
        domain.submit(HAND, Action::Hit),
        Err(DomainError::DeckExhausted(HAND))
    );
    let stand = domain.submit(HAND, Action::Stand).expect("stand");
    assert_eq!(domain.callback(HAND, stand), Ok(Disclosure::Stood));
}

#[test]
fn settlement_reveals_the_hole_after_the_open_cards_and_hits_in_deck_order() {
    let mut domain = opened();
    let ticket = domain.submit(HAND, Action::Hit).expect("hit");
    domain.callback(HAND, ticket).expect("callback");
    let settled = domain.settle(HAND).expect("settle");
    let positions: Vec<DeckPos> = settled.cards.iter().map(|(pos, _)| *pos).collect();
    assert_eq!(positions, [0, 1, 2, 3, 4].map(DeckPos));
    assert!(settled.card_at(HOLE).is_some());
}

#[test]
fn every_public_deck_is_a_permutation_of_the_52_cards() {
    for byte in 0..=255u8 {
        let deck = hidden_card_gate::public_deck(&Seed([byte; 32]), HandId(u32::from(byte)));
        let mut seen = [false; DECK_LEN];
        for card in deck {
            seen[usize::from(card.0)] = true;
        }
        assert!(seen.iter().all(|&found| found), "seed byte {byte}");
    }
}
