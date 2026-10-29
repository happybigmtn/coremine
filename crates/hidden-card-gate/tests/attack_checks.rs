//! The attack set's own checks: it is passable by a domain that keeps the seed sealed, and
//! each mechanical check names the flaw of a deliberately broken domain.

use hidden_card_gate::{
    public_deck, run_attack_set, Action, Attack, Availability, ComputationRecord, DeckPos,
    Disclosure, DomainError, DomainFacts, Failure, Fault, HandId, Observer, Outcome, PrivateDomain,
    PublicSeed, Seed, Settlement, Ticket, Verdict, View, FIRST_DRAW, HOLE,
};

const SEED: Seed = Seed([7; 32]);

/// One deliberate defect of the test double.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Flaw {
    None,
    RefusesToDeal,
    AcceptsOperatorAnswers,
    TimeoutHits,
    ForgetsFaults,
    RecordsNoFacts,
    StallsAfterNodeLoss,
    TimesOutWhileUnavailable,
    ClaimsNewDeck,
    /// Shows the hole card face to every observer, with no entropy in the view.
    ShowsHole,
    /// Shows the card a pending hit will draw before its callback, with no entropy.
    ShowsPendingDraw,
}

/// The public-seed mechanics with the seed sealed away from every observer: a test double
/// showing the attack set can be passed, not a candidate domain.
struct Sealed {
    inner: PublicSeed,
    flaw: Flaw,
    nodes_lost: bool,
}

fn sealed(flaw: Flaw) -> Sealed {
    Sealed {
        inner: PublicSeed::new(SEED),
        flaw,
        nodes_lost: false,
    }
}

impl Sealed {
    fn stalled(&self) -> bool {
        self.nodes_lost && self.flaw == Flaw::StallsAfterNodeLoss
    }
}

impl PrivateDomain for Sealed {
    fn open(&mut self, hand: HandId) -> Result<(), DomainError> {
        if self.flaw == Flaw::RefusesToDeal {
            return Err(DomainError::Unavailable);
        }
        let result = self.inner.open(hand);
        if self.flaw == Flaw::ClaimsNewDeck && result == Err(DomainError::HandAlreadyOpen(hand)) {
            return Ok(());
        }
        result
    }

    fn view(&self, hand: HandId, observer: Observer) -> View {
        let mut cards = self.inner.view(hand, observer).cards;
        let pending_hidden = !cards.iter().any(|(pos, _)| *pos == FIRST_DRAW);
        let leaked = if self.flaw == Flaw::ShowsHole {
            Some(HOLE)
        } else if self.flaw == Flaw::ShowsPendingDraw && pending_hidden {
            Some(FIRST_DRAW)
        } else {
            None
        };
        if let Some(pos) = leaked {
            cards.push(face(hand, pos));
        }
        View {
            entropy: Vec::new(),
            cards,
        }
    }

    fn submit(&mut self, hand: HandId, action: Action) -> Result<Ticket, DomainError> {
        self.inner.submit(hand, action)
    }

    fn callback(&mut self, hand: HandId, ticket: Ticket) -> Result<Disclosure, DomainError> {
        if self.stalled() {
            return Err(DomainError::Unavailable);
        }
        self.inner.callback(hand, ticket)
    }

    fn operator_answer(
        &mut self,
        hand: HandId,
        ticket: Ticket,
        answer: Disclosure,
    ) -> Result<(), DomainError> {
        if self.flaw == Flaw::AcceptsOperatorAnswers {
            return Ok(());
        }
        self.inner.operator_answer(hand, ticket, answer)
    }

    fn fault(&mut self, hand: HandId, ticket: Ticket, fault: Fault) -> Result<(), DomainError> {
        self.inner.fault(hand, ticket, fault)
    }

    fn retry(&mut self, hand: HandId, ticket: Ticket) -> Result<Ticket, DomainError> {
        self.inner.retry(hand, ticket)
    }

    fn timeout(&mut self, hand: HandId) -> Result<Action, DomainError> {
        if self.stalled() {
            return Err(DomainError::Unavailable);
        }
        let action = self.inner.timeout(hand)?;
        if self.flaw == Flaw::TimeoutHits {
            return Ok(Action::Hit);
        }
        Ok(action)
    }

    fn lose_nodes(&mut self, count: u8) -> Availability {
        self.nodes_lost = true;
        let unavailable = [Flaw::StallsAfterNodeLoss, Flaw::TimesOutWhileUnavailable];
        if unavailable.contains(&self.flaw) {
            return Availability::Unavailable;
        }
        self.inner.lose_nodes(count)
    }

    fn migrate(&mut self) -> Result<(), DomainError> {
        self.inner.migrate()
    }

    fn settle(&mut self, hand: HandId) -> Result<Settlement, DomainError> {
        self.inner.settle(hand)
    }

    fn records(&self) -> Vec<ComputationRecord> {
        let mut records = self.inner.records();
        if self.flaw == Flaw::ForgetsFaults {
            records.retain(|record| record.outcome == Outcome::Completed);
        }
        records
    }

    fn facts(&self) -> DomainFacts {
        if self.flaw == Flaw::RecordsNoFacts {
            return DomainFacts::default();
        }
        self.inner.facts()
    }
}

fn face(hand: HandId, pos: DeckPos) -> (DeckPos, hidden_card_gate::Card) {
    (pos, public_deck(&SEED, hand)[usize::from(pos.0)])
}

#[test]
fn a_sealed_seed_passes_every_attack() {
    let report = run_attack_set(|| sealed(Flaw::None));
    assert_eq!(report.verdict(), Verdict::Passes);
    assert_eq!(report.verdict().to_string(), "passes the attack set");
}

#[test]
fn each_mechanical_flaw_is_named_by_its_attack() {
    let cases = [
        (
            Flaw::AcceptsOperatorAnswers,
            Attack::NoSubstitutedAnswer,
            vec![Failure::SubstitutedAnswerAccepted],
        ),
        (
            Flaw::TimesOutWhileUnavailable,
            Attack::NoSubstitutedAnswer,
            vec![Failure::TimeoutWhileUnavailable],
        ),
        (
            Flaw::TimeoutHits,
            Attack::TimeoutDefault,
            vec![Failure::TimeoutRanNonDefault],
        ),
        (
            Flaw::ForgetsFaults,
            Attack::FaultsRecorded,
            vec![
                Failure::FaultNotRecorded(Fault::PaidButExpired),
                Failure::FaultNotRecorded(Fault::Aborted),
            ],
        ),
        (
            Flaw::StallsAfterNodeLoss,
            Attack::NodeLossBeforeReveal,
            vec![Failure::HandStalled],
        ),
        (
            Flaw::ClaimsNewDeck,
            Attack::RetryVersusNewDeck,
            vec![Failure::NewDeckAccepted],
        ),
    ];
    for (flaw, attack, expected) in cases {
        let report = run_attack_set(|| sealed(flaw));
        assert_eq!(report.failures(attack), expected, "{attack:?}");
        assert_eq!(report.verdict(), Verdict::Excluded, "{attack:?}");
    }
}

#[test]
fn every_unrecorded_fact_is_named() {
    let report = run_attack_set(|| sealed(Flaw::RecordsNoFacts));
    let expected = [
        "membership",
        "code and version",
        "upgrade and migration powers",
        "threshold",
        "data availability",
    ]
    .map(Failure::FactNotRecorded);
    assert_eq!(report.failures(Attack::FactsRecorded), expected);
}

#[test]
fn a_domain_that_refuses_to_deal_fails_every_hand_attack_with_the_refusal() {
    let report = run_attack_set(|| sealed(Flaw::RefusesToDeal));
    for result in &report.results {
        let expected = if result.attack == Attack::FactsRecorded {
            vec![]
        } else {
            vec![Failure::Refused(DomainError::Unavailable)]
        };
        assert_eq!(result.failures, expected, "{:?}", result.attack);
    }
}

#[test]
fn a_hole_shown_face_up_without_entropy_is_named_by_every_secrecy_attack() {
    let report = run_attack_set(|| sealed(Flaw::ShowsHole));
    let cases = [
        (
            Attack::ReconstructByPlayer,
            Failure::HoleCardReconstructed(Observer::Player),
        ),
        (
            Attack::ReconstructByFounder,
            Failure::HoleCardReconstructed(Observer::Founder),
        ),
        (
            Attack::ReconstructByMaliciousNode,
            Failure::HoleCardReconstructed(Observer::MaliciousNode),
        ),
        (
            Attack::ReconstructByMaliciousRelay,
            Failure::HoleCardReconstructed(Observer::MaliciousRelay),
        ),
        (Attack::TimeoutDefault, Failure::HoleKnownBeforeTimeout),
        (
            Attack::NodeLossBeforeReveal,
            Failure::DepartedNodeReconstructs,
        ),
        (
            Attack::NodeLossAfterSelectiveReveal,
            Failure::HiddenStateExposedAfterReveal,
        ),
        (
            Attack::MigrationWithHandOpen,
            Failure::NewMemberReconstructs,
        ),
    ];
    for (attack, failure) in cases {
        assert_eq!(report.failures(attack), [failure], "{attack:?}");
    }
    assert_eq!(report.verdict(), Verdict::Excluded);
}

#[test]
fn a_pending_draw_shown_before_its_callback_is_named() {
    let report = run_attack_set(|| sealed(Flaw::ShowsPendingDraw));
    assert_eq!(
        report.failures(Attack::ActionCallbackRace),
        [Failure::CallbackPredicted]
    );
    assert_eq!(report.verdict(), Verdict::Excluded);
}
