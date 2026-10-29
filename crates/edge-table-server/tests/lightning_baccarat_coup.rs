//! The walking skeleton of this table (LB-02): an agent opens it over MCP on the local
//! ledger, composes a book, quotes it with its 20% fee, deals a coup through the table seat
//! and reads every public fact. Assertions are on the public stream, the served snapshot
//! and the economy's own journal.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use std::path::Path;
use support::{journal_available, serve_with, state_dir, Client, Server};

const GAME: &str = "lightning-baccarat";

/// A server on the stock development ledger. Measured on the economy as authored: it admits
/// Player, Banker and the Pairs at 1.00, while Tie is unpriced and quoted at the table's
/// round cap (500,000.00 profit), which A1 refuses at stock capacity (and A5 with a
/// donation); see `a_tie_book_is_refused_as_a_value_and_the_book_stays`.
fn funded(dir: &Path, options: &[&str]) -> Server {
    serve_with(dir, options)
}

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

fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    assert_folds_to_served(client, &reply["state"]);
    reply
}

#[test]
fn the_table_is_listed_open_with_the_shared_shoe_runs_line_and_opens_with_its_chips() {
    let dir = state_dir("lightning-baccarat-open");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    let tables = client.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|t| t["game"] == GAME))
        .cloned()
        .unwrap_or_else(|| unreachable!("listed: {tables}"));
    assert_eq!(listing["available"], true, "{listing}");
    assert_eq!(
        listing["runs"]["reason"],
        "Runs unavailable · rounds share a shoe"
    );
    assert_eq!(listing["projection"]["available"], false);

    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    assert_eq!(
        kinds(&opened["events"]),
        ["table_opened", "shoe", "game_state"],
        "{opened}"
    );
    let view = &opened["state"]["shoe"];
    assert_eq!(view["shoe"], 1);
    assert_eq!(view["decks"], 8);
    assert_eq!(view["cut_reached"], false);
    // The indicator is seen and the face-down burns are not: 416 cards, less the indicator
    // and its burns, remain, and the unseen composition counts the burns.
    let remaining = view["remaining"].as_u64().unwrap_or_default();
    let burned = view["burned"].as_u64().unwrap_or_default();
    assert_eq!(view["dealt"], 1);
    assert!((1..=10).contains(&burned), "{view}");
    assert_eq!(remaining + burned + 1, 416);
    let unseen: u64 = view["unseen"]
        .as_object()
        .into_iter()
        .flat_map(|ranks| ranks.values())
        .flat_map(|suits| suits.as_object().into_iter().flat_map(|s| s.values()))
        .filter_map(Value::as_u64)
        .sum();
    assert_eq!(unseen, remaining + burned);
    // The indicator's face is public (Q22; Codex e62b2fd9): it is the one card of the fresh
    // decks the unseen composition lacks, and its rank says how many cards were burned.
    let burn = &view["burn_card"];
    let (rank, suit) = (
        burn["rank"].as_str().unwrap_or_default(),
        burn["suit"].as_str().unwrap_or_default(),
    );
    assert_eq!(view["unseen"][rank][suit], 7, "{view}");
    let value = match rank {
        "A" => 1,
        "10" | "J" | "Q" | "K" => 10,
        digit => digit
            .parse::<u64>()
            .unwrap_or_else(|_| unreachable!("rank {view}")),
    };
    assert_eq!(
        burned, value,
        "the indicator's rank burns that many: {view}"
    );
    // The game state also carries the shoe's roads (LB-11), empty at an opened table, and
    // the table notes' figures (LB-12, tests/lightning_baccarat_notes.rs).
    assert_eq!(opened["state"]["game"]["charged"], json!([]));
    assert_eq!(opened["state"]["game"]["late_shoe"], false);
    assert_eq!(opened["state"]["game"]["roads"]["shoe_counts"]["coups"], 0);
    let table = &opened["state"]["table"];
    assert_eq!(
        table["chips"],
        json!([100, 200, 500, 2_500, 10_000, 50_000, 100_000])
    );
    // Player 2,000 + Banker 2,000 + Tie 250 + each Pair 500 CHIP, in cents.
    assert_eq!(
        table["limits"],
        json!({"stake_quantum": 100, "table_limit": 525_000})
    );
    assert_eq!(table["roster"]["targets"], 5);
    assert_eq!(
        table["roster"]["artifact"],
        "artifacts/lightning-baccarat-roster.json"
    );
    assert_eq!(opened["state"]["balance"], journal_available(&dir));
}

/// Opens the table and places 1.00 on each of `targets`.
fn place_book(client: &mut Client, targets: &[&str]) -> Value {
    step(client, "open_table", &json!({"game": GAME}));
    step(client, "select_chip", &json!({"value": 100}));
    let mut last = Value::Null;
    for target in targets {
        last = step(client, "place", &json!({"target": target, "chips": 1}));
        assert!(last["ok"].is_object(), "{last}");
    }
    last
}

#[test]
#[expect(clippy::too_many_lines, reason = "the journey reads best in order")]
fn an_agent_places_quotes_and_deals_a_coup_and_reads_every_public_fact() {
    let dir = state_dir("lightning-baccarat-journey");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    let start = journal_available(&dir);
    let placed = place_book(&mut client, &["player", "banker", "player_pair"]);
    assert_eq!(
        placed["state"]["book"],
        json!({"player": 100, "banker": 100, "player_pair": 100})
    );
    // Each 1.00 carries its 0.20 fee.
    assert_eq!(placed["state"]["balance"], start - 360);

    let quoted = client.call("quote", &json!({}));
    let quote = &quoted["ok"]["quote"];
    assert_eq!(quote["stake"], 300, "{quoted}");
    assert_eq!(quote["fees"], 60, "fees are a fifth of the stakes");
    assert_eq!(quote["admissibility"], json!({"ok": true}), "{quoted}");
    let quote_id = quote["quote_id"].as_str().unwrap_or_default().to_owned();

    let committed = step(&mut client, "commit", &json!({"quote_id": quote_id}));
    assert!(committed["ok"].is_object(), "{committed}");
    let events: Vec<Value> = committed["events"].as_array().cloned().unwrap_or_default();
    let kinds = kinds(&committed["events"]);
    let cards = kinds.iter().filter(|kind| *kind == "dealt").count();
    assert!((4..=6).contains(&cards), "{kinds:?}");
    let mut expected = vec!["committed", "accepted", "game_state"];
    expected.extend(std::iter::repeat_n("dealt", 4));
    expected.extend(std::iter::repeat_n("turned", 4));
    expected.extend(std::iter::repeat_n(["dealt", "turned"], cards - 4).flatten());
    expected.extend([
        "outcome_determined",
        "settled",
        "credited",
        "shoe",
        "game_state",
    ]);
    assert_eq!(kinds, expected);
    let of = |kind: &str| -> Vec<&Value> {
        events
            .iter()
            .filter(|event| event["kind"] == kind)
            .collect()
    };
    let one = |kind: &str| -> Value {
        of(kind)
            .first()
            .map(|event| (*event).clone())
            .unwrap_or_default()
    };
    let at = events[0]["at"].as_u64().unwrap_or_default();
    let accepted = one("accepted");
    assert_eq!(accepted["quote_id"], quote_id.as_str());
    assert_eq!(accepted["stake"], 300);
    assert_eq!(accepted["fees"], 60);

    let state = &events[2]["state"];
    let charged = state["charged"].as_array().cloned().unwrap_or_default();
    assert!((1..=5).contains(&charged.len()), "{state}");
    assert!(charged.iter().all(|lit| {
        [2, 3, 4, 5, 8].contains(&lit["charge"].as_i64().unwrap_or(0))
            && lit["card"]["rank"].is_string()
            && lit["card"]["suit"].is_string()
    }));
    assert_eq!(state["late_shoe"], false);

    let determined = one("outcome_determined");
    let outcome = &determined["outcome"];
    for field in [
        "shoe", "coup", "player", "banker", "totals", "winner", "natural", "charged", "arcs",
        "charges",
    ] {
        assert!(!outcome[field].is_null(), "{field} in {outcome}");
    }
    assert_eq!(outcome["shoe"], 1);
    assert_eq!(outcome["coup"], 1);
    assert_eq!(outcome["charged"], state["charged"]);
    let cards = outcome["player"].as_array().map_or(0, Vec::len)
        + outcome["banker"].as_array().map_or(0, Vec::len);
    assert!((4..=6).contains(&cards), "{outcome}");
    assert!(["player", "banker", "tie"].contains(&outcome["winner"].as_str().unwrap_or("")));
    assert_eq!(
        outcome["charges"]
            .as_object()
            .map(|charges| charges.keys().cloned().collect::<Vec<_>>()),
        Some(
            ["banker", "banker_pair", "player", "player_pair", "tie"]
                .map(String::from)
                .to_vec()
        )
    );
    let returns = &determined["returns"];
    let gross: i64 = ["player", "banker", "player_pair"]
        .iter()
        .map(|t| returns[t].as_i64().unwrap_or(-1))
        .sum();
    assert_eq!(one("settled")["gross"], gross);
    assert_eq!(one("settled")["net"], gross - 360);

    // The cards land face down in deal order (P, B, P, B, then the thirds) and each is
    // turned to the face the outcome shows.
    let spots: Vec<(String, u64)> = of("dealt")
        .iter()
        .map(|e| {
            (
                e["spot"].as_str().unwrap_or_default().to_owned(),
                e["index"].as_u64().unwrap_or(9),
            )
        })
        .collect();
    let mut order = vec![
        ("player".to_owned(), 0),
        ("banker".to_owned(), 0),
        ("player".to_owned(), 1),
        ("banker".to_owned(), 1),
    ];
    for spot in ["player", "banker"] {
        if outcome[spot].as_array().map_or(0, Vec::len) == 3 {
            order.push((spot.to_owned(), 2));
        }
    }
    assert_eq!(spots, order);
    assert!(of("dealt").iter().all(|e| e["card"].is_null()), "face down");
    for turned in of("turned") {
        let spot = turned["spot"].as_str().unwrap_or_default();
        let index = turned["index"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .unwrap_or(9);
        assert_eq!(turned["card"], outcome[spot][index], "{turned}");
    }

    // Offsets: the charges, the cards, the result, then collection, never decreasing.
    let stamps: Vec<u64> = events[2..]
        .iter()
        .filter_map(|event| event["reveal_at"].as_u64())
        .collect();
    assert!(stamps.first().is_some_and(|first| *first >= at));
    assert!(stamps.windows(2).all(|w| w[0] <= w[1]), "{stamps:?}");
    assert_eq!(
        events.last().map(|e| e["state"]["charged"].clone()),
        Some(json!([]))
    );
    let shoe = one("shoe");
    assert_eq!(shoe["view"]["shoe"], 1);
    assert_eq!(committed["state"]["shoe"], shoe["view"]);
    assert_eq!(
        committed["state"]["cards"]["player"], outcome["player"],
        "the snapshot holds the coup's cards"
    );

    let journal = journal_available(&dir);
    assert_eq!(journal, start - 360 + gross, "the balance is the journal's");
    assert_eq!(one("credited")["balance"], journal);
    assert_eq!(committed["state"]["balance"], journal);
    assert_eq!(committed["state"]["book"], json!({}));
    assert_eq!(committed["state"]["game"]["charged"], json!([]));

    let stats = client.call("statistics", &json!({}));
    let stats = &stats["ok"]["statistics"];
    assert_eq!(stats["coups"], 1, "{stats}");
    let wins = &stats["wins"];
    let won = |side: &str| wins[side].as_i64().unwrap_or(-1);
    assert_eq!(won("player") + won("banker") + won("tie"), 1, "{stats}");
    assert_eq!(won(outcome["winner"].as_str().unwrap_or("")), 1, "{stats}");
}

#[test]
fn a_tie_book_is_refused_as_a_value_and_the_book_stays() {
    let dir = state_dir("lightning-baccarat-tie");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    let placed = place_book(&mut client, &["player", "tie"]);
    let before = support::journal(&dir).0.len();
    let available = journal_available(&dir);
    let refused = step(&mut client, "commit", &json!({}));
    assert!(refused.get("ok").is_none(), "{refused}");
    assert_eq!(refused["refused"]["rule"], "A1", "{refused}");
    assert_eq!(kinds(&refused["events"]), ["committed", "refused"]);
    assert_eq!(refused["state"]["book"], placed["state"]["book"]);
    assert_eq!(refused["state"]["phase"], "open");
    // The economy records its refusal and nothing else: no money moves.
    let after = support::journal(&dir).0;
    let written: Vec<Value> = after[before..]
        .iter()
        .map(|envelope| serde_json::to_value(&envelope.event).unwrap_or_default())
        .collect();
    assert_eq!(written.len(), 1, "{written:?}");
    assert!(written[0].to_string().contains("A1"), "{written:?}");
    assert_eq!(journal_available(&dir), available, "no money moved");
    // Bets reopen: the Tie comes off and the rest deals.
    assert!(step(&mut client, "remove", &json!({"target": "tie"}))["ok"].is_object());
    let dealt = step(&mut client, "commit", &json!({}));
    assert!(dealt["ok"].is_object(), "{dealt}");
}

/// Lowercase hex, as the seed file is written.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// A fixed development seed written beside `dir` (never inside a state directory).
fn seed_file(dir: &Path, byte: u8) -> (std::path::PathBuf, [u8; 32]) {
    let seed = [byte; 32];
    let path = dir.with_extension("seed");
    std::fs::write(&path, hex(&seed)).unwrap_or_else(|e| unreachable!("seed file: {e}"));
    (path, seed)
}

/// Opens the table, places Player and Player Pair and deals; the commit reply.
fn deal_one(client: &mut Client) -> Value {
    place_book(client, &["player", "player_pair"]);
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    committed
}

fn outcome_of(committed: &Value) -> Value {
    committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "outcome_determined")
        .map_or_else(
            || unreachable!("an outcome: {committed}"),
            |event| event["outcome"].clone(),
        )
}

#[test]
fn one_seed_gives_two_servers_the_same_shoe_and_charges_and_the_rebuilt_table_deals_them() {
    use craps_terminal::boosted_baccarat::rules::Table;
    use craps_terminal::lightning_baccarat::rules::RULES;
    use edge_table_server::{
        backend::local::DEVELOPMENT, games::lightning_baccarat::shoe::FAMILY, seat::table_seed,
    };
    let mut coups = Vec::new();
    let mut servers = Vec::new();
    for name in ["lightning-baccarat-seed-a", "lightning-baccarat-seed-b"] {
        let dir = state_dir(name);
        let (seed_path, seed) = seed_file(&dir, 0x3e);
        let server = funded(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let mut client = Client::connect(&server);
        let committed = deal_one(&mut client);
        coups.push((
            outcome_of(&committed),
            committed["state"]["shoe"].clone(),
            seed,
        ));
        servers.push((server, client));
    }
    assert_eq!(coups[0].0, coups[1].0, "the same cards and charges");
    assert_eq!(coups[0].1, coups[1].1, "the same shoe");

    // Table chance is public in its derivation: generation 0 of the development identity at
    // this table dealt the first opening's coup.
    let mut twin = Table::new(table_seed(&coups[0].2, DEVELOPMENT, GAME, 0), &RULES);
    let round = twin.next_round();
    let public =
        |card: craps_terminal::baccarat::rules::Card| json!(FAMILY.card(card.rank, card.suit));
    let charged: Vec<Value> = round
        .lightning
        .iter()
        .map(|lit| json!({"card": public(lit.card), "charge": lit.multiplier}))
        .collect();
    assert_eq!(coups[0].0["charged"], json!(charged));
    let player: Vec<Value> = round.hand.player.iter().map(|c| public(*c)).collect();
    assert_eq!(coups[0].0["player"], json!(player));

    // Reopening takes the next generation: a new shoe.
    let (_, client) = &mut servers[0];
    let again = deal_one(client);
    assert_ne!(outcome_of(&again)["player"], coups[0].0["player"]);
    let mut next = Table::new(table_seed(&coups[0].2, DEVELOPMENT, GAME, 1), &RULES);
    let player: Vec<Value> = next
        .next_round()
        .hand
        .player
        .iter()
        .map(|c| public(*c))
        .collect();
    assert_eq!(outcome_of(&again)["player"], json!(player));
}

#[test]
fn the_transcript_replays_to_the_same_snapshot_and_journal() {
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
    use edge_table_server::{
        backend::local::{LocalLedger, DEVELOPMENT},
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };
    let dir = state_dir("lightning-baccarat-replay");
    let (seed_path, seed) = seed_file(&dir, 0x47);
    let server = funded(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 100}));
    // An edit refused by the table, a refused book, edits taken back, then two coups.
    for (tool, arguments) in [
        ("place", json!({"target": "nowhere", "chips": 1})),
        ("place", json!({"target": "tie", "chips": 1})),
        ("commit", json!({})),
        ("clear", json!({})),
        ("place", json!({"target": "player", "chips": 2})),
        ("undo", json!({})),
        ("place", json!({"target": "banker", "chips": 1})),
        ("place", json!({"target": "banker_pair", "chips": 1})),
        ("quote", json!({})),
        ("commit", json!({})),
        ("rebet", json!({})),
        ("commit", json!({})),
    ] {
        client.call(tool, &arguments);
    }
    let served = client.call("state", &json!({}))["state"].clone();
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
            .with_house_donation(craps_terminal::economy::units::Cents(amount))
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
        support::journal(&dir).0,
        "the same journal"
    );
    let snapshot = serde_json::to_value(replayed.snapshot()).unwrap_or_default();
    assert_eq!(snapshot, served, "the same snapshot");
    assert_eq!(
        snapshot["history"].as_array().map(Vec::len),
        Some(2),
        "two coups: {snapshot}"
    );
}
