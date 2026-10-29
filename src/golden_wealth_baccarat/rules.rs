//! Independently captured Golden Wealth policy; shared mechanism never supplies policy.
pub use crate::boosted_baccarat::rules::{
    Bet, BoostModel, LightningCard, Round, Rules, Settlement,
};
use crate::economy::quote::types::GameId;
use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
};
pub const CHIPS: [i64; 7] = [100, 200, 500, 2500, 10000, 50000, 100000];
/// AUTHORED (not recovered from Evolution): captured fixed five Golden cards; values
/// 2×80%, 3×8%, 5×3%, 8×9% keep main bets nearest the published RTP with Tie in band.
/// Exact economics: research/economics/models/boosted_baccarat.py.
pub static MODEL: BoostModel = BoostModel {
    id: "golden-wealth-baccarat/authored-v3",
    count_weights: &[(5, 1)],
    multiplier_weights: &[(2, 80), (3, 8), (5, 3), (8, 9)],
};
pub static RULES: Rules = Rules {
    game: GameId::GoldenWealthBaccarat,
    game_id: "golden-wealth-baccarat",
    title: "GOLDEN WEALTH BACCARAT",
    selection_name: "GOLDEN",
    model: &MODEL,
    chips: &CHIPS,
    limits: [200000, 25000, 50000],
    ratios: ["1–512:1", "5:1 × multiplier", "9–576:1"],
    fee_divisor: 5,
    banker_principal_percent: 95,
    tie_profit: 5,
    pair_profit: 9,
    profit_cap: 50000000,
};
pub fn fee(stake: i64) -> i64 {
    RULES.fee(stake)
}
pub fn settle_book(book: &BTreeMap<Bet, i64>, round: &Round) -> Result<Vec<Settlement>, String> {
    crate::boosted_baccarat::rules::settle_book(book, round, &RULES)
}
pub struct Table(crate::boosted_baccarat::rules::Table);
impl Table {
    pub fn new(seed: u64) -> Self {
        Self(crate::boosted_baccarat::rules::Table::new(seed, &RULES))
    }
}
impl Deref for Table {
    type Target = crate::boosted_baccarat::rules::Table;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl DerefMut for Table {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Raw shared capture field `lightning` contains these independently selected Golden identities.
pub type GoldenCard = LightningCard;
