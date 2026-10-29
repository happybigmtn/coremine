//! Sanitized public semantic projection of an ordinary browser witness.
//! Replay is an explicitly labeled offline review mode, never production RNG.
use crate::craps::demo::{Bet, Money, INITIAL_BALANCE};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct State {
    pub balance_cents: Money,
    pub active_stake_cents: Money,
    pub point: Option<u8>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedBet {
    pub target_id: String,
    pub stake_cents: Money,
    #[serde(default)]
    pub terminal_shortcut: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Result {
    pub dice: [u8; 2],
    pub kind: String,
    pub net_cents: Money,
    pub gross_return_cents: Money,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct HeldContract {
    pub target_id: String,
    pub stake_cents: Money,
    pub odds_cents: Money,
    pub own_point: u8,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct HeldBoardBet {
    pub target_id: String,
    pub stake_cents: Money,
}
#[derive(Clone, Debug, Deserialize)]
pub struct OddsEdit {
    pub parent_target_id: String,
    pub parent_own_point: u8,
    pub amount_cents: Money,
}
#[derive(Clone, Debug, Deserialize)]
pub struct CaptureFixture {
    pub schema_version: u8,
    pub game_id: String,
    pub fixture_id: String,
    pub observation_mode: String,
    pub initial: State,
    #[serde(default)]
    pub initial_contracts: Vec<HeldContract>,
    #[serde(default)]
    pub initial_board_bets: Vec<HeldBoardBet>,
    #[serde(default)]
    pub initial_rolls: usize,
    #[serde(default)]
    pub odds_edits: Vec<OddsEdit>,
    pub bet: Option<CapturedBet>,
    #[serde(default)]
    pub additional_bets: Vec<CapturedBet>,
    pub placed: State,
    pub result: Result,
    pub settled: State,
    #[serde(default)]
    pub settled_contracts: Option<Vec<HeldContract>>,
    #[serde(default)]
    pub settled_board_bets: Option<Vec<HeldBoardBet>>,
    pub off_come_out: bool,
    #[serde(default)]
    pub initial_off_come_out: Option<bool>,
    #[serde(default)]
    pub losing_targets: Vec<String>,
    #[serde(default)]
    pub surviving_targets: Vec<String>,
    /// Literal positive source returns, when captured separately for base/odds.
    /// Come/DC bases include their own point; attached odds always do.
    #[serde(default)]
    pub component_returns_cents: Option<std::collections::BTreeMap<String, Money>>,
    /// Literal source returns at four decimal places, before observed cent credit.
    /// Only captures with separately witnessed component credits can use this map.
    #[serde(default)]
    pub component_returns_units_10000: Option<std::collections::BTreeMap<String, i64>>,
    #[serde(default)]
    pub subsequent_rounds: Vec<CaptureFixture>,
}
impl CaptureFixture {
    pub fn load(path: &std::path::Path) -> std::result::Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let fixture: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        fixture.validate()?;
        Ok(fixture)
    }
    pub fn bet_type(&self) -> std::result::Result<Bet, String> {
        Self::target_type(
            self.bet
                .as_ref()
                .map(|b| b.target_id.as_str())
                .or_else(|| self.initial_contracts.first().map(|w| w.target_id.as_str()))
                .or_else(|| {
                    self.initial_board_bets
                        .first()
                        .map(|w| w.target_id.as_str())
                })
                .ok_or("Capture has no bet or held contract")?,
        )
    }
    pub fn target_type(id: &str) -> std::result::Result<Bet, String> {
        Bet::all()
            .into_iter()
            .find(|b| b.target_id() == id)
            .ok_or_else(|| "Unknown captured bet target".into())
    }
    pub fn bets(&self) -> impl Iterator<Item = &CapturedBet> {
        self.bet.iter().chain(self.additional_bets.iter())
    }
    pub(crate) fn round(&self, index: usize) -> Option<&Self> {
        if index == 0 {
            Some(self)
        } else {
            self.subsequent_rounds.get(index - 1)
        }
    }
    pub fn initial_table(&self) -> std::result::Result<crate::craps::demo::DemoTable, String> {
        let mut wagers = self
            .initial_contracts
            .iter()
            .enumerate()
            .map(|(i, w)| {
                Ok(crate::craps::demo::Wager {
                    id: i as u64 + 1,
                    bet: Self::target_type(&w.target_id)?,
                    stake: w.stake_cents,
                    odds: w.odds_cents,
                    point: Some(w.own_point),
                })
            })
            .collect::<std::result::Result<Vec<_>, String>>()?;
        let mut board_targets = std::collections::BTreeSet::new();
        for held in &self.initial_board_bets {
            let bet = Self::target_type(&held.target_id)?;
            if !bet.multi() || bet.line() || !board_targets.insert(&held.target_id) {
                return Err("Captured board bet must be a place, lose or hardway wager".into());
            }
            wagers.push(crate::craps::demo::Wager {
                id: wagers.len() as u64 + 1,
                bet,
                stake: held.stake_cents,
                odds: 0,
                point: None,
            });
        }
        let mut table = crate::craps::demo::DemoTable::from_captured_state(
            self.initial.balance_cents,
            self.initial.point,
            self.initial_rolls,
            wagers,
        )?;
        table.off_come_out = self.initial_off_come_out.unwrap_or(self.off_come_out);
        Ok(table)
    }
    pub(crate) fn placed_odds(&self, parent: &HeldContract) -> Money {
        parent.odds_cents
            + self
                .odds_edits
                .iter()
                .filter(|edit| {
                    edit.parent_target_id == parent.target_id
                        && edit.parent_own_point == parent.own_point
                })
                .map(|edit| edit.amount_cents)
                .sum::<Money>()
    }
    fn apply_odds(
        &self,
        table: &mut crate::craps::demo::DemoTable,
    ) -> std::result::Result<(), String> {
        let mut parents = std::collections::BTreeSet::new();
        for edit in &self.odds_edits {
            if !parents.insert((&edit.parent_target_id, edit.parent_own_point)) {
                return Err("Duplicate captured odds edit".into());
            }
            let matches: Vec<_> = table
                .wagers()
                .iter()
                .filter(|w| {
                    w.bet.target_id() == edit.parent_target_id
                        && w.point == Some(edit.parent_own_point)
                })
                .map(|w| w.id)
                .collect();
            if matches.len() != 1 {
                return Err("Captured odds require one matching held parent and own point".into());
            }
            table.odds(matches[0], edit.amount_cents)?;
        }
        Ok(())
    }
    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.subsequent_rounds.len() > 99
            || (!self.subsequent_rounds.is_empty() && !(4..=5).contains(&self.schema_version))
        {
            return Err("A bounded continuous journey requires schema4 or schema5".into());
        }
        let mut previous = self.validate_round()?;
        for next in &self.subsequent_rounds {
            if next.schema_version != self.schema_version || !next.subsequent_rounds.is_empty() {
                return Err("Continuous capture rounds must share a flat journey schema".into());
            }
            let mut expected = next.initial_contracts.clone();
            expected.sort_by_key(|w| (w.target_id.clone(), w.own_point));
            if previous.balance() != next.initial.balance_cents
                || previous.total() != next.initial.active_stake_cents
                || previous.point != next.initial.point
                || previous.rolls != next.initial_rolls
                || Self::contract_book(&previous)? != expected
                || Self::board_book(&previous) != Self::sorted_board(&next.initial_board_bets)
                || previous.off_come_out != next.initial_off_come_out.unwrap_or(next.off_come_out)
            {
                return Err(
                    "Continuous capture initial book disagrees with prior settlement".into(),
                );
            }
            previous = next.validate_round()?;
        }
        Ok(())
    }
    fn contract_book(
        table: &crate::craps::demo::DemoTable,
    ) -> std::result::Result<Vec<HeldContract>, String> {
        let mut book = table
            .wagers()
            .iter()
            .filter(|w| w.bet.line())
            .map(|w| {
                Ok(HeldContract {
                    target_id: w.bet.target_id(),
                    stake_cents: w.stake,
                    odds_cents: w.odds,
                    own_point: w.point.ok_or("Unestablished settled contract")?,
                })
            })
            .collect::<std::result::Result<Vec<_>, String>>()?;
        book.sort_by_key(|w| (w.target_id.clone(), w.own_point));
        Ok(book)
    }
    fn sorted_board(board: &[HeldBoardBet]) -> Vec<HeldBoardBet> {
        let mut board = board.to_vec();
        board.sort_by_key(|w| w.target_id.clone());
        board
    }
    fn board_book(table: &crate::craps::demo::DemoTable) -> Vec<HeldBoardBet> {
        let mut board = Vec::new();
        for wager in table.wagers() {
            if !wager.bet.line() {
                board.push(HeldBoardBet {
                    target_id: wager.bet.target_id(),
                    stake_cents: wager.stake,
                });
            }
        }
        Self::sorted_board(&board)
    }
    fn validate_round(&self) -> std::result::Result<crate::craps::demo::DemoTable, String> {
        let mut total = 0_i64;
        let mut targets = std::collections::BTreeSet::new();
        for captured in self.bets() {
            let bet = Self::target_type(&captured.target_id)?;
            if !(50..=bet.limit()).contains(&captured.stake_cents)
                || !targets.insert(&captured.target_id)
            {
                return Err("Unsupported stake or duplicate captured target".into());
            }
            total = total
                .checked_add(captured.stake_cents)
                .ok_or("Stake overflow")?;
        }
        if !(1..=5).contains(&self.schema_version)
            || self.game_id != "craps"
            || self.observation_mode != "normal-demo"
        {
            return Err("Replay requires an explicit ordinary-demo projection".into());
        }
        if self.schema_version < 4 && self.bet.is_none() {
            return Err("Historical capture schemas require their original base bet".into());
        }
        if (self.schema_version < 3
            && (!self.odds_edits.is_empty() || self.settled_contracts.is_some()))
            || (self.schema_version >= 3 && self.settled_contracts.is_none())
        {
            return Err("Odds edits and exact settled contracts require schema3".into());
        }
        if (self.schema_version < 5
            && (!self.initial_board_bets.is_empty() || self.settled_board_bets.is_some()))
            || (self.schema_version == 5 && self.settled_board_bets.is_none())
        {
            return Err("Exact persistent board bets require schema5".into());
        }
        for edit in &self.odds_edits {
            if edit.amount_cents < 50 {
                return Err("Unsupported captured odds increment".into());
            }
            total = total
                .checked_add(edit.amount_cents)
                .ok_or("Stake overflow")?;
        }
        let mut table = self.initial_table()?;
        if (self.schema_version == 1
            && (self.initial.balance_cents != INITIAL_BALANCE
                || !self.initial_contracts.is_empty()
                || self.initial_rolls != 0))
            || table.total() != self.initial.active_stake_cents
            || self.result.dice.iter().any(|d| !(1..=6).contains(d))
            || total > self.initial.balance_cents
            || self.placed.balance_cents != self.initial.balance_cents - total
            || self.placed.active_stake_cents != self.initial.active_stake_cents + total
            || self.placed.point != self.initial.point
        {
            return Err("Capture projection has inconsistent initial/debit state".into());
        }
        self.apply_odds(&mut table)?;
        for captured in self.bets() {
            table.place(
                Self::target_type(&captured.target_id)?,
                captured.stake_cents,
            )?;
        }
        table.off_come_out = self.off_come_out;
        table.roll(self.result.dice)?;
        let kind = table
            .settlements
            .first()
            .map(|s| format!("{:?}", s.kind))
            .unwrap_or_default();
        if table.balance() != self.settled.balance_cents
            || table.total() != self.settled.active_stake_cents
            || table.point != self.settled.point
            || table.last_return != self.result.gross_return_cents
            || table.last_net != self.result.net_cents
            || (self.result.kind != "Mixed" && kind != self.result.kind)
        {
            return Err("Capture settlement disagrees with the recorded book and outcome".into());
        }
        if let Some(expected) = &self.component_returns_cents {
            let mut actual = std::collections::BTreeMap::new();
            for result in &table.settlements {
                if result.gross_return == 0 {
                    continue;
                }
                let base_return = if result.kind == crate::craps::view::ResultKind::Win {
                    let (n, d) = result.bet.ratio(self.result.dice[0] + self.result.dice[1]);
                    result.stake + result.stake * n / d
                } else {
                    result.stake
                };
                let base_key = if matches!(result.bet, Bet::Come | Bet::DontCome) {
                    result.point.map_or_else(
                        || result.bet.target_id(),
                        |point| format!("{}.{point}", result.bet.target_id()),
                    )
                } else {
                    result.bet.target_id()
                };
                *actual.entry(base_key).or_insert(0) += base_return;
                let odds_return = result.gross_return - base_return;
                if odds_return > 0 {
                    let point = result.point.ok_or("Returned odds lack their own point")?;
                    *actual
                        .entry(format!("{}.odds.{point}", result.bet.target_id()))
                        .or_insert(0) += odds_return;
                }
            }
            if &actual != expected {
                return Err("Captured base/odds component returns disagree".into());
            }
        }
        self.validate_source_return_precision()?;
        if let Some(expected) = &self.settled_board_bets {
            if Self::board_book(&table) != Self::sorted_board(expected) {
                return Err("Captured persistent board identities or stakes disagree".into());
            }
        }
        if let Some(expected) = &self.settled_contracts {
            if self.schema_version < 5 && table.wagers().iter().any(|w| !w.bet.line()) {
                return Err("Exact persistent board bets require schema5".into());
            }
            let mut expected = expected.clone();
            let actual = Self::contract_book(&table)?;
            let mut identities = std::collections::BTreeSet::new();
            if expected
                .iter()
                .any(|w| !identities.insert((w.target_id.clone(), w.own_point)))
            {
                return Err("Duplicate settled contract identity".into());
            }
            expected.sort_by_key(|w| (w.target_id.clone(), w.own_point));
            if actual != expected {
                return Err("Captured settled contract points or amounts disagree".into());
            }
        }
        Ok(table)
    }

    fn validate_source_return_precision(&self) -> std::result::Result<(), String> {
        let Some(source) = &self.component_returns_units_10000 else {
            return Ok(());
        };
        let credited = self
            .component_returns_cents
            .as_ref()
            .ok_or("Raw source returns require separately captured cent credits")?;
        if source.len() != credited.len() {
            return Err("Raw and credited source components differ".into());
        }
        for (target, units) in source {
            if *units <= 0 || credited.get(target) != Some(&(units / 100)) {
                return Err("Raw source return does not match its witnessed cent credit".into());
            }
        }
        Ok(())
    }
}
