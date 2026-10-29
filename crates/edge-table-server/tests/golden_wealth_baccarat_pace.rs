//! Touchstone's hooks-ledger pace is bounded by its own cadence (GW-19).
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{GameModule, GameRegistry},
    games::golden_wealth_baccarat::{
        boosted::module::BoostedTable,
        cadence::{schedule_at, Branch},
        profile::PROFILE,
    },
    protocol::Rate,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

fn server() -> (TableServer, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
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
    (server, clock)
}

fn execute(server: &mut TableServer, command: Command) -> Value {
    let reply = server.execute("test", command).to_json();
    assert!(reply["ok"].is_object(), "{reply}");
    reply
}

#[test]
fn quick_coups_are_bounded_by_the_cadence_at_normal_and_turbo() {
    for (rate, bound) in [(Rate::Normal, 372), (Rate::Turbo, 1028)] {
        let (mut server, clock) = server();
        execute(
            &mut server,
            Command::OpenTable {
                game: "golden-wealth-baccarat".into(),
            },
        );
        execute(&mut server, Command::SetRate { rate });
        execute(&mut server, Command::SelectChip { value: 100 });
        execute(
            &mut server,
            Command::Place {
                target: "player".into(),
                chips: 1,
            },
        );
        execute(&mut server, Command::Commit { quote_id: None });
        clock.advance(1);
        execute(&mut server, Command::Rebet);
        let committed = execute(&mut server, Command::Commit { quote_id: None });
        let pace = committed["math"]["session"]["rounds_per_hour"]
            .as_str()
            .and_then(|pace| pace.parse::<u64>().ok())
            .expect("a numeric pace");
        assert!(pace <= bound, "{rate:?}: {pace} > {bound}");
        assert_ne!(pace, 3_600, "{rate:?}: the pace is unbounded");
    }
}

#[test]
fn reveal_floor_is_the_cadences_shortest_result() {
    let table = BoostedTable::new(&PROFILE);
    for rate in [Rate::Normal, Rate::Turbo] {
        let shortest = (4..=6)
            .flat_map(|cards| {
                Branch::ALL
                    .into_iter()
                    .filter_map(move |branch| schedule_at(rate, cards, branch))
            })
            .map(|schedule| schedule.result)
            .min()
            .expect("an offered rate has a cadence");
        assert_eq!(table.reveal_after_ms("", rate), shortest, "{rate:?}");
    }
    assert_eq!(table.reveal_after_ms("", Rate::Ultra), 0);
}
