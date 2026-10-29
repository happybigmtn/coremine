//! The house view (ADR 0018): one projection of the house's band, buffer, capacity K, admission
//! limits, custody and the treasury's two runways, read by the Table Server, MCP's `dashboard` and the indexer. It has
//! two adapters: [`HouseView::from_economy`] over the local ledger's state (here) and one over
//! edge-core's decoded chain accounts (CM-29). Amounts are atomic units of the ledger's
//! currency (cents of the local unit); model money (the buffer B, B* and the target T) is
//! wider and kept as `u128`. Custody is kept in its buckets, never one gross total.
mod economy;

use serde::{Deserialize, Serialize};

pub use economy::HouseViewError;

/// The house status band of ECONOMY §10, first match wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Band {
    Stalled,
    Queued,
    Underwater,
    Rebuilding,
    BuildingBuffer,
    Healthy,
}

impl Band {
    /// The band as the terminal's quote inspector writes it.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Stalled => "Stalled",
            Self::Queued => "Queued",
            Self::Underwater => "Underwater",
            Self::Rebuilding => "Rebuilding",
            Self::BuildingBuffer => "Building buffer",
            Self::Healthy => "Healthy",
        }
    }
}

/// The house at one point of its history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HouseView {
    /// The position the figures reconcile to: the journal sequence of the last event on the
    /// local ledger (0 before any), the slot on chain.
    pub as_of: u64,
    pub band: Band,
    pub buffer: Buffer,
    pub capacity: Capacity,
    pub limits: Limits,
    pub custody: Custody,
    pub treasury: Treasury,
    pub policy: PolicyFigures,
}

/// The treasury's two runways (ECONOMY §3.12 "Two currencies", §10): each funded and measured
/// in its own currency, never converted, never added together, and no price behind either.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Treasury {
    pub coremine: CoremineRunway,
    pub sol: SolRunway,
}

/// The COREMINE runway, in atomic units of the ledger's currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoremineRunway {
    /// Treasury COREMINE.
    pub balance: i64,
    /// The reserve kept before any lending or sweep: 540 days of max(trailing, forecast).
    pub runway: i64,
    /// Whole days the balance lasts at max(trailing daily cost, forecast).
    pub runway_days: i64,
    /// COREMINE costs over the trailing 30 days, whoever paid them.
    pub trailing_cost: i64,
}

/// The SOL runway, in lamports.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SolRunway {
    /// Treasury SOL.
    pub balance_lamports: i64,
    /// SOL costs over the trailing 30 days, whoever paid them.
    pub trailing_cost_lamports: i64,
    /// 540 days of the trailing SOL cost.
    pub runway_lamports: i64,
    /// Whole days the SOL balance lasts at the trailing SOL cost; `None` with no SOL cost.
    pub runway_days: Option<i64>,
}

/// The buffer and the floor (ECONOMY §3.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Buffer {
    /// B.
    pub buffer: u128,
    /// B*, the buffer the last hour end's risk called for.
    pub star: u128,
    /// T = max(K0, B).
    pub target: u128,
    /// B* when it is below B: the announced decrease.
    pub pending_decrease: Option<u128>,
    /// K0, the donated floor.
    pub donated_floor: i64,
    /// A, the achieved buffer.
    pub achieved: i64,
    /// R, retained capital.
    pub retained: i64,
    /// The floor A + R.
    pub floor: i64,
    pub funded_floor: i64,
    /// E = house cash − queue debt.
    pub equity: i64,
}

/// Capacity (ECONOMY §3.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capacity {
    /// K = max(`K_min`, E + 3·`μ̂_slow`), live.
    pub k: i64,
    pub k_min: i64,
    /// K when the open hour started, A2's base.
    pub hour_start: i64,
    /// `F_anc`, the certificate's anchor.
    pub anchor: i64,
}

/// The size rules' rooms (ECONOMY §3.4 A1–A4). A room may be negative after K falls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// A1: the most one book's max profit may be, ⌊K/50⌋.
    pub book_max_profit: i64,
    /// A4: all open max profit, and the room under K.
    pub house_open: i64,
    pub house_room: i64,
    /// A2 and A3 per table, in the ledger's game order.
    pub tables: Vec<TableLimits>,
}

/// One table's rooms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableLimits {
    /// The game's ledger name, such as `american-roulette`.
    pub game: String,
    /// A2: max profit accepted at the table in the open hour, and the room under
    /// ⌊K at the hour's start / 10⌋.
    pub hour_accepted: i64,
    pub hour_room: i64,
    /// A3: the table's open max profit (and reserves), and the room under ⌊K/10⌋.
    pub open: i64,
    pub open_room: i64,
}

/// Custody buckets, claims on them and the backstops' rooms (ECONOMY §2, §3.6, §10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Custody {
    pub external_in: i64,
    pub external_out: i64,
    /// Every participant's available balance.
    pub participants_available: i64,
    /// Every participant's stake and fees in open books.
    pub participants_locked: i64,
    pub house_cash: i64,
    pub treasury: i64,
    pub queue_fund: i64,
    /// Distribution credits, the holder carry and the holder dust.
    pub holder_pool: i64,
    /// Queue tranche payments not yet pulled by their claimants.
    pub queue_paid_unclaimed: i64,
    /// Owed to queued winners: a claim on house cash, not custody.
    pub queue_debt: i64,
    /// Outstanding advances by lender (claims recorded beside the cash they brought).
    pub advances: Advances,
    /// Outstanding recap-note principal.
    pub notes_outstanding: i64,
    pub treasury_spare: i64,
    pub note_room: i64,
    pub standby_room: i64,
}

/// Outstanding interest-free advances (ECONOMY §3.6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advances {
    pub fund: i64,
    pub treasury: i64,
    pub standby: i64,
    pub operator_queue: i64,
}

/// The policy figures the quote line discloses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyFigures {
    /// κ, EDGE credited per unit of C.
    pub kappa: u8,
    /// The posted boost multiplier m in hundredths (100 is 1.00).
    pub multiplier_hundredths: u16,
}
