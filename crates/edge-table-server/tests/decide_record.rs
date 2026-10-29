//! The session's durable record of decision requests and the refusal order of `decide`
//! (S4 plan §2-§3; typed-decisions handoff): role (the node's gate, before the session) →
//! request seen (same arguments in the same round: the first answer again; otherwise
//! `request_conflict`) → no deciding round → a halted round (`recovery_required`) → `not_offered` → `stale_revision` → funding
//! (`insufficient_balance`) → apply. Seam: [`DecisionRecord::admit`] and
//! [`DecisionRecord::record`], plus [`Role::permits`] for the gate.
use edge_table_server::{
    decide::{Admission, DecideArgs, DecideRefusal, Deciding, DecisionRecord, Offer, RequestId},
    identity::Role,
};

fn args(action: &str, target: Option<&str>, revision: u32, request: &str) -> DecideArgs {
    DecideArgs {
        action: action.into(),
        target: target.map(Into::into),
        intent: 1,
        revision,
        request: RequestId::parse(request).unwrap_or_else(|e| unreachable!("{e}")),
    }
}

fn offer(action: &str, target: Option<&str>) -> Offer {
    Offer {
        action: action.into(),
        label: action.to_uppercase(),
        key: action.chars().next().unwrap_or('?'),
        target: target.map(Into::into),
        stake: None,
        room: None,
        unavailable: None,
    }
}

fn hand_offers() -> Vec<Offer> {
    let mut double = offer("double", Some("hand-1/1"));
    double.stake = Some(1_000);
    vec![
        offer("hit", Some("hand-1/1")),
        offer("stand", Some("hand-1/1")),
        double,
    ]
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "admit takes the round as an Option"
)]
fn deciding(offers: &[Offer], revision: u32) -> Option<Deciding<'_>> {
    Some(Deciding {
        intent: 1,
        offers,
        revision,
        halted: false,
    })
}

fn rule(refusal: &DecideRefusal) -> String {
    refusal.refusal().rule
}

fn refused<R: std::fmt::Debug>(admitted: Result<Admission<'_, R>, DecideRefusal>) -> String {
    match admitted {
        Err(refusal) => rule(&refusal),
        Ok(other) => unreachable!("admitted: {other:?}"),
    }
}

#[test]
fn a_watcher_cannot_decide() {
    let watcher = Role::Watcher {
        sessions: vec!["alice".into()],
    };
    assert!(!watcher.permits("decide", false));
    assert!(!Role::Status.permits("decide", false));
    assert!(Role::Writer.permits("decide", false));
}

#[test]
fn an_offered_action_at_the_current_revision_is_applied() {
    let record: DecisionRecord<&str> = DecisionRecord::new();
    let offers = hand_offers();
    let admitted = record.admit(
        &args("hit", Some("hand-1/1"), 0, "r1"),
        deciding(&offers, 0),
    );
    match admitted {
        Ok(Admission::Apply(offer)) => assert_eq!(offer.action, "hit"),
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn no_deciding_round_refuses_no_round() {
    let record: DecisionRecord<&str> = DecisionRecord::new();
    assert_eq!(
        refused(record.admit(&args("hit", Some("hand-1/1"), 0, "r1"), None)),
        "no_round"
    );
}

#[test]
fn an_action_or_target_not_on_offer_is_refused_not_offered() {
    let record: DecisionRecord<&str> = DecisionRecord::new();
    let offers = hand_offers();
    for (action, target) in [
        ("split", Some("hand-1/1")),
        ("cash_out", Some("hand-1/1")),
        ("insurance", None),
        ("hit", Some("hand-1/2")),
        ("hit", Some("hand-2/1")),
        ("hit", None),
    ] {
        let decided = args(action, target, 0, "r1");
        assert_eq!(
            refused(record.admit(&decided, deciding(&offers, 0))),
            "not_offered",
            "{action} {target:?}"
        );
    }
}

#[test]
fn a_table_wide_offer_refuses_a_target() {
    let record: DecisionRecord<&str> = DecisionRecord::new();
    let offers = vec![offer("insurance", None), offer("no_insurance", None)];
    assert!(matches!(
        record.admit(&args("insurance", None, 0, "r"), deciding(&offers, 0)),
        Ok(Admission::Apply(_))
    ));
    assert_eq!(
        refused(record.admit(
            &args("insurance", Some("hand-1/1"), 0, "r"),
            deciding(&offers, 0)
        )),
        "not_offered"
    );
}

#[test]
fn an_old_revision_is_refused_stale_and_names_the_current_one() {
    let record: DecisionRecord<&str> = DecisionRecord::new();
    let offers = hand_offers();
    for revision in [0, 2, 9] {
        match record.admit(
            &args("hit", Some("hand-1/1"), revision, "r"),
            deciding(&offers, 1),
        ) {
            Err(refusal @ DecideRefusal::StaleRevision { current: 1 }) => {
                assert_eq!(refusal.refusal().live_limit, Some(1));
            }
            other => unreachable!("{revision}: {other:?}"),
        }
    }
}

#[test]
fn not_offered_comes_before_stale_revision() {
    let record: DecisionRecord<&str> = DecisionRecord::new();
    let offers = hand_offers();
    assert_eq!(
        refused(record.admit(
            &args("split", Some("hand-1/1"), 7, "r"),
            deciding(&offers, 0)
        )),
        "not_offered"
    );
}

#[test]
fn an_unfunded_offer_is_refused_by_its_reason_after_the_revision_check() {
    let record: DecisionRecord<&str> = DecisionRecord::new();
    let mut offers = hand_offers();
    offers[2].unavailable = Some("Not enough balance for this decision".into());
    match record.admit(
        &args("double", Some("hand-1/1"), 0, "r"),
        deciding(&offers, 0),
    ) {
        Err(refusal) => {
            let refusal = refusal.refusal();
            assert_eq!(refusal.rule, "insufficient_balance");
            assert_eq!(refusal.reason, "Not enough balance for this decision");
        }
        other => unreachable!("{other:?}"),
    }
    assert_eq!(
        refused(record.admit(
            &args("double", Some("hand-1/1"), 3, "r"),
            deciding(&offers, 0)
        )),
        "stale_revision"
    );
}

#[test]
fn a_recorded_request_replays_its_first_answer_whatever_the_round_now_offers() {
    let mut record = DecisionRecord::new();
    let offers = hand_offers();
    let hit = args("hit", Some("hand-1/1"), 0, "r1");
    assert!(matches!(
        record.admit(&hit, deciding(&offers, 0)),
        Ok(Admission::Apply(_))
    ));
    record.record(1, hit.clone(), "first answer");
    // The offers moved on (revision 1), and even the round is gone: the same request
    // still gets its first answer, never a second hit.
    for now in [deciding(&offers, 1), None] {
        match record.admit(&hit, now) {
            Ok(Admission::Replay(reply)) => assert_eq!(*reply, "first answer"),
            other => unreachable!("{other:?}"),
        }
    }
    assert_eq!(record.len(), 1);
}

#[test]
fn a_request_reused_with_other_arguments_is_refused_request_conflict() {
    let mut record = DecisionRecord::new();
    let offers = hand_offers();
    record.record(1, args("hit", Some("hand-1/1"), 0, "r1"), "hit");
    for other in [
        args("stand", Some("hand-1/1"), 0, "r1"),
        args("hit", Some("hand-1/1"), 1, "r1"),
        args("hit", None, 0, "r1"),
    ] {
        assert_eq!(
            refused(record.admit(&other, deciding(&offers, 1))),
            "request_conflict",
            "{other:?}"
        );
    }
}

#[test]
fn a_request_from_an_earlier_round_conflicts_even_with_equal_arguments() {
    let mut record = DecisionRecord::new();
    let offers = hand_offers();
    let hit = args("hit", Some("hand-1/1"), 0, "r1");
    record.record(1, hit.clone(), "round 1");
    let next_round = Some(Deciding {
        intent: 2,
        offers: &offers,
        revision: 0,
        halted: false,
    });
    assert_eq!(refused(record.admit(&hit, next_round)), "request_conflict");
}

#[test]
fn request_conflict_comes_before_not_offered_and_stale_revision() {
    let mut record = DecisionRecord::new();
    let offers = hand_offers();
    record.record(1, args("hit", Some("hand-1/1"), 0, "r1"), "hit");
    assert_eq!(
        refused(record.admit(
            &args("split", Some("hand-9/9"), 5, "r1"),
            deciding(&offers, 0)
        )),
        "request_conflict"
    );
}

#[test]
fn a_refused_request_is_recorded_too_so_a_request_has_one_answer() {
    let mut record = DecisionRecord::new();
    let offers = hand_offers();
    let stale = args("hit", Some("hand-1/1"), 0, "late");
    assert_eq!(
        refused(record.admit(&stale, deciding(&offers, 1))),
        "stale_revision"
    );
    record.record(1, stale.clone(), "refused stale_revision");
    match record.admit(&stale, deciding(&offers, 0)) {
        Ok(Admission::Replay(reply)) => assert_eq!(*reply, "refused stale_revision"),
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn every_refusal_has_its_stable_rule_name() {
    let names: Vec<_> = [
        DecideRefusal::NoRound,
        DecideRefusal::RequestConflict,
        DecideRefusal::NotOffered,
        DecideRefusal::StaleRevision { current: 3 },
        DecideRefusal::Unfunded("short".into()),
        DecideRefusal::RecoveryRequired,
        DecideRefusal::StaleRound,
    ]
    .iter()
    .map(rule)
    .collect();
    assert_eq!(
        names,
        [
            "no_round",
            "request_conflict",
            "not_offered",
            "stale_revision",
            "insufficient_balance",
            "recovery_required",
            "stale_round",
        ]
    );
}

#[test]
fn a_halted_round_refuses_every_new_request_but_still_replays_answered_ones() {
    let mut record: DecisionRecord<&str> = DecisionRecord::new();
    let offers = hand_offers();
    record.record(1, args("hit", Some("hand-1/1"), 0, "r1"), "recovery");
    let halted = Some(Deciding {
        intent: 1,
        offers: &offers,
        revision: 0,
        halted: true,
    });
    assert!(matches!(
        record.admit(&args("hit", Some("hand-1/1"), 0, "r1"), halted),
        Ok(Admission::Replay(&"recovery"))
    ));
    // Before not_offered and stale_revision: nothing is decided until recovery.
    assert_eq!(
        refused(record.admit(&args("fold", None, 9, "r2"), halted)),
        "recovery_required"
    );
    assert_eq!(
        refused(record.admit(&args("stand", Some("hand-1/1"), 0, "r3"), halted)),
        "recovery_required"
    );
}

#[test]
fn a_request_refused_no_round_replays_no_round_and_conflicts_once_a_round_opens() {
    // Codex review of 0f3d57ca #3: an answer outside a round is still the request's answer, so
    // the same request sent again once a hand offers its action never becomes a decision.
    let mut record = DecisionRecord::new();
    let offers = hand_offers();
    let double = args("double", Some("hand-1/1"), 0, "r1");
    assert_eq!(refused(record.admit(&double, None)), "no_round");
    record.record_outside_round(double.clone(), "no_round");
    match record.admit(&double, None) {
        Ok(Admission::Replay(reply)) => assert_eq!(*reply, "no_round"),
        other => unreachable!("{other:?}"),
    }
    assert_eq!(
        refused(record.admit(&double, deciding(&offers, 0))),
        "request_conflict"
    );
    assert_eq!(record.len(), 1);
}

/// BJ-25 #1: targets and revisions restart every round, so a request built for an earlier
/// round names that round's intent and is refused `stale_round`: after a halted round's
/// `recovery_required` (the round is the server's to recover first), before `not_offered`
/// and `stale_revision` (a stale round's target and revision mean nothing in this one).
#[test]
fn a_request_for_another_round_is_refused_stale_round_before_the_offers_are_read() {
    let record: DecisionRecord<&str> = DecisionRecord::new();
    let offers = hand_offers();
    let mut late = args("double", Some("hand-1/1"), 0, "late");
    late.intent = 1;
    let next = Some(Deciding {
        intent: 2,
        offers: &offers,
        revision: 0,
        halted: false,
    });
    assert_eq!(refused(record.admit(&late, next)), "stale_round");
    let mut unoffered = args("fold", None, 9, "late-2");
    unoffered.intent = 1;
    assert_eq!(refused(record.admit(&unoffered, next)), "stale_round");
    let halted = Some(Deciding {
        intent: 2,
        offers: &offers,
        revision: 0,
        halted: true,
    });
    assert_eq!(refused(record.admit(&late, halted)), "recovery_required");
    late.intent = 2;
    assert!(matches!(record.admit(&late, next), Ok(Admission::Apply(_))));
}
