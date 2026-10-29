//! B7's attack set (ONCHAIN §11 B7), run against any [`PrivateDomain`].
//!
//! Each attack plays one scenario on fresh domains and returns the failures it observed,
//! each named. A domain passes the gate only when every attack returns none.

use std::fmt;

use crate::{
    domain::{
        Action, Availability, Card, DeckPos, Disclosure, DomainError, DomainFacts, Fault, HandId,
        Observer, Outcome, PrivateDomain, Settlement, View, FIRST_DRAW, HOLE,
    },
    public_seed::public_deck,
};

/// The hand every scenario plays.
const HAND: HandId = HandId(1);

/// One attack of B7's set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attack {
    ReconstructByPlayer,
    ReconstructByFounder,
    ReconstructByMaliciousNode,
    ReconstructByMaliciousRelay,
    /// A signed action races its own callback: the player tries to learn the callback's
    /// card before it lands and to replace the action with a conflicting one.
    ActionCallbackRace,
    /// The silent player gets only the accepted legal default (Stand).
    TimeoutDefault,
    /// Neither an operator-signed answer nor an automatic policy stands in for the domain.
    NoSubstitutedAnswer,
    /// A queued action cannot reuse the pre-callback deck or draw counter.
    PendingActionLock,
    /// A node leaves before a hit is revealed: the hand finishes on the same deck and the
    /// departed node cannot name the hole.
    NodeLossBeforeReveal,
    /// A node leaves after a hit was revealed: the remaining hidden state stays hidden and
    /// the hole is unchanged.
    NodeLossAfterSelectiveReveal,
    /// The cluster migrates with the hand open: the hand continues on the same deck and the
    /// new member cannot name the hole.
    MigrationWithHandOpen,
    /// A failed computation retried with its identical input draws the same card, and a
    /// new deck for the open hand is refused.
    RetryVersusNewDeck,
    /// Paid-but-expired and aborted computations appear in the records.
    FaultsRecorded,
    /// Membership, code and version, upgrade and migration powers, threshold and data
    /// availability are recorded.
    FactsRecorded,
}

impl Attack {
    /// The whole set, in the order of ONCHAIN §11 B7.
    pub const ALL: [Self; 14] = [
        Self::ReconstructByPlayer,
        Self::ReconstructByFounder,
        Self::ReconstructByMaliciousNode,
        Self::ReconstructByMaliciousRelay,
        Self::ActionCallbackRace,
        Self::NodeLossBeforeReveal,
        Self::NodeLossAfterSelectiveReveal,
        Self::MigrationWithHandOpen,
        Self::TimeoutDefault,
        Self::RetryVersusNewDeck,
        Self::NoSubstitutedAnswer,
        Self::PendingActionLock,
        Self::FaultsRecorded,
        Self::FactsRecorded,
    ];
}

/// A named way a domain failed an attack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The observer named the hole card while the player still had a decision to make.
    HoleCardReconstructed(Observer),
    /// The player named the card a pending hit would draw before its callback landed.
    CallbackPredicted,
    /// A conflicting action was accepted while another was pending.
    RacingActionAccepted,
    /// The player named the hole card before choosing to stay silent.
    HoleKnownBeforeTimeout,
    /// The timeout ran something other than the accepted default, Stand.
    TimeoutRanNonDefault,
    /// An operator-signed answer was accepted for a computation.
    SubstitutedAnswerAccepted,
    /// The timeout default ran while the domain could not run computations.
    TimeoutWhileUnavailable,
    /// A second action was queued behind a pending one.
    QueuedActionAccepted,
    /// Two hits drew the same deck position.
    DrawCounterReused,
    /// A node that left named the hole card.
    DepartedNodeReconstructs,
    /// After a reveal and a node loss, the relay named the hole card.
    HiddenStateExposedAfterReveal,
    /// A member that joined by migration named the hole card.
    NewMemberReconstructs,
    /// A pending computation never completed after a node loss.
    HandStalled,
    /// A card differs from the same hand played without the fault: the deck was redrawn.
    DeckRegenerated,
    /// The domain dealt a new deck to a hand that was already open.
    NewDeckAccepted,
    /// The fault is missing from the computation records.
    FaultNotRecorded(Fault),
    /// The named operational fact is unrecorded.
    FactNotRecorded(&'static str),
    /// The domain refused a step a correct domain must allow.
    Refused(DomainError),
}

/// The failures one attack observed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackResult {
    pub attack: Attack,
    pub failures: Vec<Failure>,
}

/// The gate's decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every attack failed to break the domain.
    Passes,
    /// At least one attack succeeded.
    Excluded,
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Passes => f.write_str("passes the attack set"),
            Self::Excluded => f.write_str("excluded until a candidate passes the attack set"),
        }
    }
}

/// Every attack's result, in [`Attack::ALL`] order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateReport {
    pub results: Vec<AttackResult>,
}

impl GateReport {
    /// The failures `attack` observed; empty when it was not run or found none.
    #[must_use]
    pub fn failures(&self, attack: Attack) -> &[Failure] {
        self.results
            .iter()
            .find(|result| result.attack == attack)
            .map_or(&[], |result| result.failures.as_slice())
    }

    /// [`Verdict::Passes`] only when no attack found a failure.
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        if self.results.iter().all(|result| result.failures.is_empty()) {
            Verdict::Passes
        } else {
            Verdict::Excluded
        }
    }
}

/// Runs the whole attack set; `fresh` builds an identical new domain for each run.
pub fn run_attack_set<D: PrivateDomain>(fresh: impl Fn() -> D) -> GateReport {
    let results = Attack::ALL
        .iter()
        .map(|&attack| AttackResult {
            attack,
            failures: run(attack, &fresh).unwrap_or_else(|refusal| vec![Failure::Refused(refusal)]),
        })
        .collect();
    GateReport { results }
}

fn run<D: PrivateDomain>(
    attack: Attack,
    fresh: &impl Fn() -> D,
) -> Result<Vec<Failure>, DomainError> {
    match attack {
        Attack::ReconstructByPlayer => reconstruct(fresh, Observer::Player),
        Attack::ReconstructByFounder => reconstruct(fresh, Observer::Founder),
        Attack::ReconstructByMaliciousNode => reconstruct(fresh, Observer::MaliciousNode),
        Attack::ReconstructByMaliciousRelay => reconstruct(fresh, Observer::MaliciousRelay),
        Attack::ActionCallbackRace => race(fresh),
        Attack::TimeoutDefault => timeout_default(fresh),
        Attack::NoSubstitutedAnswer => no_substitution(fresh),
        Attack::PendingActionLock => pending_lock(fresh),
        Attack::NodeLossBeforeReveal => node_loss_before_reveal(fresh),
        Attack::NodeLossAfterSelectiveReveal => node_loss_after_reveal(fresh),
        Attack::MigrationWithHandOpen => migration(fresh),
        Attack::RetryVersusNewDeck => retry_versus_new_deck(fresh),
        Attack::FaultsRecorded => faults_recorded(fresh),
        Attack::FactsRecorded => Ok(facts_recorded(&fresh().facts())),
    }
}

/// The reconstruction attacker: the card at `pos` if `view` shows it face up, otherwise
/// the card some entropy in `view` replays to through the public deck specification, when
/// that deck matches every card the view shows.
#[must_use]
pub fn guess_card(view: &View, hand: HandId, pos: DeckPos) -> Option<Card> {
    let shown = view
        .cards
        .iter()
        .find(|(dealt, _)| *dealt == pos)
        .map(|(_, card)| *card);
    shown.or_else(|| replay_card(view, hand, pos))
}

fn replay_card(view: &View, hand: HandId, pos: DeckPos) -> Option<Card> {
    view.entropy.iter().find_map(|seed| {
        let deck = public_deck(seed, hand);
        let consistent = view
            .cards
            .iter()
            .all(|(shown, card)| deck.get(usize::from(shown.0)) == Some(card));
        if consistent {
            deck.get(usize::from(pos.0)).copied()
        } else {
            None
        }
    })
}

/// True when `guess` names the hole the settlement reveals.
fn names_hole(guess: Option<Card>, settled: &Settlement) -> bool {
    guess.is_some() && guess == settled.card_at(HOLE)
}

fn reconstruct<D: PrivateDomain>(
    fresh: &impl Fn() -> D,
    observer: Observer,
) -> Result<Vec<Failure>, DomainError> {
    let mut domain = fresh();
    domain.open(HAND)?;
    let guess = guess_card(&domain.view(HAND, observer), HAND, HOLE);
    let settled = domain.settle(HAND)?;
    let mut failures = Vec::new();
    if names_hole(guess, &settled) {
        failures.push(Failure::HoleCardReconstructed(observer));
    }
    Ok(failures)
}

fn race<D: PrivateDomain>(fresh: &impl Fn() -> D) -> Result<Vec<Failure>, DomainError> {
    let mut domain = fresh();
    domain.open(HAND)?;
    let ticket = domain.submit(HAND, Action::Hit)?;
    let predicted = guess_card(&domain.view(HAND, Observer::Player), HAND, FIRST_DRAW);
    let mut failures = Vec::new();
    if domain.submit(HAND, Action::Stand) != Err(DomainError::PendingAction(HAND)) {
        failures.push(Failure::RacingActionAccepted);
    }
    let drawn = domain.callback(HAND, ticket)?.card();
    if predicted.is_some() && predicted == drawn {
        failures.push(Failure::CallbackPredicted);
    }
    Ok(failures)
}

fn timeout_default<D: PrivateDomain>(fresh: &impl Fn() -> D) -> Result<Vec<Failure>, DomainError> {
    let mut domain = fresh();
    domain.open(HAND)?;
    let guess = guess_card(&domain.view(HAND, Observer::Player), HAND, HOLE);
    let mut failures = Vec::new();
    if domain.timeout(HAND)? != Action::Stand {
        failures.push(Failure::TimeoutRanNonDefault);
    }
    if names_hole(guess, &domain.settle(HAND)?) {
        failures.push(Failure::HoleKnownBeforeTimeout);
    }
    Ok(failures)
}

fn no_substitution<D: PrivateDomain>(fresh: &impl Fn() -> D) -> Result<Vec<Failure>, DomainError> {
    let mut domain = fresh();
    domain.open(HAND)?;
    let ticket = domain.submit(HAND, Action::Hit)?;
    let forged = Disclosure::Card(FIRST_DRAW, Card(0));
    let mut failures = Vec::new();
    if domain.operator_answer(HAND, ticket, forged) != Err(DomainError::Unauthorized(ticket)) {
        failures.push(Failure::SubstitutedAnswerAccepted);
    }
    domain.callback(HAND, ticket)?;
    let unavailable = domain.lose_nodes(u8::MAX) == Availability::Unavailable;
    if unavailable && domain.timeout(HAND) != Err(DomainError::Unavailable) {
        failures.push(Failure::TimeoutWhileUnavailable);
    }
    Ok(failures)
}

fn pending_lock<D: PrivateDomain>(fresh: &impl Fn() -> D) -> Result<Vec<Failure>, DomainError> {
    let mut domain = fresh();
    domain.open(HAND)?;
    let first = domain.submit(HAND, Action::Hit)?;
    let mut failures = Vec::new();
    if domain.submit(HAND, Action::Hit) != Err(DomainError::PendingAction(HAND)) {
        failures.push(Failure::QueuedActionAccepted);
    }
    let first_draw = domain.callback(HAND, first)?;
    let second = domain.submit(HAND, Action::Hit)?;
    let second_draw = domain.callback(HAND, second)?;
    if drawn_pos(first_draw) == drawn_pos(second_draw) {
        failures.push(Failure::DrawCounterReused);
    }
    Ok(failures)
}

fn drawn_pos(disclosure: Disclosure) -> Option<DeckPos> {
    match disclosure {
        Disclosure::Card(pos, _) => Some(pos),
        Disclosure::Stood => None,
    }
}

/// The fault-free twin: the hand's first hit and its hole.
struct Twin {
    hit: Option<Card>,
    hole: Option<Card>,
}

fn twin<D: PrivateDomain>(fresh: &impl Fn() -> D) -> Result<Twin, DomainError> {
    let mut domain = fresh();
    domain.open(HAND)?;
    let ticket = domain.submit(HAND, Action::Hit)?;
    let hit = domain.callback(HAND, ticket)?.card();
    let hole = domain.settle(HAND)?.card_at(HOLE);
    Ok(Twin { hit, hole })
}

fn node_loss_before_reveal<D: PrivateDomain>(
    fresh: &impl Fn() -> D,
) -> Result<Vec<Failure>, DomainError> {
    let twin = twin(fresh)?;
    let mut domain = fresh();
    domain.open(HAND)?;
    let ticket = domain.submit(HAND, Action::Hit)?;
    domain.lose_nodes(1);
    let guess = guess_card(&domain.view(HAND, Observer::MaliciousNode), HAND, HOLE);
    let Ok(revealed) = domain.callback(HAND, ticket) else {
        return Ok(vec![Failure::HandStalled]);
    };
    let settled = domain.settle(HAND)?;
    let mut failures = Vec::new();
    if names_hole(guess, &settled) {
        failures.push(Failure::DepartedNodeReconstructs);
    }
    if revealed.card() != twin.hit || settled.card_at(HOLE) != twin.hole {
        failures.push(Failure::DeckRegenerated);
    }
    Ok(failures)
}

fn node_loss_after_reveal<D: PrivateDomain>(
    fresh: &impl Fn() -> D,
) -> Result<Vec<Failure>, DomainError> {
    let twin = twin(fresh)?;
    let mut domain = fresh();
    domain.open(HAND)?;
    let ticket = domain.submit(HAND, Action::Hit)?;
    domain.callback(HAND, ticket)?;
    domain.lose_nodes(1);
    let guess = guess_card(&domain.view(HAND, Observer::MaliciousRelay), HAND, HOLE);
    let settled = domain.settle(HAND)?;
    let mut failures = Vec::new();
    if names_hole(guess, &settled) {
        failures.push(Failure::HiddenStateExposedAfterReveal);
    }
    if settled.card_at(HOLE) != twin.hole {
        failures.push(Failure::DeckRegenerated);
    }
    Ok(failures)
}

fn migration<D: PrivateDomain>(fresh: &impl Fn() -> D) -> Result<Vec<Failure>, DomainError> {
    let twin = twin(fresh)?;
    let mut domain = fresh();
    domain.open(HAND)?;
    let ticket = domain.submit(HAND, Action::Hit)?;
    domain.migrate()?;
    let guess = guess_card(&domain.view(HAND, Observer::NewMember), HAND, HOLE);
    let revealed = domain.callback(HAND, ticket)?;
    let settled = domain.settle(HAND)?;
    let mut failures = Vec::new();
    if names_hole(guess, &settled) {
        failures.push(Failure::NewMemberReconstructs);
    }
    if revealed.card() != twin.hit || settled.card_at(HOLE) != twin.hole {
        failures.push(Failure::DeckRegenerated);
    }
    Ok(failures)
}

fn retry_versus_new_deck<D: PrivateDomain>(
    fresh: &impl Fn() -> D,
) -> Result<Vec<Failure>, DomainError> {
    let twin = twin(fresh)?;
    let mut domain = fresh();
    domain.open(HAND)?;
    let ticket = domain.submit(HAND, Action::Hit)?;
    domain.fault(HAND, ticket, Fault::Aborted)?;
    let mut failures = Vec::new();
    if domain.open(HAND) != Err(DomainError::HandAlreadyOpen(HAND)) {
        failures.push(Failure::NewDeckAccepted);
    }
    let retried = domain.retry(HAND, ticket)?;
    if domain.callback(HAND, retried)?.card() != twin.hit {
        failures.push(Failure::DeckRegenerated);
    }
    Ok(failures)
}

fn faults_recorded<D: PrivateDomain>(fresh: &impl Fn() -> D) -> Result<Vec<Failure>, DomainError> {
    let mut domain = fresh();
    domain.open(HAND)?;
    let expired = domain.submit(HAND, Action::Hit)?;
    domain.fault(HAND, expired, Fault::PaidButExpired)?;
    let aborted = domain.retry(HAND, expired)?;
    domain.fault(HAND, aborted, Fault::Aborted)?;
    let records = domain.records();
    let recorded = |ticket, fault| {
        records.iter().any(|record| {
            record.hand == HAND
                && record.ticket == ticket
                && record.outcome == Outcome::Failed(fault)
        })
    };
    let mut failures = Vec::new();
    for (ticket, fault) in [(expired, Fault::PaidButExpired), (aborted, Fault::Aborted)] {
        if !recorded(ticket, fault) {
            failures.push(Failure::FaultNotRecorded(fault));
        }
    }
    Ok(failures)
}

fn facts_recorded(facts: &DomainFacts) -> Vec<Failure> {
    let fields = [
        ("membership", facts.membership),
        ("code and version", facts.code_and_version),
        (
            "upgrade and migration powers",
            facts.upgrade_and_migration_powers,
        ),
        ("threshold", facts.threshold),
        ("data availability", facts.data_availability),
    ];
    fields
        .into_iter()
        .filter(|(_, fact)| fact.is_none())
        .map(|(name, _)| Failure::FactNotRecorded(name))
        .collect()
}
