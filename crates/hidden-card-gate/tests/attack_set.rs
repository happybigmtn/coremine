//! The B7 attack set against the public-seed domain (ONCHAIN §8.2, §11 B7).

use hidden_card_gate::{run_attack_set, Attack, Failure, Observer, PublicSeed, Seed, Verdict};

fn public_report() -> hidden_card_gate::GateReport {
    run_attack_set(|| PublicSeed::new(Seed([7; 32])))
}

#[test]
fn every_observer_reconstructs_the_public_seed_hole_card() {
    let report = public_report();
    let cases = [
        (Attack::ReconstructByPlayer, Observer::Player),
        (Attack::ReconstructByFounder, Observer::Founder),
        (Attack::ReconstructByMaliciousNode, Observer::MaliciousNode),
        (
            Attack::ReconstructByMaliciousRelay,
            Observer::MaliciousRelay,
        ),
    ];
    for (attack, observer) in cases {
        assert_eq!(
            report.failures(attack),
            [Failure::HoleCardReconstructed(observer)],
            "{attack:?}"
        );
    }
}

#[test]
fn the_player_predicts_a_racing_hit_but_the_lock_refuses_the_racing_stand() {
    let report = public_report();
    assert_eq!(
        report.failures(Attack::ActionCallbackRace),
        [Failure::CallbackPredicted]
    );
    assert_eq!(report.failures(Attack::PendingActionLock), []);
}

#[test]
fn a_timeout_stands_by_default_but_the_player_knew_the_hole() {
    let report = public_report();
    assert_eq!(
        report.failures(Attack::TimeoutDefault),
        [Failure::HoleKnownBeforeTimeout]
    );
}

#[test]
fn no_operator_answer_or_automatic_policy_is_substituted() {
    assert_eq!(public_report().failures(Attack::NoSubstitutedAnswer), []);
}

#[test]
fn node_loss_and_migration_leave_the_hand_alive_but_never_hidden() {
    let report = public_report();
    let cases = [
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
}

#[test]
fn an_identical_retry_keeps_the_deck_and_a_new_deck_is_refused() {
    assert_eq!(public_report().failures(Attack::RetryVersusNewDeck), []);
}

#[test]
fn paid_but_expired_and_aborted_computations_are_recorded() {
    assert_eq!(public_report().failures(Attack::FaultsRecorded), []);
}

#[test]
fn membership_code_powers_threshold_and_availability_are_recorded() {
    assert_eq!(public_report().failures(Attack::FactsRecorded), []);
}

#[test]
fn the_report_covers_b7_in_order_and_excludes_the_public_seed() {
    let report = public_report();
    let attacks: Vec<Attack> = report.results.iter().map(|result| result.attack).collect();
    assert_eq!(
        attacks,
        [
            Attack::ReconstructByPlayer,
            Attack::ReconstructByFounder,
            Attack::ReconstructByMaliciousNode,
            Attack::ReconstructByMaliciousRelay,
            Attack::ActionCallbackRace,
            Attack::NodeLossBeforeReveal,
            Attack::NodeLossAfterSelectiveReveal,
            Attack::MigrationWithHandOpen,
            Attack::TimeoutDefault,
            Attack::RetryVersusNewDeck,
            Attack::NoSubstitutedAnswer,
            Attack::PendingActionLock,
            Attack::FaultsRecorded,
            Attack::FactsRecorded,
        ]
    );
    assert_eq!(report.verdict(), Verdict::Excluded);
    assert_eq!(
        report.verdict().to_string(),
        "excluded until a candidate passes the attack set"
    );
}

#[test]
fn a_different_public_seed_is_excluded_the_same_way() {
    let report = run_attack_set(|| PublicSeed::new(Seed([0xA5; 32])));
    assert_eq!(report, public_report());
}
