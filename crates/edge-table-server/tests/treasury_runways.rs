//! CM-08: the house view states the treasury's two runways, the COREMINE runway in COREMINE
//! (hundredths) and the SOL runway in lamports, read from the local ledger's own treasury
//! projection. Nothing is converted and no figure combines the two currencies.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::{
        events::{
            CapitalEvent, CapitalKind, CostPaid, Currency, EconomicEvent, Envelope, Payer,
            PolicyActivated, SolDonated, Transfer, TransferSource,
        },
        ledger::Genesis,
        store, Journal,
    },
    owner::{Economy, FUND_PREFUND, GENESIS_FLOOR, OPERATOR, TREASURY_PREFUND},
    quote::policy::{Policy, Profile},
    units::{AccountId, Cents, Epoch, EventId, Lamports},
};
use edge_table_server::house_view::{CoremineRunway, HouseView, SolRunway};

/// 2026-10-16 00:00:00 UTC.
const MIDNIGHT: i64 = 1_792_108_800;

fn view(economy: &Economy) -> HouseView {
    HouseView::from_economy(economy).unwrap_or_else(|e| unreachable!("{e}"))
}

fn capital(kind: CapitalKind, amount: Cents) -> EconomicEvent {
    EconomicEvent::CapitalEvent(CapitalEvent {
        kind,
        amount,
        counterparty: OPERATOR,
    })
}

/// A genesis log followed by `extra`, written to a scratch path and reopened.
fn reopened(name: &str, extra: Vec<EconomicEvent>) -> Economy {
    let genesis =
        Genesis::of(&Policy::edge1(Profile::Testnet)).unwrap_or_else(|e| unreachable!("{e}"));
    let path = std::env::temp_dir().join(format!("edge-cm08-{name}-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut journal = Journal::new(genesis);
    let mut written: Vec<Envelope> = vec![];
    let opening = [
        EconomicEvent::PolicyActivated(PolicyActivated {
            policy_hash: genesis.policy_hash,
            effective_epoch: Epoch(0),
            genesis: Some(UnixTime(MIDNIGHT)),
        }),
        capital(CapitalKind::GenesisFloor, GENESIS_FLOOR),
        capital(CapitalKind::FundPrefund, FUND_PREFUND),
        capital(CapitalKind::TreasuryPrefund, TREASURY_PREFUND),
        EconomicEvent::Deposited(Transfer {
            account: AccountId(1),
            amount: Cents(100_000),
            source: TransferSource::Mined,
        }),
    ];
    for event in opening.into_iter().chain(extra) {
        let id = EventId::new(format!("{}-{}", event.kind(), written.len() + 1))
            .unwrap_or_else(|e| unreachable!("{e}"));
        let envelope = journal
            .writer()
            .emit(id, event)
            .unwrap_or_else(|e| unreachable!("{e}"));
        journal.apply(envelope.clone());
        written.push(envelope);
    }
    assert!(
        journal.quarantine().is_empty(),
        "{:?}",
        journal.quarantine()
    );
    store::write_log(&path, &written).unwrap_or_else(|e| unreachable!("{e}"));
    let economy = Economy::open(&path, ScriptedClock::at(UnixTime(MIDNIGHT + 30)))
        .unwrap_or_else(|e| unreachable!("open: {e}"));
    let _ = std::fs::remove_file(&path);
    economy
}

#[test]
fn a_new_house_has_a_prefunded_coremine_runway_and_no_sol_runway() {
    let economy = Economy::genesis(ScriptedClock::at(UnixTime(MIDNIGHT)))
        .unwrap_or_else(|e| unreachable!("{e}"));
    let treasury = view(&economy).treasury;
    assert_eq!(
        treasury.coremine,
        CoremineRunway {
            balance: 1_944_000,
            runway: 1_944_000,
            runway_days: 540,
            trailing_cost: 0,
        },
        "19,440 COREMINE is 540 days of the 36 COREMINE forecast"
    );
    assert_eq!(
        treasury.sol,
        SolRunway {
            balance_lamports: 0,
            trailing_cost_lamports: 0,
            runway_lamports: 0,
            runway_days: None,
        }
    );
}

#[test]
fn the_sol_runway_is_stated_in_lamports_and_the_coremine_runway_ignores_it() {
    let economy = reopened(
        "sol",
        vec![
            EconomicEvent::SolDonated(SolDonated {
                amount: Lamports(1_200_000_000),
            }),
            EconomicEvent::CostPaid(CostPaid {
                component: "rpc".into(),
                amount: 4_000_000,
                currency: Currency::Sol,
                payer: Payer::Treasury,
                modelled: false,
            }),
        ],
    );
    let view = view(&economy);
    assert_eq!(
        view.treasury.sol,
        SolRunway {
            balance_lamports: 1_196_000_000,
            trailing_cost_lamports: 4_000_000,
            runway_lamports: 72_000_000,
            runway_days: Some(8_970),
        },
        "1.196 SOL at 0.004 SOL a month lasts 8,970 days; 540 days of it is 0.072 SOL"
    );
    assert_eq!(
        (
            view.treasury.coremine.balance,
            view.treasury.coremine.runway_days
        ),
        (1_944_000, 540),
        "the COREMINE runway is unchanged"
    );
    assert_eq!(
        view.custody.treasury, 1_944_000,
        "no SOL enters COREMINE custody"
    );
    let json = serde_json::to_value(&view.treasury).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(json["sol"]["balance_lamports"], 1_196_000_000);
    assert_eq!(json["coremine"]["balance"], 1_944_000);
}
