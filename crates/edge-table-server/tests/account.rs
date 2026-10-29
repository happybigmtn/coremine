//! The account surface through the core's interface (spec "Commands", read and account
//! tools): the account view, deposits from the identity's own wallet, withdrawals back to it,
//! distribution claims after a close, and conservation in COREMINE after every event.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::{
        events::{EconomicEvent, TransferSource},
        ledger::Genesis,
        Journal,
    },
    quote::policy::Profile,
    units::{AccountId, AtomicPerChip},
};
use edge_table_server::{
    backend::local::{
        JournalHandle, LocalLedger, WalletHandle, WalletMove, DEVELOPMENT, MINED_OPENING,
    },
    game::GameRegistry,
    server::{Command, Identity, Reply, TableServer},
};
use serde_json::{json, Value};

/// 2026-10-16 10:00 UTC: ten hours into an EDGE day.
const GENESIS: i64 = 1_792_108_800 + 10 * 3_600;
const DAY: i64 = 86_400;
/// A development seed whose first two red books both lose.
const SEED: [u8; 32] = [3; 32];

struct Table {
    server: TableServer,
    clock: ScriptedClock,
    journal: JournalHandle,
    wallet: WalletHandle,
}

fn table() -> Table {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger =
        LocalLedger::development(clock.clone(), SEED).unwrap_or_else(|e| unreachable!("{e}"));
    let journal = ledger.journal_handle();
    let wallet = ledger.wallet_handle();
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    Table {
        server,
        clock,
        journal,
        wallet,
    }
}

impl Table {
    fn run(&mut self, command: Command) -> Reply {
        self.clock.advance(2);
        self.server.execute("agent", command)
    }

    fn envelopes(&self) -> Vec<EconomicEvent> {
        self.journal
            .envelopes()
            .into_iter()
            .map(|envelope| envelope.event)
            .collect()
    }

    /// Conservation in COREMINE: custody's external flows equal its buckets (ECONOMY
    /// invariant 1); the wallet is its mined COREMINE less deposits plus withdrawals; and the
    /// account the server serves is the journal's own projection.
    fn assert_conserved(&mut self) {
        let served = self.account();
        let envelopes = self.journal.envelopes();
        let genesis = Genesis::recorded(&envelopes, Profile::Testnet, AtomicPerChip::CENTS)
            .unwrap_or_else(|| unreachable!("the journal's genesis is no known version"));
        let journal = Journal::replay(genesis, &envelopes);
        let state = journal.state();
        let c = state.custody;
        let accounts: i64 = state
            .accounts
            .values()
            .map(|a| a.available.0 + a.locked.0)
            .sum();
        assert_eq!(
            c.external_in.0 - c.external_out.0,
            accounts + c.house_cash.0 + c.queue_fund.0 + c.treasury.0 + c.distribution_credits.0,
            "custody conserved"
        );
        let player = player(
            &envelopes
                .iter()
                .map(|e| e.event.clone())
                .collect::<Vec<_>>(),
        );
        let (deposited, withdrawn) =
            envelopes
                .iter()
                .fold((0, 0), |(d, w), envelope| match &envelope.event {
                    EconomicEvent::Deposited(t)
                        if t.source == TransferSource::External && t.account == player =>
                    {
                        (d + t.amount.0, w)
                    }
                    EconomicEvent::Withdrawn(t)
                        if t.source == TransferSource::External && t.account == player =>
                    {
                        (d, w + t.amount.0)
                    }
                    _ => (d, w),
                });
        let wallet = self.wallet.entries().last().map_or(0, |e| e.balance);
        assert_eq!(
            wallet,
            MINED_OPENING - deposited + withdrawn,
            "wallet conserved"
        );
        assert_eq!(served["wallet"], wallet);
        assert_eq!(served["available"], state.accounts[&player].available.0);
        let edge = journal.edge(player).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(served["claimable"], edge.claimable.0);
        assert_eq!(served["edge"]["earned"], edge.earned.0);
    }

    fn account(&mut self) -> Value {
        let reply = self.run(Command::Account);
        reply
            .outcome
            .unwrap_or_else(|refusal| unreachable!("account refused: {refusal:?}"))["account"]
            .clone()
    }
}

/// The player account: the first account opened.
fn player(events: &[EconomicEvent]) -> AccountId {
    events
        .iter()
        .find_map(|event| match event {
            EconomicEvent::Deposited(transfer) => Some(transfer.account),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("no account"))
}

#[test]
fn the_account_view_shows_the_wallet_custody_and_edge_in_the_ledgers_own_currency() {
    let mut table = table();
    let account = table.account();
    assert_eq!(account["unit"]["symbol"], "CMLOC");
    assert_eq!(account["unit"]["atomic_per_unit"], 100);
    assert_eq!(account["network"], "local");
    // The development identity's wallet opens with its mined COREMINE; custody holds the
    // economy's opening grant of 1,000.00.
    assert_eq!(account["wallet"], 100_000);
    assert_eq!(account["available"], 100_000);
    assert_eq!(account["claimable"], 0);
    assert_eq!(account["edge"]["earned"], 0);
    assert_eq!(account["edge"]["pending"], "0");
    assert_eq!(account["edge"]["ownership"], Value::Null);
    assert_eq!(account["band"], "healthy");
    table.assert_conserved();
}

#[test]
fn a_deposit_moves_coremine_from_the_wallet_into_custody_as_an_external_inflow() {
    let mut table = table();
    let reply = table.run(Command::Deposit { amount: 25_000 });
    let account = &reply
        .outcome
        .as_ref()
        .unwrap_or_else(|r| unreachable!("{r:?}"))["account"];
    assert_eq!(
        (account["wallet"].clone(), account["available"].clone()),
        (json!(75_000), json!(125_000))
    );
    let event = serde_json::to_value(&reply.events[0]).unwrap_or_default();
    assert_eq!(
        event,
        json!({"v": 2, "seq": 1, "kind": "deposited", "amount": 25_000, "available": 125_000,
               "wallet": 75_000, "claimable": 0})
    );
    assert_eq!(
        reply.state.balance, 125_000,
        "the snapshot's balance follows the stream"
    );
    let deposits: Vec<_> = table
        .envelopes()
        .into_iter()
        .filter_map(|event| match event {
            EconomicEvent::Deposited(transfer) if transfer.source == TransferSource::External => {
                Some(transfer.amount.0)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        deposits,
        [25_000],
        "one external inflow, the deposit's exact amount"
    );
    assert_eq!(
        table
            .wallet
            .entries()
            .last()
            .map(|e| (e.kind, e.amount, e.balance)),
        Some((WalletMove::Deposit, 25_000, 75_000))
    );
    table.assert_conserved();
}

#[test]
fn a_deposit_above_the_wallet_or_not_positive_is_refused_and_moves_nothing() {
    let mut table = table();
    let before = table.envelopes().len();
    let above = table.run(Command::Deposit {
        amount: MINED_OPENING + 1,
    });
    let refusal = above
        .refusal()
        .cloned()
        .unwrap_or_else(|| unreachable!("accepted"));
    assert_eq!(
        (refusal.rule.as_str(), refusal.live_limit),
        ("wallet_balance", Some(MINED_OPENING))
    );
    for amount in [0, -100] {
        let refused = table.run(Command::Deposit { amount }).refusal().cloned();
        assert_eq!(refused.map(|r| r.rule), Some("non_positive_amount".into()));
    }
    assert_eq!(table.envelopes().len(), before, "nothing journaled");
    assert_eq!(table.account()["wallet"], MINED_OPENING);
    table.assert_conserved();
}

impl Table {
    /// One book of 500.00 on red, committed.
    fn red_500(&mut self) -> Reply {
        self.run(Command::SelectChip { value: 50_000 });
        self.run(Command::Place {
            target: "red".into(),
            chips: 1,
        });
        self.run(Command::Commit { quote_id: None })
    }

    /// Moves the clock to noon of EDGE day `day` after genesis's.
    fn noon_of(&mut self, day: i64) {
        let midnight = GENESIS - GENESIS.rem_euclid(DAY);
        self.clock.set(UnixTime(midnight + day * DAY + 12 * 3_600));
    }

    fn open(&mut self) {
        let opened = self.run(Command::OpenTable {
            game: "american-roulette".into(),
        });
        assert!(opened.outcome.is_ok(), "{:?}", opened.outcome);
    }
}

#[test]
fn a_withdrawal_pays_the_identitys_own_wallet_and_nothing_above_what_is_free() {
    let mut table = table();
    table.open();
    let reply = table.run(Command::Withdraw { amount: 40_000 });
    let account = &reply
        .outcome
        .as_ref()
        .unwrap_or_else(|r| unreachable!("{r:?}"))["account"];
    assert_eq!(
        (account["wallet"].clone(), account["available"].clone()),
        (json!(140_000), json!(60_000))
    );
    assert_eq!(
        reply.events[0].body,
        serde_json::from_value(json!({"kind": "withdrawn", "amount": 40_000,
        "available": 60_000, "wallet": 140_000, "claimable": 0}))
        .unwrap_or_else(|e| unreachable!("{e}"))
    );
    assert_eq!(reply.state.balance, 60_000);
    let withdrawn: Vec<_> = table
        .envelopes()
        .into_iter()
        .filter_map(|event| match event {
            EconomicEvent::Withdrawn(t) => Some((t.amount.0, t.source)),
            _ => None,
        })
        .collect();
    assert_eq!(withdrawn, [(40_000, TransferSource::External)]);
    table.assert_conserved();

    let above = table
        .run(Command::Withdraw { amount: 60_001 })
        .refusal()
        .cloned();
    assert_eq!(
        above.map(|r| (r.rule, r.live_limit)),
        Some(("available_balance".into(), Some(60_000)))
    );

    // A book on the felt is not free to leave: 100.00 on red leaves 500.00 to withdraw.
    table.run(Command::SelectChip { value: 10_000 });
    table.run(Command::Place {
        target: "red".into(),
        chips: 1,
    });
    let under_book = table
        .run(Command::Withdraw { amount: 50_001 })
        .refusal()
        .cloned();
    assert_eq!(
        under_book.map(|r| (r.rule, r.live_limit)),
        Some(("book_on_felt".into(), Some(50_000)))
    );
    let free = table.run(Command::Withdraw { amount: 50_000 });
    assert!(free.outcome.is_ok(), "{:?}", free.outcome);
    assert_eq!(free.state.balance, 0, "what is left to place");
    table.assert_conserved();
}

#[test]
fn deposit_play_claim_after_a_close_and_withdraw_conserves_coremine_after_every_event() {
    let mut table = table();
    table.open();
    assert!(table
        .run(Command::Deposit { amount: 50_000 })
        .outcome
        .is_ok());
    table.assert_conserved();

    let first = table.red_500();
    assert!(first.outcome.is_ok(), "{:?}", first.outcome);
    assert_eq!(
        first.state.last_net,
        Some(-50_000),
        "this seed's first red book loses"
    );
    // EDGE is one per COREMINE of expected cost: 500.00 × 2/38 = 26.315…, floored to 26.31.
    let edge = &table.account()["edge"];
    assert_eq!(edge["earned"], 2_631);
    assert_eq!(
        edge["ownership"],
        Value::Null,
        "nothing is eligible before a close"
    );
    table.assert_conserved();
    let early = table.run(Command::Claim).refusal().cloned();
    assert_eq!(
        early.map(|r| (r.rule, r.live_limit)),
        Some(("nothing_to_claim".into(), Some(0)))
    );

    table.noon_of(1);
    let second = table.red_500();
    assert_eq!(
        second.state.last_net,
        Some(-50_000),
        "and so does its second"
    );
    table.assert_conserved();

    // Close 1 activates the first day's EDGE and pays holders from the second day's surplus.
    table.noon_of(2);
    let account = table.account();
    let claimable = account["claimable"].as_i64().unwrap_or_default();
    assert!(claimable > 0, "close 1 paid holders: {account}");
    assert_eq!(account["edge"]["eligible"], 2_631);
    assert!(account["edge"]["ownership"]
        .as_u64()
        .is_some_and(|share| share > 0));
    let available = account["available"].as_i64().unwrap_or_default();
    table.assert_conserved();

    let claim = table.run(Command::Claim);
    let claimed = serde_json::to_value(&claim.events[0]).unwrap_or_default();
    assert_eq!(claimed["kind"], "claimed");
    assert_eq!(claimed["amount"], claimable);
    assert_eq!(claimed["available"], available + claimable);
    assert_eq!(claimed["claimable"], 0);
    let journaled: Vec<_> = table
        .envelopes()
        .into_iter()
        .filter_map(|event| match event {
            EconomicEvent::Claimed(c) => Some(c.amount.0),
            _ => None,
        })
        .collect();
    assert_eq!(journaled, [claimable]);
    table.assert_conserved();

    let everything = available + claimable;
    let out = table.run(Command::Withdraw { amount: everything });
    assert!(out.outcome.is_ok(), "{:?}", out.outcome);
    let account = table.account();
    assert_eq!(account["available"], 0);
    assert_eq!(account["wallet"], MINED_OPENING - 50_000 + everything);
    table.assert_conserved();
}

#[test]
fn the_ledgers_read_handles_give_only_what_is_new_since_a_count() {
    // The runtime's exports append what is new; reading only the tail keeps a flush's cost
    // to what changed, not the whole history (CM-50 review).
    let mut table = table();
    let envelopes = table.journal.envelopes().len();
    let movements = table.wallet.entries().len();
    table.run(Command::Deposit { amount: 25_000 });
    let new: Vec<_> = table
        .journal
        .envelopes_since(envelopes)
        .into_iter()
        .map(|envelope| envelope.event)
        .collect();
    assert!(
        matches!(new.as_slice(), [EconomicEvent::Deposited(t)] if t.amount.0 == 25_000),
        "{new:?}"
    );
    let moved: Vec<_> = table
        .wallet
        .entries_since(movements)
        .into_iter()
        .map(|e| (e.kind, e.amount, e.balance))
        .collect();
    assert_eq!(moved, [(WalletMove::Deposit, 25_000, 75_000)]);
    let all = table.journal.envelopes().len();
    assert!(table.journal.envelopes_since(all).is_empty());
    assert!(
        table.journal.envelopes_since(all + 5).is_empty(),
        "a count past the end"
    );
    assert!(table.wallet.entries_since(movements + 1).is_empty());
}
