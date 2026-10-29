//! Ball draw's walking skeleton (seam S2): an agent buys cards the table generated, draws
//! them through the table seat on the local ledger, and the assertions are on the public
//! stream, the served snapshot and the economy's own journal.
mod support;

use craps_terminal::{
    economy::{
        clock::{ScriptedClock, UnixTime},
        units::Cents,
    },
    mega_ball::economy,
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        Admissibility, LedgerBackend,
    },
    protocol::{PublicEvent, Snapshot},
};
use serde_json::{json, Value};
use std::path::Path;
use support::{journal, journal_available, serve_with, state_dir, Client, Server};

/// The opt-in development house donation the journeys run with (CR-MB1, option 1): enough
/// house capacity that A1 to A5 admit a book of three 0.01 cards on the local ledger
/// (10,000,000.00 CMLOC), so the rule that binds a book of several cards is A6 alone.
pub const DONATION: i64 = 1_000_000_000;

fn admissibility(ledger: &LocalLedger, cards: usize) -> Admissibility {
    ledger
        .quote(
            DEVELOPMENT,
            &economy::request(cards, 1),
            &economy::bundle_rules(),
        )
        .unwrap_or_else(|e| unreachable!("quote: {e}"))
        .admissibility
}

/// Measured on the economy as authored (CR-MB1): at genesis capacity A1 refuses even one
/// 0.01 card; after the development donation A1 admits one, while a book of several cards
/// has no exact joint law, so A6 refuses it whatever the capacity.
#[test]
fn the_local_ledger_admits_a_card_only_when_funded_and_never_several() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let stock = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let Admissibility::Refused(refusal) = admissibility(&stock, 1) else {
        unreachable!("the stock ledger admitted a card")
    };
    assert_eq!(refusal.rule, "A1", "{refusal:?}");
    let funded = LocalLedger::development(clock, [7; 32])
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
        .unwrap_or_else(|e| unreachable!("funded ledger: {e}"));
    assert_eq!(admissibility(&funded, 1), Admissibility::Ok);
    for cards in [2, 3] {
        let Admissibility::Refused(refusal) = admissibility(&funded, cards) else {
            unreachable!("{cards} cards admitted")
        };
        assert_eq!(refusal.rule, "A6", "{cards} cards: {refusal:?}");
    }
}

const GAME: &str = "mega-ball";

fn kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .unwrap_or_else(|| unreachable!("events is an array: {events}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The snapshot rebuilt by folding the whole stream equals the one the server served.
fn assert_folds_to_served(client: &mut Client, served: &Value) {
    let reply = client.call("events", &json!({"since": 0}));
    let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
        .unwrap_or_else(|e| unreachable!("events decode: {e}: {reply}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        *served,
        "fold of {} events differs from the served snapshot",
        events.len()
    );
}

/// A server on the development ledger with the journey donation, and `options` besides.
fn funded(dir: &Path, options: &[&str]) -> Server {
    let donation = DONATION.to_string();
    let mut all = vec!["--house-donation", donation.as_str()];
    all.extend_from_slice(options);
    serve_with(dir, &all)
}

/// Calls `tool` and checks the fold of the stream against the served snapshot.
fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    assert_folds_to_served(client, &reply["state"]);
    reply
}

#[test]
fn an_agent_buys_a_card_draws_and_reads_its_settlement() {
    let dir = state_dir("mega-ball-journey");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);

    let tables = client.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|t| t["game"] == GAME))
        .cloned()
        .unwrap_or_else(|| unreachable!("listed: {tables}"));
    assert_eq!(listing["available"], true, "{listing}");

    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    // MB-30: the table announces its selected price right after opening.
    assert_eq!(kinds(&opened["events"]), ["table_opened", "chip_selected"]);
    assert_eq!(
        opened["state"]["table"]["chips"],
        json!([1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2500, 10000]),
        "the chips are the price ladder"
    );
    let start = journal_available(&dir);
    assert_eq!(opened["state"]["balance"], start);

    let chip = step(&mut client, "select_chip", &json!({"value": 1}));
    assert_eq!(chip["state"]["chip"], 1);

    let journal_before = std::fs::read(dir.join("journal.jsonl")).unwrap_or_default();
    let three = step(
        &mut client,
        "place",
        &json!({"target": "cards", "chips": 3}),
    );
    assert_eq!(three["refused"]["rule"], "A6", "{three}");
    assert_eq!(three["refused"]["reason"], "A6 Lundberg");
    assert!(three["state"].get("game").is_none(), "{three}");
    assert_eq!(three["state"]["book"], json!({}));

    let bought = step(
        &mut client,
        "place",
        &json!({"target": "cards", "chips": 1}),
    );
    assert!(bought["ok"].is_object(), "{bought}");
    assert_eq!(kinds(&bought["events"]), ["book_changed", "game_state"]);
    // MB-03 reshaped the public book by card (grill Q19).
    assert_eq!(bought["state"]["book"], json!({"card-1": 1}));
    assert_eq!(bought["state"]["total_bet"], 1);
    assert_eq!(bought["state"]["balance"], start - 1);
    let cards = bought["state"]["game"]["cards"].clone();
    let layouts = cards.as_array().cloned().unwrap_or_default();
    assert_eq!(layouts.len(), 1, "{cards}");
    assert_eq!(layouts[0]["id"], "card-1");
    assert_eq!(layouts[0]["numbers"].as_array().map(Vec::len), Some(25));
    assert_eq!(layouts[0]["numbers"][12], 0, "the free centre");
    assert_eq!(bought["state"]["game"]["price"], 1);
    assert_eq!(
        std::fs::read(dir.join("journal.jsonl")).unwrap_or_default(),
        journal_before,
        "buying reserves; a refusal and a purchase write nothing"
    );

    let quoted = client.call("quote", &json!({}));
    let quote = &quoted["ok"]["quote"];
    assert_eq!(quote["stake"], 1, "{quoted}");
    assert_eq!(quote["admissibility"], json!({"ok": true}));
    let quote_id = quote["quote_id"].as_str().unwrap_or_default().to_owned();

    let committed = step(&mut client, "commit", &json!({"quote_id": quote_id}));
    assert!(committed["ok"].is_object(), "{committed}");
    assert_eq!(
        kinds(&committed["events"]),
        [
            "committed",
            "accepted",
            "outcome_determined",
            "game_state",
            "settled",
            "credited"
        ],
        "grill Q62: the outcome, then the draw facts, then the money"
    );
    let accepted = &committed["events"][1];
    assert_eq!(accepted["quote_id"], quote_id.as_str());
    assert_eq!(accepted["stake"], 1);
    let outcome = &committed["events"][2]["outcome"];
    assert_eq!(
        outcome["balls"].as_array().map(Vec::len),
        Some(20),
        "{outcome}"
    );
    // MB-05 (CR-MB6): the gilt balls, the compact outcome and returns by card ID, a card that
    // returned nothing omitted (spec "A draw's steps", grill Q64).
    let bonus = outcome["gilt"].as_array().cloned().unwrap_or_default();
    assert!((1..=2).contains(&bonus.len()), "{outcome}");
    assert!(bonus
        .iter()
        .all(|ball| ball["multiplier"].as_i64() >= Some(5)));
    let gross = committed["events"][4]["gross"].as_i64().unwrap_or(-1);
    let returns = if gross > 0 {
        json!({"card-1": gross})
    } else {
        json!({})
    };
    assert_eq!(committed["events"][2]["returns"], returns);
    assert_eq!(committed["events"][4]["net"], gross - 1);
    let journal = journal_available(&dir);
    assert_eq!(committed["events"][5]["balance"], journal);
    assert_eq!(journal, start - 1 + gross, "the balance is the journal's");
    assert_eq!(committed["state"]["balance"], journal);
    assert_eq!(committed["state"]["book"], json!({}));
    assert!(server.log().contains("listening"));
}

/// Lowercase hex, as the seed file and the transcript's digests are written.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// A fixed development seed written beside `dir` (never inside a state directory), for
/// journeys that rebuild the ledger.
fn seed_file(dir: &Path, byte: u8) -> (std::path::PathBuf, [u8; 32]) {
    let seed = [byte; 32];
    let path = dir.with_extension("seed");
    std::fs::write(&path, hex(&seed)).unwrap_or_else(|e| unreachable!("seed file: {e}"));
    (path, seed)
}

/// Buys `count` one-cent cards and commits them, returning the commit reply.
fn buy_and_draw(client: &mut Client, count: u32) -> (Value, Value) {
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 1}));
    let bought = client.call("place", &json!({"target": "cards", "chips": count}));
    assert!(bought["ok"].is_object(), "{bought}");
    let cards = bought["state"]["game"]["cards"].clone();
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    (cards, committed)
}

/// The cards of a `state.game.cards` value, as the rule crate's own type.
fn layouts(cards: &Value) -> Vec<craps_terminal::mega_ball::rules::Card> {
    cards
        .as_array()
        .into_iter()
        .flatten()
        .map(|card| {
            serde_json::from_value::<[u8; 25]>(card["numbers"].clone())
                .unwrap_or_else(|e| unreachable!("layouts {cards}: {e}"))
        })
        .map(|numbers| craps_terminal::mega_ball::rules::Card { numbers })
        .collect()
}

/// The transcript header's genesis and donation.
fn header(dir: &Path) -> edge_table_server::transcript::Header {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    edge_table_server::transcript::parse(&text)
        .unwrap_or_else(|e| unreachable!("transcript: {e}"))
        .0
}

#[test]
fn the_draws_journal_is_what_a_direct_wallet_play_writes() {
    use craps_terminal::economy::{adapter::NativePlay, run_draw::NativeInputs};
    let dir = state_dir("mega-ball-twin");
    let (seed_path, seed) = seed_file(&dir, 0x5b);
    let server = funded(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    let (cards, _) = buy_and_draw(&mut client, 1);
    let served = journal(&dir).0;
    drop(client);
    drop(server);

    let header = header(&dir);
    assert_eq!(header.house_donation, Some(DONATION));
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let twin = LocalLedger::development(clock, seed)
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
        .unwrap_or_else(|e| unreachable!("twin: {e}"));
    let genesis = twin.journal().len();
    let seat = twin
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("the local ledger seats"));
    let played = seat
        .wallet()
        .play_recoverable(
            economy::request(1, 1),
            NativeInputs::MegaCards(layouts(&cards)),
        )
        .unwrap_or_else(|e| unreachable!("direct play: {e}"));
    assert!(matches!(played, NativePlay::Settled(_)), "{played:?}");
    let events = |envelopes: &[craps_terminal::economy::journal::events::Envelope]| -> Vec<Value> {
        envelopes[genesis..]
            .iter()
            .map(|envelope| serde_json::to_value(&envelope.event).unwrap_or_default())
            .collect()
    };
    let direct = events(&twin.journal());
    assert!(!direct.is_empty());
    assert_eq!(events(&served), direct, "the round's journal");
}

#[test]
fn one_seed_gives_two_servers_the_same_cards_and_draw_and_reopening_new_cards() {
    use craps_terminal::mega_ball::rules::Generator;
    use edge_table_server::seat::table_seed;
    let mut draws = Vec::new();
    let mut servers = Vec::new();
    for name in ["mega-ball-seed-a", "mega-ball-seed-b"] {
        let dir = state_dir(name);
        let (seed_path, seed) = seed_file(&dir, 0x2c);
        let server = funded(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let mut client = Client::connect(&server);
        let (cards, committed) = buy_and_draw(&mut client, 1);
        draws.push((cards, committed["events"][2]["outcome"].clone(), seed));
        servers.push((server, client));
    }
    assert_eq!(draws[0].0, draws[1].0, "the same cards");
    assert_eq!(draws[0].1, draws[1].1, "the same draw");

    // Table chance is public in its derivation: generation 0 of the development identity at
    // this game generated the first opening's cards.
    let seed = draws[0].2;
    let rebuilt = Generator::new(table_seed(&seed, DEVELOPMENT, GAME, 0)).card();
    assert_eq!(layouts(&draws[0].0), vec![rebuilt]);

    // Reopening takes the next generation: new cards.
    let (_, client) = &mut servers[0];
    client.call("open_table", &json!({"game": GAME}));
    // A table opens at 0.20 (grill Q22, MB-03); the ledger admits one card at 0.01.
    client.call("select_chip", &json!({"value": 1}));
    let again = client.call("place", &json!({"target": "cards", "chips": 1}));
    let reopened = again["state"]["game"]["cards"].clone();
    assert_ne!(reopened, draws[0].0, "a reopened table deals new cards");
    let next = Generator::new(table_seed(&seed, DEVELOPMENT, GAME, 1)).card();
    assert_eq!(layouts(&reopened), vec![next]);
}

#[test]
fn no_seed_appears_in_the_transcript_state_files_log_or_debug() {
    use edge_table_server::seat::{table_seed, ChanceRoot};
    let dir = state_dir("mega-ball-leaks");
    let (seed_path, seed) = seed_file(&dir, 0x9d);
    let server = funded(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    buy_and_draw(&mut client, 1);
    client.call("open_table", &json!({"game": GAME}));
    client.call("place", &json!({"target": "cards", "chips": 1}));
    let log = server.log();
    drop(client);
    drop(server);

    let mut secrets = vec![hex(&seed)];
    for generation in 0..4 {
        let derived = table_seed(&seed, DEVELOPMENT, GAME, generation);
        secrets.push(derived.to_string());
        secrets.push(format!("{derived:x}"));
        secrets.push(format!("{derived:016x}"));
    }
    let mut texts = vec![("log".to_owned(), log)];
    let mut pending = vec![dir.clone()];
    while let Some(path) = pending.pop() {
        for entry in std::fs::read_dir(&path).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap_or_default();
                texts.push((
                    path.display().to_string(),
                    String::from_utf8_lossy(&bytes).to_lowercase(),
                ));
            }
        }
    }
    assert!(texts
        .iter()
        .any(|(name, _)| name.ends_with("transcript.jsonl")));
    let root = ChanceRoot::new(seed);
    texts.push(("debug".into(), format!("{root:?}")));
    let ledger = LocalLedger::development(ScriptedClock::at(UnixTime(1_792_000_000)), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    texts.push((
        "ledger seat debug".into(),
        format!("{:?}", ledger.seat(DEVELOPMENT)),
    ));
    for (name, text) in &texts {
        for secret in &secrets {
            assert!(
                !text.contains(secret.as_str()),
                "{name} holds a seed ({secret})"
            );
        }
    }
}

#[test]
fn a_purchase_above_the_round_stake_is_refused_as_a_value_and_writes_nothing() {
    let dir = state_dir("mega-ball-round-stake");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    step(&mut client, "select_chip", &json!({"value": 10_000}));
    let before = journal(&dir).0.len();
    let refused = step(
        &mut client,
        "place",
        &json!({"target": "cards", "chips": 101}),
    );
    assert!(refused.get("ok").is_none(), "{refused}");
    assert_eq!(refused["refused"]["rule"], "table_limit", "{refused}");
    assert_eq!(
        refused["refused"]["reason"],
        "Round stake limit 10000 CMLOC reached — shared 500k CMLOC cap",
        "the crate's round stake message, restated in the table's unit (MB-03)"
    );
    assert_eq!(refused["refused"]["live_limit"], 1_000_000);
    assert_eq!(kinds(&refused["events"]), ["refused"]);
    assert_eq!(refused["state"]["book"], json!({}));
    assert!(refused["state"].get("game").is_none());
    assert_eq!(journal(&dir).0.len(), before, "nothing is journaled");
}

#[test]
fn the_transcript_replays_to_the_same_snapshot_and_journal() {
    use edge_table_server::{
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };
    let dir = state_dir("mega-ball-replay");
    let (seed_path, seed) = seed_file(&dir, 0x41);
    let server = funded(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 1}));
    // A refused purchase, a purchase taken back two ways, then the card that is drawn.
    for (tool, arguments) in [
        ("place", json!({"target": "cards", "chips": 3})),
        ("place", json!({"target": "cards", "chips": 1})),
        ("place", json!({"target": "cards", "chips": 1})),
        ("undo", json!({})),
        ("place", json!({"target": "cards", "chips": 1})),
        ("remove", json!({"target": "cards"})),
        ("place", json!({"target": "cards", "chips": 1})),
        ("quote", json!({})),
    ] {
        client.call(tool, &arguments);
    }
    let served = client.call("commit", &json!({}))["state"].clone();
    drop(client);
    drop(server);

    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (header, records) =
        transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let mut ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    if let Some(amount) = header.house_donation {
        ledger = ledger
            .with_house_donation(Cents(amount))
            .unwrap_or_else(|e| unreachable!("donation: {e}"));
    }
    let seated = ledger
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("seat: {e}"));
    let journal_handle = ledger.journal_handle();
    let mut replayed = TableServer::new(
        Box::new(seated),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    transcript::replay(&records, &mut replayed, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(
        journal_handle.envelopes(),
        journal(&dir).0,
        "the same journal"
    );
    let snapshot = serde_json::to_value(replayed.snapshot()).unwrap_or_default();
    assert_eq!(snapshot, served, "the same snapshot");
    assert!(snapshot["history"][0]["balls"].is_array(), "{snapshot}");
}
