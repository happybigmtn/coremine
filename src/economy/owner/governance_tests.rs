//! Test-only invariant fault injection and pre-close wind-down checkpoints.
use super::{Backing, BookRequest, Commitment, Economy, EconomyError};
use crate::economy::{
    clock::{ScriptedClock, UnixTime},
    hash::Digest,
    journal::{
        events::{Envelope, HaltReason, TransferSource},
        halt::FaultKind,
        ApplyOutcome,
    },
    quote::types::{GameId, Leg, QuoteRequest, TableState, Target},
    units::{AccountId, BookId, Cents, DrawKey, Edge, SubAtomic, SubCents},
};

impl Economy {
    /// Corrupt an otherwise owner-built envelope after encoding, at the real journal seam.
    pub(super) fn test_corrupt(&mut self, mut envelope: Envelope) -> Envelope {
        if self.reject_next_owner_event {
            self.reject_next_owner_event = false;
            envelope.payload_hash = Digest::of_bytes(b"test-only broken owner encoding");
        }
        envelope
    }
}

#[test]
fn owner_quarantine_halts_the_real_command_without_changing_money() {
    exercise_fault(FaultKind::OwnerJournal);
}

#[test]
fn accepted_settlement_fault_preserves_real_queue_and_claims() {
    exercise_fault(FaultKind::Settlement);
}

#[test]
fn monitor_fault_preserves_real_queue_and_claims() {
    exercise_fault(FaultKind::ModelRisk);
}

fn accept(economy: &mut Economy, cents: i64) -> BookId {
    let request = QuoteRequest {
        game: GameId::AmericanRoulette,
        legs: vec![Leg::new("Straight", Target::number(1), Cents(cents))],
        table: TableState::Stateless,
    };
    let book = BookRequest {
        account: economy.player(),
        quote: economy.quotes().quote(&request).unwrap(),
        request,
        draw_key: DrawKey::new("fault:draw").unwrap(),
        run: None,
    };
    let Commitment::Accepted(id) = economy.commit_forced(book).unwrap() else {
        panic!("fixture refused");
    };
    id
}

/// The queued win and open book are real owner journeys. The checkpoint adds one
/// independently funded eligible holder with a 100-cent pre-existing distribution.
fn fixture() -> (Economy, ScriptedClock, BookId, AccountId) {
    let clock = ScriptedClock::at(UnixTime(1_792_108_800));
    let mut economy = Economy::genesis(clock.clone()).unwrap();
    let holder = economy.open_account().unwrap();
    economy
        .deposit(economy.player(), Cents(2_000_000), TransferSource::External)
        .unwrap();
    let win = accept(&mut economy, 2_000_000);
    let open = accept(&mut economy, 100);
    economy.settle(win, Cents(72_000_000)).unwrap();
    assert_eq!(economy.state().queue_debt().unwrap(), Cents(20_000_000));
    let mut state = economy.state().clone();
    let scale = 1_000_000_000_000_000_000;
    let view = state.accounts.get_mut(&holder).unwrap();
    view.holding.eligible = Edge(100);
    view.holding.accrued = SubCents(100 * scale);
    view.issued = Edge(100);
    view.accumulator = SubAtomic(100 * scale);
    state.supply.activated = SubAtomic(100 * scale);
    state.custody.distribution_credits = Cents(100);
    state.custody.external_in.0 += 100;
    let mut checkpoint = serde_json::to_value(economy.journal()).unwrap();
    checkpoint["state"] = serde_json::to_value(state).unwrap();
    economy.backing = Backing::Memory(serde_json::from_value(checkpoint).unwrap());
    assert_eq!(economy.edge(holder).unwrap().claimable, Cents(100));
    (economy, clock, open, holder)
}

fn exercise_fault(kind: FaultKind) {
    let (mut economy, clock, open, holder) = fixture();
    let before = economy.state().clone();
    let mut replay = economy.journal().clone();
    let start = economy.log().len();
    match kind {
        FaultKind::OwnerJournal => {
            economy.reject_next_owner_event = true;
            assert!(matches!(
                economy.deposit(economy.player(), Cents(100), TransferSource::External),
                Err(EconomyError::Rejected { .. })
            ));
            assert_eq!(economy.journal().quarantine().len(), 1);
        }
        FaultKind::Settlement => assert!(economy.settle(open, Cents(3_601)).is_err()),
        FaultKind::ModelRisk => economy.report_fault(kind, "monitor witness").unwrap(),
    }
    assert_eq!(economy.state().halt.unwrap().reason, HaltReason::Security);
    assert_eq!(economy.state().accounts, before.accounts);
    assert_eq!(economy.state().books, before.books);
    assert_eq!(economy.state().tranches, before.tranches);
    assert_eq!(economy.state().custody, before.custody);
    assert_eq!(economy.edge(holder).unwrap().claimable, Cents(100));
    economy.settle(open, Cents::ZERO).unwrap();
    economy.claim(holder, Cents(100)).unwrap();
    economy
        .withdraw(holder, Cents(100), TransferSource::External)
        .unwrap();
    economy.clear_fault(kind).unwrap();
    clock.advance(72 * 3_600);
    economy.tick().unwrap();
    assert!(economy.state().halt.is_none());
    for event in &economy.log()[start..] {
        assert!(matches!(
            replay.apply(event.clone()),
            ApplyOutcome::Applied { .. }
        ));
    }
    assert_eq!(replay.state(), economy.state());
}
