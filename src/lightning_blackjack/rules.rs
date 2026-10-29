//! Lightning-only fee, qualification and quoted next-round multiplier state.
use crate::blackjack::{
    economy::{winning_category, Boost},
    rules::{Phase, Settlement, Table},
};
use rand::{
    distr::{Distribution, Uniform},
    rngs::StdRng,
    SeedableRng,
};
pub const CHIPS: [i64; 6] = [100, 200, 500, 2500, 10000, 50000];
/// Captured client seats hold Hand1/Hand2 only: one split. Its Lightning bet
/// types have no split-double, so a split hand cannot double.
pub const MAX_HANDS: usize = 2;
/// AUTHORED economic configuration mirrored by
/// `research/economics/models/lightning_blackjack.py` (`lightning_blackjack_v2.json`): a fresh
/// 8-deck shoe every round, not recovered Evolution weights.
pub const MODEL_ID: &str = "lightning-blackjack-carry-v2-reshuffle";
/// Evolution's six known offer sets, indexed by the highest winning category
/// (≤17, 18, 19, 20, 21, blackjack). Each round draws one set after bets lock.
pub const OFFER_SETS: [[u8; 6]; 6] = [
    [2, 2, 3, 4, 5, 6],
    [2, 3, 4, 5, 6, 8],
    [2, 3, 4, 5, 8, 12],
    [2, 4, 5, 6, 10, 15],
    [2, 5, 6, 8, 12, 20],
    [2, 5, 8, 12, 15, 25],
];
/// AUTHORED integer weights of `OFFER_SETS`, sampled without modulo bias.
pub const OFFER_WEIGHTS: [u32; 6] = [395, 256, 182, 105, 47, 15];
const OFFER_TOTAL: u32 = {
    let mut total = 0;
    let mut i = 0;
    while i < OFFER_WEIGHTS.len() {
        total += OFFER_WEIGHTS[i];
        i += 1;
    }
    total
};
const _: () = assert!(OFFER_TOTAL > 0);
/// Terminal-carry rule: an earned boost is redeemed by the next Main, or forfeited at the 7th
/// daily close after the round that earned it (ECONOMY §14).
pub const CARRY_DISCLOSURE: &str = "boost kept for 7 epochs";
/// Maps a uniform ticket in `0..sum(OFFER_WEIGHTS)` to its offer set.
pub fn offer_for_ticket(ticket: u32) -> [u8; 6] {
    let mut remaining = ticket;
    for (set, weight) in OFFER_SETS.iter().zip(OFFER_WEIGHTS) {
        if remaining < weight {
            return *set;
        }
        remaining -= weight;
    }
    OFFER_SETS[OFFER_SETS.len() - 1]
}
#[derive(Clone, Debug)]
pub struct Lightning {
    pub pending_fee: i64,
    pub carried_multiplier: u8,
    pub eligible_limit: i64,
    pub allocated_lightning: i64,
    pub round_fee: i64,
    pub round_lightning: i64,
    pub round_stake: i64,
    pub round_multiplier: u8,
    /// The limit of the carry the frozen round redeems.
    pub round_limit: i64,
    /// The offer set of the frozen round, published to `quotes` once its book is accepted.
    pub round_offer: [u8; 6],
    pub quotes: [u8; 6],
    pub last_fee: i64,
    pub processed_round: usize,
    /// The next round's offer set: drawn once, hidden until that round's book is accepted.
    pending_offer: Option<[u8; 6]>,
    offer_rng: StdRng,
}
impl Lightning {
    pub fn new(seed: u64) -> Self {
        Self {
            pending_fee: 0,
            carried_multiplier: 1,
            eligible_limit: 0,
            allocated_lightning: 0,
            round_fee: 0,
            round_lightning: 0,
            round_stake: 0,
            round_multiplier: 1,
            round_limit: 0,
            round_offer: OFFER_SETS[3],
            quotes: OFFER_SETS[3],
            last_fee: 0,
            processed_round: 0,
            pending_offer: None,
            offer_rng: StdRng::seed_from_u64(seed ^ 0x4c42_4a5f_4f46_4645),
        }
    }
    /// Restores the original accepted offer cursor and frozen round; no replacement draw.
    pub(crate) fn restore_frozen(seed: u64, round: usize, boost: Boost) -> Self {
        let mut restored = Self::new(seed);
        for _ in 0..round {
            restored.round_offer = restored.pending_offer();
            restored.publish_offer();
        }
        restored.round_stake = boost.stake;
        restored.round_fee = boost.stake;
        restored.pending_fee = boost.stake;
        restored.round_lightning = boost.eligible;
        restored.round_multiplier = boost.multiplier;
        restored.carried_multiplier = boost.multiplier;
        restored.round_limit = boost.limit;
        restored.eligible_limit = boost.limit;
        restored.allocated_lightning = boost.eligible;
        // quotes remains the independently regenerated offer, validated by PreparedDeal.
        restored.round_offer = boost.offer;
        restored
    }
    /// House exposure reserved for the pending carry: the most profit it can
    /// add, two winning eligible units (a double or both split hands) at its
    /// multiplier. Zero once the carry is consumed by the next dealt round.
    pub fn reserved_exposure(&self) -> i64 {
        if self.eligible_limit == 0 {
            0
        } else {
            2 * self.eligible_limit * i64::from(self.carried_multiplier)
        }
    }
    /// The next round's offer set, drawn once with one unbiased sample and never redrawn: a
    /// refused book keeps it hidden for the next deal.
    pub fn pending_offer(&mut self) -> [u8; 6] {
        if let Some(offer) = self.pending_offer {
            return offer;
        }
        let offer = match Uniform::new(0, OFFER_TOTAL) {
            Ok(tickets) => offer_for_ticket(tickets.sample(&mut self.offer_rng)),
            Err(_) => OFFER_SETS[0],
        };
        self.pending_offer = Some(offer);
        offer
    }
    /// Publishes the frozen round's offer once its book is accepted (bets are locked).
    pub fn publish_offer(&mut self) {
        self.quotes = self.round_offer;
        self.pending_offer = None;
    }
    /// Freezes the round about to be dealt: its Main, fee, eligible part, carry and offer.
    pub fn freeze(&mut self, table: &Table, offer: [u8; 6]) {
        self.round_stake = table.seats[0].stakes[0];
        self.round_fee = self.pending_fee;
        self.round_lightning = self.allocated_lightning;
        self.round_multiplier = self.carried_multiplier;
        self.round_limit = self.eligible_limit;
        self.round_offer = offer;
    }
    /// Drops a carry the economy forfeited at a daily close (ECONOMY §14).
    pub fn forfeit(&mut self) {
        self.carried_multiplier = 1;
        self.eligible_limit = 0;
        self.allocated_lightning = 0;
    }
    /// The boost the frozen round redeems: its eligible part, Main, multiplier, carry limit
    /// and offer set.
    #[must_use]
    pub fn boost(&self) -> Boost {
        Boost {
            eligible: self.round_lightning,
            stake: self.round_stake,
            multiplier: self.round_multiplier,
            limit: self.round_limit,
            offer: self.round_offer,
        }
    }
    /// Apply typed policy once to the same dealer/card decisions. Natural,
    /// mixed portions and split/double qualification remain synthetic hypotheses
    /// until their own native receipts are captured.
    pub fn settle(&mut self, table: &mut Table) -> bool {
        if table.phase != Phase::Settled || table.round == self.processed_round {
            return false;
        }
        let boost = self.boost();
        let earned = winning_category(&table.settlements, table);
        let mut extra = 0;
        for result in &mut table.settlements {
            let addition = boost.addition(result);
            result.gross += addition;
            result.net += addition;
            extra += addition;
        }
        table.balance += extra;
        table.last_gross += extra;
        table.last_net += extra - self.round_fee;
        table.settlements.push(Settlement {
            seat: 0,
            hand: None,
            label: "Lightning Fee".into(),
            stake: self.round_fee,
            gross: 0,
            net: -self.round_fee,
        });
        if let Some((_, net)) = table.history.last_mut() {
            *net = table.last_net;
        }
        self.last_fee = self.round_fee;
        self.pending_fee = 0;
        self.allocated_lightning = 0;
        if let Some(multiplier) = earned.and_then(|category| boost.offer.get(category)) {
            self.carried_multiplier = *multiplier;
            self.eligible_limit = self.round_fee;
        } else {
            self.carried_multiplier = 1;
            self.eligible_limit = 0;
        }
        self.processed_round = table.round;
        true
    }
}
