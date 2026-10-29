//! Meridian Dragon Tiger's walking skeleton (DT-02) through the Table Server's own interface:
//! open, quote, commit and recovery on the local ledger, asserted on the public stream, the
//! served snapshot and the economy's journal; the hidden-state probe rebuilds the shoe with the
//! rule crate's own constructor from the published table-chance derivation.
use craps_terminal::baccarat::rules::Card;
use craps_terminal::{
    dragon_tiger::rules::{settle_book, Bet, Round, Table},
    economy::{
        clock::{Clock, ScriptedClock, UnixTime},
        quote::shoe::ShoeState,
    },
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    cards::{CardFamily, ShoeView},
    game::GameRegistry,
    protocol::{PublicEvent, Snapshot},
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const GAME: &str = "dragon-tiger";
const NOW: i64 = 1_792_000_000;
const SEED: [u8; 32] = [0x2d; 32];
const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;

struct RoundHarness {
    server: TableServer,
    journal: JournalHandle,
}

fn identity() -> Identity {
    Identity {
        id: DEVELOPMENT,
        name: "dev".into(),
        label: "agent".into(),
    }
}

fn table_with(clock: impl Clock + Clone + 'static, seed: [u8; 32]) -> RoundHarness {
    let ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        identity(),
        Box::new(clock),
    );
    RoundHarness { server, journal }
}

fn table() -> RoundHarness {
    table_with(ScriptedClock::at(UnixTime(NOW)), SEED)
}

fn run(t: &mut RoundHarness, command: Command) -> Value {
    let reply = t.server.execute("test", command).to_json();
    let events = t
        .server
        .execute("test", Command::Events { since: Some(0) })
        .to_json();
    let events: Vec<PublicEvent> = serde_json::from_value(events["events"].clone())
        .unwrap_or_else(|e| unreachable!("events: {e}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        serde_json::to_value(t.server.snapshot()).unwrap_or_default(),
        "the fold equals the served snapshot"
    );
    reply
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn open(t: &mut RoundHarness) -> Value {
    run(t, Command::OpenTable { game: GAME.into() })
}

fn place(t: &mut RoundHarness, target: &str, chips: u32) -> Value {
    run(
        t,
        Command::Place {
            target: target.into(),
            chips,
        },
    )
}

fn commit(t: &mut RoundHarness) -> Value {
    run(t, Command::Commit { quote_id: None })
}

fn view(value: &Value) -> ShoeView {
    serde_json::from_value(value.clone()).unwrap_or_else(|e| unreachable!("view {value}: {e}"))
}

fn fresh_view() -> Value {
    serde_json::to_value(FAMILY.unseen(&ShoeState::fresh(8))).unwrap_or_default()
}

#[test]
fn the_table_is_listed_open_with_the_shared_shoe_reason() {
    let mut t = table();
    let tables = run(&mut t, Command::ListTables);
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|all| all.iter().find(|row| row["game"] == GAME))
        .cloned()
        .unwrap_or_default();
    assert_eq!(listing["name"], "Meridian Dragon Tiger", "{listing}");
    assert_eq!(listing["available"], true, "{listing}");
    for offer in ["projection", "runs"] {
        assert_eq!(listing[offer]["available"], false, "{listing}");
        assert_eq!(
            listing[offer]["reason"], "Runs unavailable · rounds share a shoe",
            "{listing}"
        );
    }
}

#[test]
fn opening_reports_the_unit_the_roster_and_a_fresh_shoe() {
    let mut t = table();
    let opened = open(&mut t);
    assert_eq!(
        kinds(&opened),
        ["table_opened", "shoe", "game_state"],
        "{opened}"
    );
    let info = &opened["events"][0]["table"];
    assert_eq!(info["name"], "Meridian Dragon Tiger");
    assert_eq!(info["unit"]["atomic_per_unit"], 100);
    assert_eq!(
        info["chips"],
        json!([50, 100, 200, 500, 2500, 10000, 50000])
    );
    assert_eq!(info["limits"]["stake_quantum"], 50);
    assert_eq!(info["roster"]["targets"], 4);
    assert_eq!(info["roster"]["artifact"], "dragon-tiger-roster.json");
    let shoe = view(&opened["events"][1]["view"]);
    assert_eq!(
        (
            shoe.decks,
            shoe.remaining,
            shoe.dealt,
            shoe.burned,
            shoe.shoe
        ),
        (8, 416, 0, 0, 1)
    );
    assert_eq!(shoe.burn_card, None);
    assert!(!shoe.cut_reached);
    assert_eq!(
        serde_json::to_value(&shoe.unseen).unwrap_or_default(),
        fresh_view()
    );
    assert_eq!(opened["state"]["shoe"]["remaining"], 416);
}

/// The crate card of a served public card.
fn card(value: &Value) -> Card {
    let card: edge_table_server::cards::PublicCard =
        serde_json::from_value(value.clone()).unwrap_or_else(|e| unreachable!("card {value}: {e}"));
    Card {
        rank: card.rank.number(),
        suit: FAMILY.suit_index(card.suit),
    }
}

/// The journal's available balance of the development player.
fn journal_available(t: &RoundHarness) -> i64 {
    use craps_terminal::economy::journal::events::EconomicEvent;
    let envelopes = t.journal.envelopes();
    let account = envelopes
        .iter()
        .find_map(|e| match &e.event {
            EconomicEvent::Deposited(transfer) => Some(transfer.account),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("no account"));
    let genesis = craps_terminal::economy::journal::ledger::Genesis::recorded(
        &envelopes,
        craps_terminal::economy::quote::policy::Profile::Testnet,
        craps_terminal::economy::units::AtomicPerChip::CENTS,
    )
    .unwrap_or_else(|| unreachable!("genesis"));
    let journal = craps_terminal::economy::journal::Journal::replay(genesis, &envelopes);
    journal.state().accounts[&account].available.0
}

/// The private shoe of the identity's first opening, rebuilt with the crate's constructor
/// from the published table-chance derivation (ADR 0003, DT-0001).
fn rebuilt(seed: [u8; 32]) -> Table {
    Table::new(table_seed(&seed, DEVELOPMENT, GAME, 0))
}

fn compose_mixed_book(t: &mut RoundHarness) -> (i64, i64, i64) {
    open(t);
    let start = t.server.snapshot().balance;
    assert_eq!(start, journal_available(t));
    // The chip the served snapshot names is the chip a placement uses.
    let chip = t.server.snapshot().chip.unwrap_or_default();
    let placed = place(t, "dragon", 2);
    assert_eq!(
        placed["state"]["book"],
        json!({"dragon": 2 * chip}),
        "{placed}"
    );
    place(t, "tie", 1);
    place(t, "suited_tie", 1);
    let staked = 4 * chip;
    (start, chip, staked)
}

#[test]
fn a_hand_deals_dragon_then_tiger_and_settles_every_target() {
    let mut t = table();
    let (start, chip, staked) = compose_mixed_book(&mut t);
    let quoted = run(&mut t, Command::Quote);
    assert_eq!(quoted["ok"]["quote"]["stake"], staked, "{quoted}");
    let committed = commit(&mut t);
    assert_eq!(
        kinds(&committed),
        [
            "committed",
            "accepted",
            "dealt",
            "turned",
            "dealt",
            "turned",
            "outcome_determined",
            "settled",
            "credited",
            "shoe",
            "game_state"
        ],
        "{committed}"
    );
    let events: Vec<Value> = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] != "dealt")
        .cloned()
        .collect();
    assert_eq!(events[1]["quote_id"], quoted["ok"]["quote"]["quote_id"]);
    assert_eq!(
        (events[2]["spot"].as_str(), events[3]["spot"].as_str()),
        (Some("dragon"), Some("tiger"))
    );
    let at = events[0]["at"].as_u64().unwrap_or_default();
    let stamps: Vec<u64> = [2, 3, 4, 7]
        .iter()
        .map(|i| events[*i]["reveal_at"].as_u64().unwrap_or_default())
        .collect();
    assert!(
        stamps[0] >= at && stamps.windows(2).all(|w| w[0] <= w[1]),
        "{stamps:?}"
    );

    // The probe: Dragon is the shoe's last card and Tiger the one before.
    let round = Round {
        dragon: card(&events[2]["card"]),
        tiger: card(&events[3]["card"]),
    };
    let expected = rebuilt(SEED)
        .prepare_continuation()
        .unwrap_or_else(|e| unreachable!("stage: {e}"))
        .round();
    assert_eq!(round, expected);

    let outcome = &events[4]["outcome"];
    assert_eq!(
        (outcome["shoe"].as_u64(), outcome["hand"].as_u64()),
        (Some(1), Some(1))
    );
    assert_eq!(outcome["dragon"], events[2]["card"]);
    assert_eq!(outcome["tiger"], events[3]["card"]);
    let book = BTreeMap::from([
        (Bet::Dragon, 2 * chip),
        (Bet::Tie, chip),
        (Bet::SuitedTie, chip),
    ]);
    let rows = settle_book(&book, round).unwrap_or_else(|e| unreachable!("settle: {e}"));
    let gross: i64 = rows.iter().map(|row| row.gross).sum();
    assert_eq!(
        outcome["total"],
        json!({"stake": staked, "gross": gross, "net": gross - staked})
    );
    for row in &rows {
        let id = serde_json::to_value(row.bet).unwrap_or_default();
        assert_eq!(
            events[4]["returns"][id.as_str().unwrap_or_default()],
            row.gross
        );
    }
    assert_eq!(events[5]["gross"], gross, "the economy's settled gross");
    assert_eq!(events[5]["net"], gross - staked);
    let balance = journal_available(&t);
    assert_eq!(events[6]["balance"], balance);
    assert_eq!(balance, start - staked + gross);
    let shoe = view(&events[7]["view"]);
    assert_eq!((shoe.shoe, shoe.dealt, shoe.remaining), (1, 2, 414));
    assert!(!shoe.cut_reached);
    let state = &committed["state"];
    assert_eq!(state["cards"]["dragon"][0], events[2]["card"]);
    assert_eq!(state["history"][0], *outcome);
    assert_eq!(state["last_net"], gross - staked);
    assert_eq!(state["book"], json!({}));
    // The snapshot's game state is the next hand's compose disclosures (DT-04).
    assert_eq!(
        state["game"]["compose"]["legs"]["suited_tie"]["code"],
        "remaining_shoe_law_open"
    );
}
