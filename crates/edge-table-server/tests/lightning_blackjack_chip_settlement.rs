//! LJ-20 (Codex a69806cd B1): a hand's credit that lowers the selected chip (F16) reports the
//! lowering in the settlement response itself, so the snapshot's chip, the one browser and MCP
//! compose from, never differs from the chip the next placement places.
use craps_terminal::blackjack::rules::{Bet, Decision, Phase};
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    decide::{DecideArgs, RequestId},
    game::GameRegistry,
    games::lightning_blackjack::book,
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const GAME: &str = "lightning-blackjack";
const MAIN: &str = "hand-1.main";
const GENESIS: i64 = 1_792_000_000;

fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

fn run(server: &mut TableServer, clock: &ScriptedClock, command: Command) -> Value {
    clock.advance(2);
    let reply = server.execute("agent", command).to_json();
    assert!(reply["ok"].is_object(), "{reply}");
    reply
}

/// A seed whose first hand, Main 200, offers Double without insurance and loses doubled.
fn doubled_loss() -> [u8; 32] {
    (0..=u8::MAX)
        .find_map(|counter| {
            let mut seed = [0x20; 32];
            seed[0] = counter;
            let (mut table, _) = book::configured(table_seed(&seed, DEVELOPMENT, GAME, 0));
            table.balance = 1_000_000;
            must(table.place(0, Bet::Main, 200));
            must(table.deal());
            must(table.reveal_opening());
            if table.phase != Phase::Player || table.can_decide(Decision::Double).is_err() {
                return None;
            }
            must(table.decide(Decision::Double));
            must(table.complete_dealer());
            let results = table.projected_settlements()?;
            results
                .iter()
                .all(|result| result.gross == 0)
                .then_some(seed)
        })
        .unwrap_or_else(|| unreachable!("a doubled losing hand"))
}

fn kinds(reply: &Value) -> Vec<&Value> {
    reply["events"].as_array().into_iter().flatten().collect()
}

#[test]
#[ignore = "pending seam request R10 (S2): a round's steps cannot carry chip_selected; red recorded in LJ-20"]
fn a_credit_that_lowers_the_chip_reports_it_and_the_next_placement_uses_it() {
    let seed = doubled_loss();
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let mut ledger = must(
        LocalLedger::development(clock.clone(), seed)
            .and_then(|ledger| ledger.with_house_donation(Cents(1_000_000_000))),
    );
    let seated = must(ledger.seat_for(DEVELOPMENT));
    let mut server = TableServer::new(
        Box::new(seated),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    clock.advance(86_401);
    run(&mut server, &clock, Command::Account);
    run(
        &mut server,
        &clock,
        Command::OpenTable { game: GAME.into() },
    );
    let spendable = server.snapshot().balance;
    run(
        &mut server,
        &clock,
        Command::Withdraw {
            amount: spendable - 800,
        },
    );
    assert_eq!(server.snapshot().balance, 800);

    run(&mut server, &clock, Command::SelectChip { value: 200 });
    run(
        &mut server,
        &clock,
        Command::Place {
            target: MAIN.into(),
            chips: 1,
        },
    );
    let dealt = run(&mut server, &clock, Command::Commit { quote_id: None });
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    assert_eq!(server.snapshot().chip, Some(200));
    let offer = server
        .snapshot()
        .offers
        .iter()
        .find(|offer| offer.action == "double")
        .cloned()
        .unwrap_or_else(|| unreachable!("double offered: {dealt}"));
    let revision = server.snapshot().offers_revision.unwrap_or_default();
    let intent = server.snapshot().intent.unwrap_or_default();
    let settled = run(
        &mut server,
        &clock,
        Command::Decide(DecideArgs {
            action: "double".into(),
            target: offer.target,
            intent,
            revision,
            request: must(RequestId::parse("lj20-double")),
        }),
    );

    // The settlement response itself carries the lowering, after its credit.
    let events = kinds(&settled);
    let credited = events
        .iter()
        .position(|event| event["kind"] == "credited")
        .unwrap_or_else(|| unreachable!("credited: {settled}"));
    assert_eq!(events[credited]["balance"], 200, "{settled}");
    let lowered = events
        .iter()
        .position(|event| event["kind"] == "chip_selected")
        .unwrap_or_else(|| unreachable!("chip_selected in the settlement: {settled}"));
    assert!(lowered > credited, "{settled}");
    assert_eq!(events[lowered]["chip"], 100, "{settled}");
    assert_eq!(settled["state"]["chip"], 100, "{settled}");
    assert_eq!(settled["state"]["game"]["selected"], 100, "{settled}");
    assert_eq!(server.snapshot().chip, Some(100));

    // The next placement places the chip the snapshot reported.
    let placed = run(
        &mut server,
        &clock,
        Command::Place {
            target: MAIN.into(),
            chips: 1,
        },
    );
    assert_eq!(placed["state"]["book"][MAIN], 100, "{placed}");
    assert_eq!(placed["state"]["chip"], 100, "{placed}");
}
