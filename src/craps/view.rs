//! A renderer-facing snapshot seam. A future PaperRNG adapter supplies these views
//! from canonical disclosures, without calling the stage-one demo settlement code.
use crate::craps::demo::{Bet, Money};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ResultKind {
    Win,
    Loss,
    Push,
    Travel,
    Off,
    Unresolved,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BetView {
    pub id: u64,
    pub bet: Bet,
    pub stake: Money,
    pub odds: Money,
    pub point: Option<u8>,
    pub removable: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementView {
    pub id: u64,
    pub bet: Bet,
    pub stake: Money,
    pub odds: Money,
    pub point: Option<u8>,
    pub kind: ResultKind,
    /// Signed net profit/loss. Returned stake is not profit.
    pub net: Money,
    pub gross_return: Money,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableView {
    pub balance: Money,
    pub active_stake: Money,
    pub point: Option<u8>,
    pub dice: Option<[u8; 2]>,
    pub bets: Vec<BetView>,
    pub settlements: Vec<SettlementView>,
    pub history: Vec<[u8; 2]>,
    pub roll_number: usize,
    pub last_net: Money,
    pub last_return: Money,
}
