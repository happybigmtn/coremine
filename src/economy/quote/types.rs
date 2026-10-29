//! Quote request and frozen quote terms (ECONOMY §3.1 "Quote and acceptance").
use crate::economy::{
    hash::Digest,
    quote::{shoe::ShoeState, QuoteError},
    ratio::Ratio,
    units::{CarryMultiplier, Cents, ModelId},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::fmt;

/// The eleven games, named as in `research/economics/wager-ledger.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GameId {
    Craps,
    Baccarat,
    AmericanRoulette,
    XxxtremeLightningRoulette,
    Blackjack,
    LightningBaccarat,
    GoldenWealthBaccarat,
    LightningBlackjack,
    DragonTiger,
    DreamCatcher,
    MegaBall,
}

impl GameId {
    pub const ALL: [Self; 11] = [
        Self::Craps,
        Self::Baccarat,
        Self::AmericanRoulette,
        Self::XxxtremeLightningRoulette,
        Self::Blackjack,
        Self::LightningBaccarat,
        Self::GoldenWealthBaccarat,
        Self::LightningBlackjack,
        Self::DragonTiger,
        Self::DreamCatcher,
        Self::MegaBall,
    ];

    #[must_use]
    pub fn ledger_name(self) -> &'static str {
        match self {
            Self::Craps => "craps",
            Self::Baccarat => "baccarat",
            Self::AmericanRoulette => "american-roulette",
            Self::XxxtremeLightningRoulette => "xxxtreme-lightning-roulette",
            Self::Blackjack => "blackjack",
            Self::LightningBaccarat => "lightning-baccarat",
            Self::GoldenWealthBaccarat => "golden-wealth-baccarat",
            Self::LightningBlackjack => "lightning-blackjack",
            Self::DragonTiger => "dragon-tiger",
            Self::DreamCatcher => "dream-catcher",
            Self::MegaBall => "mega-ball",
        }
    }

    #[must_use]
    pub fn from_ledger_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|game| game.ledger_name() == name)
    }
}

/// A table is a game, aggregated over every identity (D53).
pub type TableId = GameId;

impl fmt::Display for GameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.ledger_name())
    }
}

/// One component of a wager instance: a number, or American `00`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Atom {
    Number(u16),
    DoubleZero,
}

/// A wager instance in the ledger's notation: `null`, `17`, `"00"`, or `[0, "00"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    None,
    One(Atom),
    Pair(Atom, Atom),
}

impl Target {
    #[must_use]
    pub const fn number(n: u16) -> Self {
        Self::One(Atom::Number(n))
    }

    #[must_use]
    pub fn single_number(self) -> Option<u16> {
        match self {
            Self::One(Atom::Number(n)) => Some(n),
            _ => None,
        }
    }

    /// Converts a ledger instance. Objects (Mega Ball's purchase description) map to `None`.
    pub fn from_ledger(value: &Value) -> Option<Self> {
        fn atom(value: &Value) -> Option<Atom> {
            match value {
                Value::String(s) if s == "00" => Some(Atom::DoubleZero),
                Value::Number(n) => n
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .map(Atom::Number),
                _ => None,
            }
        }
        match value {
            Value::Null | Value::Object(_) => Some(Self::None),
            Value::Array(items) => match items.as_slice() {
                [a, b] => Some(Self::Pair(atom(a)?, atom(b)?)),
                _ => None,
            },
            other => atom(other).map(Self::One),
        }
    }

    fn to_value(self) -> Value {
        fn atom(atom: Atom) -> Value {
            match atom {
                Atom::Number(n) => Value::from(n),
                Atom::DoubleZero => Value::from("00"),
            }
        }
        match self {
            Self::None => Value::Null,
            Self::One(a) => atom(a),
            Self::Pair(a, b) => Value::Array(vec![atom(a), atom(b)]),
        }
    }
}

impl Serialize for Target {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_value().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Target {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::from_ledger(&value)
            .ok_or_else(|| serde::de::Error::custom(format!("{value} is not a wager instance")))
    }
}

/// One leg of a book: a ledger family, its instance and the stake on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leg {
    pub family: String,
    pub target: Target,
    pub stake: Cents,
}

impl Leg {
    pub fn new(family: impl Into<String>, target: Target, stake: Cents) -> Self {
        Self {
            family: family.into(),
            target,
            stake,
        }
    }
}

/// A Lightning Blackjack carry (ECONOMY §14): the multiplier a winning round earned and its
/// limit L, the fee of that round. The carry a round redeems is frozen into its quote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Carry {
    pub multiplier: CarryMultiplier,
    pub limit: Cents,
}

impl Carry {
    /// No carry: multiplier 1, limit 0.
    pub const NONE: Self = Self {
        multiplier: CarryMultiplier(1),
        limit: Cents::ZERO,
    };

    /// Whether this is a carry a round can redeem (multiplier above 1 on a positive limit).
    #[must_use]
    pub fn is_held(self) -> bool {
        self.multiplier.0 > 1 && self.limit.0 > 0
    }
}

/// The public game state a quote is conditioned on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TableState {
    /// Wheel, dice-free and ball games: every draw has the same law.
    Stateless,
    /// Craps: `point` is the table point (`None` on a come-out roll).
    Craps { point: Option<u8> },
    /// A shoe game with the remaining composition.
    Shoe { shoe: ShoeState },
    /// Baccarat: remaining shoe and commission mode.
    Baccarat {
        shoe: ShoeState,
        no_commission: bool,
    },
    /// Lightning Blackjack: every round is dealt from a fresh 8-deck shoe, so the state is the
    /// carry the round redeems (`Carry::NONE` without one).
    LightningCarry { carry: Carry },
}

/// A request to price one book.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteRequest {
    pub game: GameId,
    pub legs: Vec<Leg>,
    pub table: TableState,
}

/// Law rows that exist only on a no-commission Baccarat table: the mode a sealed quote
/// was priced in. Other legs price the same in either mode.
const NO_COMMISSION_LAWS: [&str; 2] = ["baccarat.banker_no_commission", "baccarat.super_six"];

impl QuoteRequest {
    /// Rebuilds the request a sealed quote answered, from its terms alone (D64): the legs,
    /// and the table state from the information state (with the Baccarat commission mode
    /// read from the law rows).
    ///
    /// # Errors
    ///
    /// [`QuoteError::WrongTableState`] for an information state no request produces.
    pub fn from_terms(terms: &QuoteTerms) -> Result<Self, QuoteError> {
        let table = match (&terms.information, terms.game) {
            (Information::Public, _) => TableState::Stateless,
            (Information::CrapsPoint { point }, _) => TableState::Craps { point: *point },
            (Information::RemainingShoe { shoe }, GameId::Baccarat) => TableState::Baccarat {
                shoe: *shoe,
                no_commission: terms
                    .legs
                    .iter()
                    .any(|leg| NO_COMMISSION_LAWS.contains(&leg.law.as_str())),
            },
            (Information::RemainingShoe { shoe }, _) => TableState::Shoe { shoe: *shoe },
            (
                Information::LightningCarry { carry },
                GameId::Craps
                | GameId::Baccarat
                | GameId::AmericanRoulette
                | GameId::XxxtremeLightningRoulette
                | GameId::Blackjack
                | GameId::LightningBaccarat
                | GameId::GoldenWealthBaccarat
                | GameId::LightningBlackjack
                | GameId::DragonTiger
                | GameId::DreamCatcher
                | GameId::MegaBall,
            ) => TableState::LightningCarry { carry: *carry },
            (Information::FreshShoe, game) => {
                return Err(QuoteError::WrongTableState {
                    game,
                    expected: "remaining-shoe",
                })
            }
        };
        let legs = terms
            .legs
            .iter()
            .map(|leg| Leg::new(leg.family.clone(), leg.target, leg.stake))
            .collect();
        Ok(Self {
            game: terms.game,
            legs,
            table,
        })
    }
}

/// Why a wager earns no EDGE while being offered for value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoEdgeReason {
    /// The whole book's signed C is zero or negative.
    NonPositiveCost,
    /// A Craps odds leg priced at C ≤ 0 (exact true odds, or no cent truncation).
    OddsWithoutCost,
    /// Dream Catcher: the cap basis is provisional (ECONOMY §14).
    CapBasisOpen,
    /// A leg could not be priced exactly.
    Unpriced(UnpricedReason),
}

/// Why a wager is not offered for value on mainnet (ECONOMY §3.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotOfferedReason {
    /// Shoe side bets leak cash to counters whether or not EDGE is issued.
    ShoeSideBet,
    /// Lightning Blackjack: testnet only until the carry chain in the simulator requalifies
    /// it (ECONOMY §14; ticket 35).
    LightningBlackjackCarry,
    /// Blackjack main: its law is a Monte Carlo policy estimate until the decision-policy
    /// solver qualifies (ECONOMY §3.11, §14; D25).
    DecisionPolicyUnqualified,
}

/// Why no exact C exists for a leg in this state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnpricedReason {
    /// The law is a floating-point policy estimate.
    PolicyEstimate,
    /// Only the fresh-shoe law exists for this wager; the shoe is not fresh.
    RemainingShoeLawOpen,
    /// The round cap can bind for this book and the capped joint law is not modelled.
    RoundCapMayBind,
    /// The capped law for this stake is not tabulated.
    CapLawNotTabulated,
    /// The contract cannot be accepted fresh in this table state (e.g. a Pass after the point).
    ContractStateNotPriced,
    /// Too few cards remain to deal a round.
    ShoeTooSmall,
}

/// Book eligibility under the policy's profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "reason", rename_all = "snake_case")]
pub enum Eligibility {
    /// Earns κ·C at finalization, win or lose.
    Earns,
    /// Playable for value, earns zero units; the signed raw C is still recorded.
    NoEdge(NoEdgeReason),
    /// Testnet profile: playable with valueless mined COREMINE, earns nothing.
    TestnetOnly(NotOfferedReason),
    /// Mainnet profile: refused under A8.
    NotOfferedForValue(NotOfferedReason),
}

/// Exact C of the book, or the reason it has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Pricing {
    Exact { cost: Ratio },
    Unpriced { reason: UnpricedReason },
}

impl Pricing {
    #[must_use]
    pub fn cost(self) -> Option<Ratio> {
        match self {
            Self::Exact { cost } => Some(cost),
            Self::Unpriced { .. } => None,
        }
    }
}

/// The contract horizon and terminal treatment of a leg.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Horizon {
    /// Resolved by one draw.
    SingleDraw,
    /// Locked until absorption (Craps line contracts and odds); never re-priced.
    ResolvedLife,
    /// Removable Craps bet: at most `rolls` eligible rolls, then taken down at par. EDGE-1
    /// sets one roll, which spans the same single draw as a proposition.
    RollWindow { rolls: u8 },
    /// Lightning Blackjack: a carry crosses rounds.
    CarryAcrossRounds,
}

/// Decision policy the quote assumes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionPolicy {
    NoDecisions,
    /// Blackjack main under a Monte Carlo basic-strategy estimate (not qualified).
    BlackjackBasicStrategyEstimate,
    /// Lightning Blackjack under the multiplier-aware optimal hint.
    LightningBlackjackHint,
}

/// The information state a quote was priced on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Information {
    /// Every draw has the same law.
    Public,
    /// Fresh-shoe benchmark law; valid only while the shoe is fresh.
    FreshShoe,
    /// Conditional on this remaining-shoe composition.
    RemainingShoe { shoe: ShoeState },
    /// Craps table point at acceptance.
    CrapsPoint { point: Option<u8> },
    /// Lightning Blackjack: a fresh 8-deck shoe and the carry the round redeems.
    LightningCarry { carry: Carry },
}

/// Per-round cap the payout applies inside each outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoundCap {
    Profit { cents: Cents },
    Return { cents: Cents },
}

/// Payout, rounding and cap policy bound by the quote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayoutPolicy {
    /// Each leg's gross is floored to cents separately (`⌊stake × gross per unit⌋`).
    pub floor_cents_per_leg: bool,
    pub round_cap: Option<RoundCap>,
}

/// Whether `max_profit` is the joint maximum or the sum of leg maxima (an upper bound).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaxProfitBasis {
    Joint,
    LegSum,
}

/// One point of a player-net law.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LawPoint {
    pub probability: Ratio,
    pub net: Cents,
}

/// The exact per-draw law of the player's net over the book, aggregated by net.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawLaw {
    pub points: Vec<LawPoint>,
}

/// Why per-draw moments are not available.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentsGap {
    /// Legs of this family share a draw whose joint law is not modelled here; admission uses
    /// the two-point bound on {−M, g⁺} with mean C (ECONOMY §3.4).
    JointLawNotModelled,
    /// A Mega Ball book with no certified bound: several cards whose shared round cap can
    /// bind (no exact capped joint law exists), or a single capped card; admission refuses
    /// it at A6 (D71, ticket 24). Several cards the cap cannot bind are
    /// `JointLawNotModelled`.
    MultiCardBoundOpen,
    /// The book is unpriced.
    Unpriced,
    /// The law, its mean or its second moment overflows exact `i128` arithmetic.
    Overflow,
}

/// Per-draw law and moments for admission A5/A6 (ECONOMY §3.4). The house gain is −net, so
/// its mean is C; A6 evaluates `log E[exp(−r·G)]` from `law` at the live `r`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Moments {
    Exact {
        law: DrawLaw,
        mean_house_gain: Ratio,
        variance: Variance,
    },
    Unavailable {
        reason: MomentsGap,
    },
}

/// Variance of the house gain on the draw, in cents².
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Variance {
    Exact(Ratio),
    /// `E[net²] − m²` with `m` the mean truncated toward zero to whole cents, used when `μ²`
    /// leaves `i128` (e.g. a single Mega Ball card). It is never below the true variance and
    /// exceeds it by less than `2|μ| + 1`, so A5 admits on it (D88).
    UpperBound(Ratio),
}

impl Variance {
    /// The value A5 compares: the exact variance or its upper bound.
    #[must_use]
    pub const fn value(self) -> Ratio {
        match self {
            Self::Exact(value) | Self::UpperBound(value) => value,
        }
    }
}

/// Per-leg frozen terms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegTerms {
    pub family: String,
    pub target: Target,
    /// The law row (or tabulated model value) that prices this leg.
    pub law: String,
    pub stake: Cents,
    pub fee: Cents,
    pub cost: Option<Ratio>,
    pub max_profit: Cents,
    pub horizon: Horizon,
}

/// Every term a quote freezes; the quote ID is the digest of this value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteTerms {
    pub game: GameId,
    pub legs: Vec<LegTerms>,
    pub stake: Cents,
    /// The most contingent stake (split, double, insurance) the price covers; zero for
    /// every family without contingent stakes.
    pub max_contingent_stake: Cents,
    pub fees: Cents,
    /// The life of a boost earned by this Lightning Blackjack round, in daily closes.
    /// Absent for games without a carry contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carry_life_epochs: Option<u32>,
    pub pricing: Pricing,
    /// C / stake.
    pub rate_stake: Option<Ratio>,
    /// C / (stake + mandatory fees).
    pub rate_all_in: Option<Ratio>,
    pub max_profit: Cents,
    pub max_profit_basis: MaxProfitBasis,
    pub draw_law_id: String,
    pub model_id: ModelId,
    /// Digest of every law row and model value used: a changed weight changes it.
    pub law_hash: Digest,
    pub decision_policy: DecisionPolicy,
    pub policy_hash: Digest,
    pub information: Information,
    pub payout_policy: PayoutPolicy,
    pub eligibility: Eligibility,
    /// κ·C when the book earns, else zero.
    pub credit: Ratio,
    pub moments: Moments,
}

/// A frozen quote: its identity and terms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub id: Digest,
    pub terms: QuoteTerms,
}

impl QuoteTerms {
    /// The carry a Lightning Blackjack round redeems (`Carry::NONE` without one); `None` for
    /// every other game.
    #[must_use]
    pub fn redeemed_carry(&self) -> Option<Carry> {
        match self.game {
            GameId::LightningBlackjack => match &self.information {
                Information::LightningCarry { carry } => Some(*carry),
                Information::Public
                | Information::FreshShoe
                | Information::RemainingShoe { .. }
                | Information::CrapsPoint { .. } => None,
            },
            GameId::Craps
            | GameId::Baccarat
            | GameId::AmericanRoulette
            | GameId::XxxtremeLightningRoulette
            | GameId::Blackjack
            | GameId::LightningBaccarat
            | GameId::GoldenWealthBaccarat
            | GameId::DragonTiger
            | GameId::DreamCatcher
            | GameId::MegaBall => None,
        }
    }
}

impl Quote {
    /// Seals terms with their digest.
    ///
    /// # Errors
    ///
    /// Fails if the terms cannot be encoded as canonical JSON.
    pub fn seal(terms: QuoteTerms) -> Result<Self, serde_json::Error> {
        Ok(Self {
            id: Digest::of_json(&terms)?,
            terms,
        })
    }

    /// True when the ID is the digest of the terms.
    #[must_use]
    pub fn is_sealed(&self) -> bool {
        Digest::of_json(&self.terms).is_ok_and(|digest| digest == self.id)
    }

    /// Exact C, if priced.
    #[must_use]
    pub fn cost(&self) -> Option<Ratio> {
        self.terms.pricing.cost()
    }
}
