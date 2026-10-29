//! Typed economic events and their envelope (ECONOMY §11).
use crate::economy::wide::{ModelMoney, Variance};
use crate::economy::{
    clock::UnixTime,
    hash::Digest,
    quote::types::{Carry, Quote, TableId},
    ratio::Ratio,
    units::{
        AccountId, BookId, Cents, DrawKey, Epoch, EventId, Lamports, ModelId, Multiplier, NoteId,
        RunId, Scaled, Seq, SubCents, Tranche,
    },
};
use serde::{Deserialize, Serialize};

/// Admission rules A1–A8 (ECONOMY §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AdmissionRule {
    A1,
    A2,
    A3,
    A4,
    A5,
    A6,
    A7,
    A8,
}

/// How much room a rule had left, in the rule's own unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "unit", content = "value", rename_all = "snake_case")]
pub enum Margin {
    /// A1–A4: cents of max profit below the limit.
    Cents(Cents),
    /// A5: `⌊c·K·mean⌋ − Var`, cents² at scale 10¹⁸; A6: `−Σ log E[exp(−r·G_f)]` rounded
    /// up, at scale 10¹⁸.
    Scaled(Scaled),
}

/// Room left under one admission rule when the book was accepted (ECONOMY §11 "binding-rule
/// margins").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleMargin {
    pub rule: AdmissionRule,
    pub margin: Margin,
}

/// The Bounded Run a book belongs to, and its round index (ECONOMY §3.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRef {
    pub run: RunId,
    pub index: u32,
}

/// A Lightning Blackjack carry booked as a contract at its fee round (ECONOMY §14): until the
/// account's next Main redeems it, or the close of `forfeit_at` forfeits it, its payable
/// h(m)·L is held back from X and its exposure 2·m·L counts in A3 and A4. `book` is the fee
/// round that earned it; L is that round's fee.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryBooked {
    pub book: BookId,
    pub account: AccountId,
    pub carry: Carry,
    /// ⌈h(m)·L⌉, from the carry model.
    pub payable: Cents,
    /// 2·m·L.
    pub exposure: Cents,
    /// The last epoch of the carry's life: the close of this epoch forfeits it.
    pub forfeit_at: Epoch,
}

/// An unredeemed carry forfeited at the close of its last epoch: its payable is released once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryForfeited {
    pub book: BookId,
    pub account: AccountId,
    pub payable: Cents,
}

/// Funded acceptance: freezes the quote, m and the acceptance epoch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accepted {
    /// The commitment ID.
    pub book: BookId,
    pub account: AccountId,
    /// The game the book is played at (D53).
    pub table: TableId,
    /// The Bounded Run of this book; `None` for a book placed on its own.
    pub run: Option<RunRef>,
    pub quote: Quote,
    pub multiplier: Multiplier,
    pub epoch: Epoch,
    pub draw_key: DrawKey,
    pub margins: Vec<RuleMargin>,
    /// Immutable local native demonstration inputs; absent on legacy opaque books.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_plan: Option<crate::economy::run_draw::DrawPlan>,
    /// Stateful local Dragon chance; absent on all legacy records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dragon_continuation: Option<crate::economy::dragon_continuation::DragonContinuation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baccarat_continuation: Option<crate::economy::baccarat_continuation::BaccaratContinuation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boosted_continuation: Option<crate::economy::boosted_continuation::BoostedContinuation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blackjack_continuation:
        Option<crate::economy::blackjack_continuation::BlackjackContinuation>,
}

/// Why a book was refused: the one list of ECONOMY §11 "Refusal reasons" (D55), shared by
/// every surface. The last three occur on chain only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalReason {
    #[serde(rename = "A1")]
    A1,
    #[serde(rename = "A2")]
    A2,
    #[serde(rename = "A3")]
    A3,
    #[serde(rename = "A4")]
    A4,
    #[serde(rename = "A5")]
    A5,
    #[serde(rename = "A6")]
    A6,
    #[serde(rename = "A7")]
    A7,
    #[serde(rename = "A8")]
    A8,
    StaleQuote,
    QuoteOverflow,
    InvalidBook,
    BelowMinimumStake,
    InsufficientBalance,
    AdmissionHalted,
    EntropyUnavailable,
    FundingShortage,
    CloseOverdue,
}

impl RefusalReason {
    /// Whether the reason is numeric, so that the event carries the live limit: an
    /// admission rule's limit, the minimum stake or the available balance.
    #[must_use]
    pub fn is_numeric(self) -> bool {
        match self {
            Self::A1
            | Self::A2
            | Self::A3
            | Self::A4
            | Self::A5
            | Self::A6
            | Self::A7
            | Self::A8
            | Self::BelowMinimumStake
            | Self::InsufficientBalance => true,
            Self::StaleQuote
            | Self::QuoteOverflow
            | Self::InvalidBook
            | Self::AdmissionHalted
            | Self::EntropyUnavailable
            | Self::FundingShortage
            | Self::CloseOverdue => false,
        }
    }
}

/// A whole book refused before the outcome exists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    pub account: AccountId,
    pub model_id: ModelId,
    pub reason: RefusalReason,
    /// The live limit, present exactly when the reason is numeric.
    pub live_limit: Option<Cents>,
}

/// One real public live decision, including its contingent debit in the same append.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlackjackDecision {
    pub book: BookId,
    pub revision: u32,
    pub action: crate::blackjack::rules::Decision,
}

/// What a contingent stake pays for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StakeKind {
    Split,
    Double,
    Insurance,
}

/// A contingent stake the quote priced, moved from available CHIPS into the book's locked
/// principal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StakeAdded {
    pub book: BookId,
    pub amount: Cents,
    pub kind: StakeKind,
}

/// A Craps contract's state between rolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrapsState {
    pub point: Option<u8>,
    pub working: bool,
}

/// A multi-draw contract moved on without a cash effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractAdvanced {
    pub book: BookId,
    pub state: CrapsState,
}

/// The drawn outcome of a book: gross return, split into paid now and queued. A Blackjack
/// Cash Out is a `Settled` with its cash-out gross.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub book: BookId,
    pub gross: Cents,
    pub paid_now: Cents,
    pub queued: Cents,
    /// The settlement window of the draw (the queue tranche).
    pub tranche: Tranche,
    /// The earned right is durable with the draw, before finalization can be interrupted.
    /// Omission preserves the encoding and hashes of settlements without a carry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earned_carry: Option<CarryBooked>,
}

/// Authenticated finalization: issues κ·C once. The ledger derives any boost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finalized {
    pub book: BookId,
    /// The finalization epoch: the open epoch.
    pub epoch: Epoch,
    /// κ·C frozen at acceptance (zero for a book that earns nothing).
    pub units: Ratio,
}

/// A pre-chance void: refunds principal and refundable fees, issues nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voided {
    pub book: BookId,
    /// The void epoch: the open epoch.
    pub epoch: Epoch,
    /// κ·C issued by the void: always zero.
    pub units: Ratio,
    pub refund: Cents,
}

/// Where deposited COREMINE came from or withdrawn COREMINE go. Every source is an
/// external inflow or outflow of custody, never game income (ECONOMY §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferSource {
    External,
    /// COREMINE that reached the wallet by mining or by transfer: a mined deposit.
    Mined,
    /// EDGE-1 only: the retired faucet grant. Kept so EDGE-1 logs replay with their payload
    /// hashes unchanged; the owner refuses it, and only the T41 reference reproduction
    /// (`src/bin/t41-reference.rs`) still writes it.
    Faucet,
    Genesis,
}

/// CHIPS entering or leaving an account's available balance from outside custody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    pub account: AccountId,
    pub amount: Cents,
    pub source: TransferSource,
}

/// Whose money paid a queue tranche. A non-income source's cash reached house cash
/// through the capital event that lent or donated it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FundingSource {
    Income,
    Fund,
    Treasury,
    Note,
    Standby,
    Operator,
    Donation,
}

/// House cash paid into a tranche's paid-but-unpulled credits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuePaid {
    pub tranche: Tranche,
    pub amount: Cents,
    pub source: FundingSource,
}

/// Capital movement kinds (ECONOMY §3.6, §3.8, §3.12, §3.13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CapitalKind {
    GenesisFloor,
    Donation,
    FundPrefund,
    FundRefill,
    FundLend,
    FundRepay,
    TreasuryPrefund,
    TreasuryAdvance,
    TreasuryRepay,
    NoteDeposit { note: NoteId },
    NoteRepay { note: NoteId },
    StandbyLend,
    StandbyRepay,
    OperatorQueueAdvance,
    OperatorQueueRepay,
    OperatorCostSubsidy,
}

/// A capital or transfer movement, never game income.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapitalEvent {
    #[serde(flatten)]
    pub kind: CapitalKind,
    pub amount: Cents,
    pub counterparty: AccountId,
}

/// A recap-note coupon issued in EDGE (ECONOMY §3.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CouponIssued {
    pub note: NoteId,
    pub lender: AccountId,
    pub units: Ratio,
}

/// Why admission stopped (ECONOMY §3.13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HaltReason {
    Security,
    StopAdmission,
    Policy,
}

/// Admission halted or resumed; `until` is the hour a halt ends, if bounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Admission {
    pub reason: HaltReason,
    pub until: Option<Tranche>,
}

/// House status band (ECONOMY §10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HouseBand {
    Stalled,
    Queued,
    Underwater,
    Rebuilding,
    BuildingBuffer,
    Healthy,
}

/// The queue at an hour end: total debt and the oldest tranche still owed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueState {
    pub debt: Cents,
    pub head: Option<Tranche>,
}

/// The hour-end record (ECONOMY §11, step 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HourClosed {
    pub hour: Tranche,
    pub queue: QueueState,
    pub band: HouseBand,
    /// The buffer B.
    pub buffer: ModelMoney,
    pub mu_hat: Scaled,
    pub mu_slow: Scaled,
    pub v_hat: Variance,
}

/// The daily close record (ECONOMY §3.2, §11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpochClosed {
    pub epoch: Epoch,
    pub buffer_target: ModelMoney,
    pub buffer_achieved: Cents,
    pub floor: Cents,
    /// X, the split.
    pub distributable: Cents,
    pub treasury_part: Cents,
    pub holder_part: Cents,
    pub retained: Cents,
    /// Cumulative reward index, scaled by 10^18.
    #[serde(deserialize_with = "crate::economy::units::wide::deserialize")]
    pub index: u128,
    /// `carry_out`: holder pay not committed to the index, in 10⁻¹⁸ cents, paid at the next
    /// close.
    pub carry: SubCents,
    pub underwater: bool,
    pub next_multiplier: Multiplier,
    /// Û₅⁺, the upper bound of the unit value the farmer cap reads; `None` when Û₅ = ∞.
    pub unit_value: Option<Ratio>,
    /// `room_e`, in EDGE atomic units.
    pub budget_room: Ratio,
    /// `f_e`, the boost fraction of the books accepted in this epoch.
    pub pro_rata: Ratio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Currency {
    Chips,
    Sol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Payer {
    Treasury,
    Operator,
}

/// A cost paid outside house cash; `amount` is in the currency's atomic unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostPaid {
    pub component: String,
    pub amount: i64,
    pub currency: Currency,
    pub payer: Payer,
    /// A modelled cost stream (local and testnet), paid to the operator account.
    pub modelled: bool,
}

/// What a claim pulls from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClaimSource {
    Distribution,
    Tranche { tranche: Tranche },
}

/// A pull claim into the account's available CHIPS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    pub account: AccountId,
    pub amount: Cents,
    pub source: ClaimSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swept {
    pub amount: Cents,
}

/// SOL donated to the treasury's SOL runway (ONCHAIN §7: anyone may donate SOL; a donation
/// buys no rights). It is outside COREMINE custody and moves no COREMINE figure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SolDonated {
    pub amount: Lamports,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyActivated {
    pub policy_hash: Digest,
    pub effective_epoch: Epoch,
    /// The genesis instant, on the genesis activation only: it fixes the origin g of every
    /// hour and epoch (ECONOMY §3.10 "Time"), as `genesis_slot` does on chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genesis: Option<UnixTime>,
}

/// Every event the economy journal accepts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EconomicEvent {
    Deposited(Transfer),
    Withdrawn(Transfer),
    Accepted(Box<Accepted>),
    Refused(Refused),
    StakeAdded(StakeAdded),
    BlackjackDecision(BlackjackDecision),
    CrapsStarted(Box<crate::craps::continuation::Intent>),
    CrapsFinished(crate::craps::continuation::Finish),
    ContractAdvanced(ContractAdvanced),
    Settled(Settled),
    Finalized(Finalized),
    Voided(Voided),
    CarryBooked(CarryBooked),
    CarryForfeited(CarryForfeited),
    QueuePaid(QueuePaid),
    CapitalEvent(CapitalEvent),
    CouponIssued(CouponIssued),
    HourClosed(HourClosed),
    EpochClosed(EpochClosed),
    CostPaid(CostPaid),
    Claimed(Claimed),
    Swept(Swept),
    SolDonated(SolDonated),
    PolicyActivated(PolicyActivated),
    PolicyPublished(crate::economy::journal::policy::PolicyPublished),
    AdmissionHalted(Admission),
    AdmissionResumed(Admission),
    FaultReported(crate::economy::journal::halt::FaultReported),
    WindDownAnnounced(crate::economy::journal::winddown::WindDownNotice),
    WindDownStarted(crate::economy::journal::winddown::WindDownStarted),
    WindDownPaid(crate::economy::journal::winddown::WindDownPaid),
    WindDownCompleted(crate::economy::journal::winddown::WindDownCompleted),
}

impl EconomicEvent {
    fn live_book_kind(&self) -> &'static str {
        match self {
            Self::CrapsStarted(_) => "craps_started",
            Self::CrapsFinished(_) => "craps_finished",
            Self::StakeAdded(_) => "stake_added",
            Self::BlackjackDecision(_) => "blackjack_decision",
            Self::ContractAdvanced(_) => "contract_advanced",
            Self::Deposited(_)
            | Self::Withdrawn(_)
            | Self::Accepted(_)
            | Self::Refused(_)
            | Self::Settled(_)
            | Self::Finalized(_)
            | Self::Voided(_)
            | Self::CarryBooked(_)
            | Self::CarryForfeited(_)
            | Self::QueuePaid(_)
            | Self::CapitalEvent(_)
            | Self::CouponIssued(_)
            | Self::HourClosed(_)
            | Self::EpochClosed(_)
            | Self::CostPaid(_)
            | Self::Claimed(_)
            | Self::Swept(_)
            | Self::SolDonated(_)
            | Self::PolicyActivated(_)
            | Self::PolicyPublished(_)
            | Self::AdmissionHalted(_)
            | Self::AdmissionResumed(_)
            | Self::FaultReported(_)
            | Self::WindDownAnnounced(_)
            | Self::WindDownStarted(_)
            | Self::WindDownPaid(_)
            | Self::WindDownCompleted(_) => self.kind(),
        }
    }

    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Deposited(_) => "deposited",
            Self::Withdrawn(_) => "withdrawn",
            Self::Accepted(_) => "accepted",
            Self::Refused(_) => "refused",
            Self::CrapsStarted(_)
            | Self::CrapsFinished(_)
            | Self::StakeAdded(_)
            | Self::ContractAdvanced(_)
            | Self::BlackjackDecision(_) => self.live_book_kind(),
            Self::Settled(_) => "settled",
            Self::Finalized(_) => "finalized",
            Self::Voided(_) => "voided",
            Self::CarryBooked(_) => "carry_booked",
            Self::CarryForfeited(_) => "carry_forfeited",
            Self::QueuePaid(_) => "queue_paid",
            Self::CapitalEvent(_) => "capital_event",
            Self::CouponIssued(_) => "coupon_issued",
            Self::HourClosed(_) => "hour_closed",
            Self::EpochClosed(_) => "epoch_closed",
            Self::CostPaid(_) => "cost_paid",
            Self::Claimed(_) => "claimed",
            Self::Swept(_) => "swept",
            Self::SolDonated(_) => "sol_donated",
            Self::PolicyActivated(_) => "policy_activated",
            Self::PolicyPublished(_) => "policy_published",
            Self::AdmissionHalted(_) => "admission_halted",
            Self::AdmissionResumed(_) => "admission_resumed",
            Self::FaultReported(_) => "fault_reported",
            Self::WindDownAnnounced(_) => "wind_down_announced",
            Self::WindDownStarted(_) => "wind_down_started",
            Self::WindDownPaid(_) => "wind_down_paid",
            Self::WindDownCompleted(_) => "wind_down_completed",
        }
    }
}

/// An event with its journal identity. `predecessor` is the event applied immediately
/// before it (`None` only at sequence 1); `payload_hash` is the SHA-256 of the canonical
/// JSON of `event`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub seq: Seq,
    pub event_id: EventId,
    pub predecessor: Option<EventId>,
    pub payload_hash: Digest,
    pub event: EconomicEvent,
}

impl Envelope {
    /// Wraps `event`, computing its payload hash.
    ///
    /// # Errors
    ///
    /// Fails if the payload cannot be encoded as canonical JSON.
    pub fn new(
        seq: Seq,
        event_id: EventId,
        predecessor: Option<EventId>,
        event: EconomicEvent,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            seq,
            event_id,
            predecessor,
            payload_hash: Digest::of_json(&event)?,
            event,
        })
    }
}

/// Assigns consecutive sequences and predecessors to emitted events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventWriter {
    last: Option<(Seq, EventId)>,
}

impl EventWriter {
    /// A writer continuing after the given head (`None` for an empty journal).
    #[must_use]
    pub fn after(head: Option<(Seq, EventId)>) -> Self {
        Self { last: head }
    }

    /// # Errors
    ///
    /// Fails if the payload cannot be encoded as canonical JSON.
    pub fn emit(
        &mut self,
        event_id: EventId,
        event: EconomicEvent,
    ) -> Result<Envelope, serde_json::Error> {
        let (seq, predecessor) = match &self.last {
            Some((seq, id)) => (seq.next(), Some(id.clone())),
            None => (Seq::FIRST, None),
        };
        let envelope = Envelope::new(seq, event_id.clone(), predecessor, event)?;
        self.last = Some((seq, event_id));
        Ok(envelope)
    }
}
