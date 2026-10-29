//! Player decisions (seam spec "Rounds that wait for the player", ADR 0005, S4): the one
//! `decide {action, target?, intent, revision, request}` command every transport compiles a
//! decision to, the offers a deciding round publishes, the public records a decision leaves
//! (`decided`, `stake_added`), the refusal taxonomy, and the session's durable record of
//! decision requests that makes a retried `decide` replay its first answer.
//!
//! The money authority is the game's native owner call (its typed `Wallet` decision),
//! never a second stake debit: a `stake_added` is derived from
//! the acknowledged native transition (typed-decisions handoff, ROOT 2026-10-21).
use crate::{protocol::Refusal, seat::Step};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt};

/// The longest request ID a client may choose.
pub const REQUEST_MAX: usize = 64;

/// The longest action word.
pub const ACTION_MAX: usize = 32;

/// A client-chosen request ID: 1 to 64 of `A-Z a-z 0-9 _ -`. It names one decision intent
/// within the identity's table session; a retry of the same intent sends the same ID.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct RequestId(String);

impl RequestId {
    /// # Errors
    /// Empty, longer than [`REQUEST_MAX`], or a character outside `A-Za-z0-9_-`.
    pub fn parse(id: &str) -> Result<Self, String> {
        if id.is_empty() || id.len() > REQUEST_MAX {
            return Err(format!("request is 1 to {REQUEST_MAX} characters"));
        }
        if !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("request uses only A-Z, a-z, 0-9, _ and -".into());
        }
        Ok(Self(id.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for RequestId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        Self::parse(&id).map_err(serde::de::Error::custom)
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `decide`'s arguments. `action` is a word of the table's action vocabulary
/// (`TableInfo.actions`); `target` is the offer's target when it has one (a hand of a card
/// game, such as `hand-1/1`); `intent` is the deciding round's committed intent the client
/// saw (`state.intent`); `revision` is the deciding round's public decision revision the client saw
/// (`offered.revision`); `request` identifies the intent across retries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideArgs {
    #[serde(deserialize_with = "action")]
    pub action: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "target"
    )]
    pub target: Option<String>,
    /// The round the decision was made in (`state.intent`): targets and revisions restart
    /// every round, so a request held over from an earlier round is told apart by this.
    pub intent: u64,
    pub revision: u32,
    pub request: RequestId,
}

fn action<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let word = String::deserialize(deserializer)?;
    let shaped = !word.is_empty()
        && word.len() <= ACTION_MAX
        && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    if shaped {
        Ok(word)
    } else {
        Err(serde::de::Error::custom(
            "action is a lowercase word of the table's actions, such as hit",
        ))
    }
}

fn target<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    match Option::<String>::deserialize(deserializer)? {
        Some(target) if target.is_empty() => {
            Err(serde::de::Error::custom("target names an offer's target"))
        }
        target => Ok(target),
    }
}

/// One decision a deciding round offers: the action's word, its displayed label and key,
/// the target it applies to (a hand; none for a table-wide offer such as
/// insurance), the contingent stake it would add, and the economy's room for it. An offer
/// whose rule allows it but whose funding does not is published with `unavailable`, the
/// reason the decision bar shows; deciding it is refused by that reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub action: String,
    pub label: String,
    pub key: char,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stake: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
}

/// An action of a table's vocabulary as `TableInfo.actions` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableAction {
    pub id: String,
    pub key: char,
    pub label: String,
    /// The phases the action can be offered in.
    pub phases: Vec<String>,
}

/// Why a `decide` changed nothing. The node's role gate (a watcher, a status reader) stands
/// before these and refuses `role` before the command reaches the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecideRefusal {
    /// No round is waiting for a decision.
    NoRound,
    /// The request ID was used before with other arguments or in another round.
    RequestConflict,
    /// The action, or its target, is not among the round's offers.
    NotOffered,
    /// The offers moved on: `current` is the revision they carry now.
    StaleRevision { current: u32 },
    /// The rules allow the decision but the balance cannot fund it (the offer's reason).
    Unfunded(String),
    /// The economy refused the decision (its room, its balance, its own reasons).
    Economy(Refusal),
    /// The table and the economy disagree after an acknowledged decision; the round takes
    /// no more decisions until it is recovered.
    RecoveryRequired,
    /// The request names an earlier round's intent: its target and revision mean nothing in
    /// this round, which restarts both (BJ-25 #1).
    StaleRound,
}

impl DecideRefusal {
    /// The refusal value a reply carries.
    #[must_use]
    pub fn refusal(&self) -> Refusal {
        match self {
            Self::NoRound => Refusal::new("no_round", "No round is waiting for a decision", None),
            Self::RequestConflict => Refusal::new(
                "request_conflict",
                "This request ID was already used for another decision",
                None,
            ),
            Self::NotOffered => {
                Refusal::new("not_offered", "That decision is not on offer now", None)
            }
            Self::StaleRevision { current } => Refusal::new(
                "stale_revision",
                format!("The offers moved on; decide at revision {current}"),
                Some(i64::from(*current)),
            ),
            Self::Unfunded(reason) => Refusal::new("insufficient_balance", reason.clone(), None),
            Self::Economy(refusal) => refusal.clone(),
            Self::RecoveryRequired => Refusal::new(
                "recovery_required",
                "This round needs recovery before it takes another decision",
                None,
            ),
            Self::StaleRound => {
                Refusal::new("stale_round", "That decision was for an earlier hand", None)
            }
        }
    }
}

/// A round waiting for a decision, as `decide` is checked against it: its intent, its
/// offers and its public decision revision (the number of decisions it has taken).
#[derive(Clone, Copy, Debug)]
pub struct Deciding<'a> {
    pub intent: u64,
    pub offers: &'a [Offer],
    pub revision: u32,
    /// The table failed after the owner acknowledged a decision: the round takes no more
    /// until it is recovered.
    pub halted: bool,
}

/// What an admitted `decide` does next.
#[derive(Debug, PartialEq, Eq)]
pub enum Admission<'a, R> {
    /// The request was answered before: answer it the same way, emit nothing, change
    /// nothing.
    Replay(&'a R),
    /// Apply this offer: the money authority's call, then the table.
    Apply(&'a Offer),
}

/// The session's record of every decision request it answered (scope: the identity's
/// table session), with the round it named (`None`: answered while no round was deciding)
/// and its canonical answer `R`. It is written in the same serialised command as the
/// economic append, so a request has one answer.
#[derive(Clone, Debug)]
pub struct DecisionRecord<R> {
    answered: BTreeMap<RequestId, (Option<u64>, DecideArgs, R)>,
}

impl<R> Default for DecisionRecord<R> {
    fn default() -> Self {
        Self {
            answered: BTreeMap::new(),
        }
    }
}

impl<R> DecisionRecord<R> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many requests have been answered.
    #[must_use]
    pub fn len(&self) -> usize {
        self.answered.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.answered.is_empty()
    }

    /// Checks `args` against the record and the round `deciding`, in the refusal order.
    ///
    /// # Errors
    /// `request_conflict`, `no_round`, `recovery_required`, `stale_round`, `not_offered`,
    /// `stale_revision` or `insufficient_balance`, in that order.
    pub fn admit<'a>(
        &'a self,
        args: &DecideArgs,
        deciding: Option<Deciding<'a>>,
    ) -> Result<Admission<'a, R>, DecideRefusal> {
        if let Some((intent, seen, reply)) = self.answered.get(&args.request) {
            let same_round = deciding.is_none_or(|round| Some(round.intent) == *intent);
            return if seen == args && same_round {
                Ok(Admission::Replay(reply))
            } else {
                Err(DecideRefusal::RequestConflict)
            };
        }
        let round = deciding.ok_or(DecideRefusal::NoRound)?;
        if round.halted {
            return Err(DecideRefusal::RecoveryRequired);
        }
        // Targets and revisions restart every round: only the intent tells a request held
        // over from an earlier round from one made in this one (BJ-25 #1).
        if args.intent != round.intent {
            return Err(DecideRefusal::StaleRound);
        }
        let offer = round
            .offers
            .iter()
            .find(|offer| offer.action == args.action && offer.target == args.target)
            .ok_or(DecideRefusal::NotOffered)?;
        if args.revision != round.revision {
            return Err(DecideRefusal::StaleRevision {
                current: round.revision,
            });
        }
        if let Some(reason) = &offer.unavailable {
            return Err(DecideRefusal::Unfunded(reason.clone()));
        }
        Ok(Admission::Apply(offer))
    }

    /// Records the answer to `args` in round `intent`.
    pub fn record(&mut self, intent: u64, args: DecideArgs, reply: R) {
        self.answered
            .insert(args.request.clone(), (Some(intent), args, reply));
    }

    /// Records the answer to `args` given while no round was deciding (`no_round`): sent
    /// again it replays that answer, and once a round deals it is `request_conflict`, so a
    /// request refused before a deal never becomes a decision in it (Codex review of
    /// 0f3d57ca #3).
    pub fn record_outside_round(&mut self, args: DecideArgs, reply: R) {
        self.answered
            .insert(args.request.clone(), (None, args, reply));
    }
}

/// The `stake_added` of a decision on book `book_id` in round `intent`: the book's added
/// principal after the acknowledged native decision less before it, of `kind`; `None` when
/// the decision moved no principal (hit, stand, no insurance).
///
/// # Errors
/// The principal fell: the transition is not a decision's, and the round needs recovery.
pub fn stake_added(
    intent: u64,
    book_id: &str,
    before: i64,
    after: i64,
    kind: &str,
) -> Result<Option<crate::protocol::EventBody>, DecideRefusal> {
    match after - before {
        0 => Ok(None),
        amount if amount > 0 => Ok(Some(crate::protocol::EventBody::StakeAdded {
            intent,
            book_id: book_id.into(),
            amount,
            kind: kind.into(),
        })),
        _ => Err(DecideRefusal::RecoveryRequired),
    }
}

/// The [`Step::StakeAdded`] of a decision: the book's added principal after the
/// acknowledged native decision less before it, of `kind`; `None` when the decision moved no
/// principal (hit, stand, no insurance). The core stamps the round's intent and book.
///
/// # Errors
/// The principal fell: the transition is not a decision's, and the round needs recovery.
pub fn added_stake(before: i64, after: i64, kind: &str) -> Result<Option<Step>, DecideRefusal> {
    match after - before {
        0 => Ok(None),
        amount if amount > 0 => Ok(Some(Step::StakeAdded {
            amount,
            kind: kind.into(),
        })),
        _ => Err(DecideRefusal::RecoveryRequired),
    }
}
