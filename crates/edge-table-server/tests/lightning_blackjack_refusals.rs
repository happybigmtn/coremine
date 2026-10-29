//! LJ-02's refused DEAL retains its hidden offer, and chip selection keeps decision facts.
use craps_terminal::blackjack::rules::{Bet, Decision, Phase};
use craps_terminal::economy::{
    adapter::Wallet,
    clock::{ScriptedClock, UnixTime},
    journal::events::EconomicEvent,
    units::Cents,
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    game::GameRegistry,
    games::lightning_blackjack::book,
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const GAME: &str = "lightning-blackjack";
const MAIN: &str = "hand-1.main";
const GENESIS: i64 = 1_792_000_000;

fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

fn open(seed: [u8; 32]) -> (TableServer, Wallet, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger = must(LocalLedger::development(clock.clone(), seed));
    // The published seat exposes the same wallet the module will use, without a test-only
    // economy mutation or access to the module's hidden offer.
    let wallet = ledger
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("local ledger supplies its seat"))
        .wallet()
        .clone();
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    run(&mut server, Command::OpenTable { game: GAME.into() });
    run(&mut server, Command::SelectChip { value: 100 });
    run(
        &mut server,
        Command::Place {
            target: MAIN.into(),
            chips: 1,
        },
    );
    (server, wallet, clock)
}

fn run(server: &mut TableServer, command: Command) -> Value {
    let reply = server.execute("refusal", command).to_json();
    assert!(reply["ok"].is_object(), "{reply}");
    reply
}

fn fund(wallet: &Wallet, clock: &ScriptedClock) {
    must(wallet.economy_mut().donate(Cents(1_000_000_000)));
    // The economy's healthy close re-anchors the certificate to the donated capacity;
    // donation alone changes A5 capacity while A6 still reads the previous anchor.
    clock.advance(86_401);
    must(wallet.tick());
}

fn assert_hidden(value: &Value) {
    match value {
        Value::Object(fields) => {
            for (key, child) in fields {
                if matches!(
                    key.as_str(),
                    "offer" | "round_offer" | "quotes" | "consumed"
                ) {
                    assert!(child.is_null(), "private {key}: {value}");
                }
                assert_hidden(child);
            }
        }
        Value::Array(children) => {
            for child in children {
                assert_hidden(child);
            }
        }
        _ => {}
    }
}

#[test]
fn economic_refusal_keeps_the_original_offer_hidden_and_moves_no_money_or_carry() {
    let seed = [0x53; 32];
    let (_, mut twin_lightning) = book::configured(table_seed(&seed, DEVELOPMENT, GAME, 0));
    let expected = twin_lightning.pending_offer();
    let (mut server, wallet, clock) = open(seed);
    let balance = wallet.available();
    let carry = wallet.open_carry();
    let mark = wallet.economy().log().len();
    let refused = server
        .execute("refusal", Command::Commit { quote_id: None })
        .to_json();
    assert_eq!(refused["refused"]["rule"], "A5", "{refused}");
    // Codex a69806cd B2: the reply and the event carry the live limit the journal recorded.
    let journaled = wallet.economy().log()[mark..]
        .iter()
        .find_map(|envelope| match &envelope.event {
            EconomicEvent::Refused(refusal) => refusal.live_limit.map(|limit| limit.0),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("A5 journals its numeric live limit"));
    assert_eq!(
        refused["refused"]["live_limit"],
        json!(journaled),
        "{refused}"
    );
    let event = refused["events"]
        .as_array()
        .and_then(|events| events.iter().find(|event| event["kind"] == "refused"))
        .unwrap_or_else(|| unreachable!("refused event: {refused}"));
    assert_eq!(event["live_limit"], json!(journaled), "{event}");
    assert_hidden(&refused);
    assert_eq!(wallet.available(), balance);
    assert_eq!(wallet.open_carry(), carry);
    assert!(wallet.economy().state().books.is_empty());
    assert!(wallet.economy().log()[mark..]
        .iter()
        .all(|envelope| matches!(envelope.event, EconomicEvent::Refused(_))));

    fund(&wallet, &clock);
    let accepted = run(&mut server, Command::Commit { quote_id: None });
    let events = accepted["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("accepted event stream"));
    let acceptance = events
        .iter()
        .position(|event| event["kind"] == "accepted")
        .unwrap_or_else(|| unreachable!("accepted: {accepted}"));
    let publish = events
        .iter()
        .position(|event| event["kind"] == "game_state" && event["state"]["offer"].is_array())
        .unwrap_or_else(|| unreachable!("offer publication: {accepted}"));
    assert!(publish > acceptance);
    assert_eq!(events[publish]["state"]["offer"], json!(expected));
    for event in &events[..acceptance] {
        assert_hidden(event);
    }
    let first_card = events
        .iter()
        .position(|event| event["kind"] == "dealt")
        .unwrap_or_else(|| unreachable!("opening cards: {accepted}"));
    assert!(publish < first_card);
    assert!(events[..acceptance]
        .iter()
        .all(|event| event["kind"] != "dealt"));
}

#[test]
fn selecting_a_chip_mid_hand_preserves_native_disabled_decision_reasons() {
    let seed = (0..100_u8)
        .find_map(|counter| {
            let mut seed = [0x53; 32];
            seed[0] = counter;
            let (mut table, _) = book::configured(table_seed(&seed, DEVELOPMENT, GAME, 0));
            must(table.place(0, Bet::Main, 100));
            must(table.deal());
            must(table.reveal_opening());
            (table.phase == Phase::Player && table.can_decide(Decision::Split).is_err())
                .then_some(seed)
        })
        .unwrap_or_else(|| unreachable!("a player hand without a split"));
    let (mut server, wallet, clock) = open(seed);
    fund(&wallet, &clock);
    let dealt = run(&mut server, Command::Commit { quote_id: None });
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let disabled = dealt["state"]["game"]["unavailable"].clone();
    assert!(disabled["split"].is_string(), "{dealt}");
    let selected = run(&mut server, Command::SelectChip { value: 100 });
    assert_eq!(selected["state"]["game"]["unavailable"], disabled);
    assert_eq!(selected["state"]["offers"], dealt["state"]["offers"]);
    assert_eq!(selected["state"]["balance"], wallet.available().0);
}
