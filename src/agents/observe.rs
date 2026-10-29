use super::AgentError;
use crate::economy::journal::events::{EconomicEvent, TransferSource};
use crate::{
    casino::CasinoApp,
    economy::{
        adapter::Wallet,
        hash::Digest,
        journal::ledger::{BookStatus, LedgerState},
        units::{AccountId, Cents, Multiplier},
    },
    shell::TerminalGame,
};
use ratatui::{backend::TestBackend, Terminal};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};

/// The strategy input. No game object, RNG, shoe, pre-reveal outcome or root seed.
#[derive(Clone, Debug)]
pub(super) struct Observation {
    pub screen: String,
    pub available: Cents,
    pub locked: Cents,
    pub posted_multiplier: Multiplier,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FinalState {
    pub digest: String,
    pub accounts: BTreeMap<u32, Value>,
    pub aggregate: Value,
    pub external_net: i128,
    pub conserved_total: i128,
    /// Mined deposits (COREMINE mined or transferred into a wallet): external inflows,
    /// accounted apart from house income. EDGE-1 faucet grants count here too.
    pub mined_deposits: i128,
    pub game_income: i128,
}
pub(super) fn screen(app: &mut CasinoApp) -> Result<String, AgentError> {
    let mut terminal = Terminal::new(TestBackend::new(132, 40))
        .map_err(|never| -> AgentError { match never {} })?;
    terminal
        .draw(|frame| app.render(frame, Duration::ZERO))
        .map_err(|never| -> AgentError { match never {} })?;
    let buffer = terminal.backend().buffer();
    let lines = (0..40)
        .map(|y| {
            (0..132)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>();
    Ok(lines.join("\n"))
}
pub(super) fn observe(app: &mut CasinoApp) -> Result<Observation, AgentError> {
    let screen = screen(app)?;
    let wallet = app.wallet();
    let economy = wallet.economy();
    Ok(Observation {
        screen,
        available: wallet.available(),
        locked: economy.state().accounts[&wallet.account()].locked,
        posted_multiplier: economy.state().clock.posted_multiplier,
    })
}
pub(super) fn total(state: &LedgerState) -> i128 {
    let c = &state.custody;
    let accounts = state
        .accounts
        .values()
        .map(|a| i128::from(a.available.0) + i128::from(a.locked.0))
        .sum::<i128>();
    let unclaimed = state
        .tranches
        .values()
        .map(|t| i128::from(t.paid.0) - i128::from(t.claimed.0))
        .sum::<i128>();
    accounts
        + unclaimed
        + i128::from(c.house_cash.0)
        + i128::from(c.treasury.0)
        + i128::from(c.queue_fund.0)
        + i128::from(c.distribution_credits.0)
}
pub(super) fn final_state(wallet: &Wallet) -> Result<FinalState, AgentError> {
    let economy = wallet.economy();
    let state = economy.state();
    let mut accounts = BTreeMap::new();
    for (&id, account) in &state.accounts {
        let queue = economy.queue_view(id)?;
        let head = queue.head.map(|h| {
            serde_json::json!({
                "tranche":h.tranche, "paid":h.paid, "unpaid":h.unpaid,
                "age_seconds":h.age_seconds
            })
        });
        let entries = queue
            .entries
            .iter()
            .map(|e| {
                serde_json::json!({
                    "tranche":e.tranche, "rank":e.rank, "ahead":e.ahead, "owed":e.owed,
                    "due":e.due, "claimed":e.claimed, "claimable":e.claimable, "sealed":e.sealed
                })
            })
            .collect::<Vec<_>>();
        let edge = economy.edge(id)?;
        let metrics = account_metrics(state, id, edge.claimable, economy.log());
        accounts.insert(
            id.0,
            serde_json::json!({
                "account":account, "edge":edge, "metrics":metrics,
                "queue":{"debt":queue.debt, "head":head,
                    "inflow_24h":queue.inflow_24h, "entries":entries}
            }),
        );
    }
    let mut mined = 0_i128;
    let mut game_income = 0_i128;
    for row in economy.log() {
        if let EconomicEvent::Deposited(e) = &row.event {
            if is_mined(e.source) {
                mined += i128::from(e.amount.0);
            }
        }
        if let EconomicEvent::Settled(e) = &row.event {
            let book = &state.books[&e.book];
            game_income +=
                i128::from(book.stake.0) + i128::from(book.added_stake.0) + i128::from(book.fees.0)
                    - i128::from(e.gross.0);
        }
    }
    Ok(FinalState {
        digest: economy.journal().state_digest()?.to_hex(),
        accounts,
        aggregate: serde_json::to_value(state)?,
        external_net: i128::from(state.custody.external_in.0)
            - i128::from(state.custody.external_out.0),
        conserved_total: total(state),
        mined_deposits: mined,
        game_income,
    })
}
/// A mined deposit, or the EDGE-1 faucet grant it replaces in older logs.
fn is_mined(source: TransferSource) -> bool {
    matches!(source, TransferSource::Mined | TransferSource::Faucet)
}
pub(super) fn digest_screen(text: &str) -> String {
    Digest::of_bytes(text.as_bytes()).to_hex()
}

fn account_metrics(
    state: &LedgerState,
    id: AccountId,
    claimable: Cents,
    log: &[crate::economy::journal::events::Envelope],
) -> Value {
    let account = &state.accounts[&id];
    let queued = account
        .queued
        .values()
        .map(|e| i128::from(e.owed.0))
        .sum::<i128>();
    // Pending principal remains owned, and is not a realized game loss.
    let game_pnl = i128::from(account.returned.0) + queued + i128::from(account.locked.0)
        - i128::from(account.debited.0);
    let unpriced = state
        .books
        .values()
        .filter(|book| {
            book.account == id
                && book.raw_cost.is_none()
                && matches!(book.status, BookStatus::Finalized { .. })
        })
        .count();
    let cost = (unpriced == 0).then_some(account.raw_cost.0);
    let outperformance = cost.map(|c| game_pnl * 1_000_000_000_000_000_000 + c);
    let distributions = i128::from(account.holding.claimed.0) + i128::from(claimable.0);
    let mined = log
        .iter()
        .filter_map(|row| {
            if let EconomicEvent::Deposited(d) = &row.event {
                if d.account == id && is_mined(d.source) {
                    return Some(i128::from(d.amount.0));
                }
            }
            None
        })
        .sum::<i128>();
    serde_json::json!({"mined_deposits_cents":mined,"game_pnl_cents":game_pnl,
        "priced_raw_cost_subatomic":account.raw_cost,"unpriced_finalized_books":unpriced,
        "expected_cost_subatomic":cost,"outperformance_subatomic":outperformance,
        "distributions_cents":distributions,"total_pnl_cents":game_pnl+distributions})
}
