//! GW-02: a Touchstone coup through the real MCP stdio proxy and local ledger.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
use support::{journal, journal_available, serve, serve_with, state_dir, Client};

const GAME: &str = "golden-wealth-baccarat";

/// Fund only accepted journeys: the authored Tie cap needs the real A1 capacity gate.
fn funded(dir: &Path, options: &[&str]) -> support::Server {
    // A2 fixes capacity at the hour's start and A6 reads the anchor from the last
    // healthy daily close. Advance the existing journey clock through that close
    // after donating, so the published admission gates use the funded capital.
    let clock = dir.with_extension("clock");
    std::fs::write(&clock, "86401").unwrap_or_else(|e| unreachable!("clock file: {e}"));
    let mut all = vec![
        "--house-donation",
        "100000000000000",
        "--clock-file",
        clock.to_str().unwrap_or_default(),
    ];
    all.extend_from_slice(options);
    serve_with(dir, &all)
}

fn shared_shoe_reason() -> &'static str {
    craps_terminal::economy::run_pricing::UnavailableReason::SharedShoe.message()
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

/// Calls `tool` and checks the fold of the stream against the served snapshot.
fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    assert_folds_to_served(client, &reply["state"]);
    reply
}

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}

/// The `(spot, index)` of each `dealt` event, in order.
fn deal_order(reply: &Value) -> Vec<(String, u64)> {
    events_of(reply, "dealt")
        .into_iter()
        .map(|event| {
            (
                event["spot"].as_str().unwrap_or_default().to_owned(),
                event["index"].as_u64().unwrap_or(99),
            )
        })
        .collect()
}

/// The order a coup's cards are dealt in: Player, Banker, Player, Banker, then the third cards.
fn assert_deal_order(order: &[(String, u64)]) {
    let first: Vec<(String, u64)> = [("player", 0), ("banker", 0), ("player", 1), ("banker", 1)]
        .iter()
        .map(|(spot, index)| ((*spot).to_owned(), *index))
        .collect();
    assert!(order.len() >= 4 && order.len() <= 6, "{order:?}");
    assert_eq!(order[..4], first[..], "the first four cards alternate");
    for third in &order[4..] {
        assert_eq!(third.1, 2, "a third card: {order:?}");
    }
    if order.len() == 6 {
        assert_eq!(order[4].0, "player", "Player draws first");
        assert_eq!(order[5].0, "banker");
    }
}

/// Every stamp of the reveal, in event order, never goes back.
fn assert_stamps_never_go_back(reply: &Value) {
    let stamps: Vec<u64> = reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["reveal_at"].as_u64())
        .collect();
    assert!(stamps.len() >= 10, "{reply}");
    assert!(stamps.windows(2).all(|w| w[0] <= w[1]), "{stamps:?}");
}

/// The boosted shoe exposes its indicator, while its remaining burns stay hidden.
fn assert_a_fresh_shoe(shoe: &Value) -> (u64, u64) {
    assert_eq!(shoe["shoe"], 1);
    assert_eq!(shoe["decks"], 8);
    let dealt = shoe["dealt"]
        .as_u64()
        .unwrap_or_else(|| unreachable!("integer in public event"));
    assert!(
        shoe["burn_card"].is_object(),
        "the indicator is public: {shoe}"
    );
    assert_eq!(shoe["cut_reached"], false);
    let remaining = shoe["remaining"].as_u64().unwrap_or_default();
    let burned = shoe["burned"].as_u64().unwrap_or_default();
    assert_eq!(
        remaining + dealt,
        416,
        "the native counter includes burns: {shoe}"
    );
    assert!((2..=11).contains(&dealt), "{shoe}");
    assert_eq!(dealt, burned + 1, "the indicator and hidden burns");
    let unseen: u64 = shoe["unseen"]
        .as_object()
        .unwrap_or_else(|| unreachable!("unseen is an object"))
        .values()
        .flat_map(|suits| {
            suits
                .as_object()
                .unwrap_or_else(|| unreachable!("object in public event"))
                .values()
        })
        .map(|count| {
            count
                .as_u64()
                .unwrap_or_else(|| unreachable!("integer in public event"))
        })
        .sum();
    assert_eq!(unseen, 415, "only the indicator is seen: {shoe}");
    (burned, dealt)
}

/// The outcome holds the turned cards per spot, as the snapshot's cards do.
fn assert_the_outcome_is_the_turned_cards(committed: &Value, outcome: &Value) {
    let turned = events_of(committed, "turned");
    let mut by_spot: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut ordered: Vec<&&Value> = turned.iter().collect();
    ordered.sort_by_key(|event| event["index"].as_u64());
    for event in ordered {
        by_spot
            .entry(event["spot"].as_str().unwrap_or_default().to_owned())
            .or_default()
            .push(event["card"].clone());
    }
    assert_eq!(outcome["outcome"]["player"], json!(by_spot["player"]));
    assert_eq!(outcome["outcome"]["banker"], json!(by_spot["banker"]));
    assert_eq!(
        committed["state"]["cards"]["player"],
        json!(by_spot["player"])
    );
    let winner = outcome["outcome"]["winner"].as_str().unwrap_or_default();
    assert!(["player", "banker", "tie"].contains(&winner), "{outcome}");
    assert_eq!(outcome["outcome"]["shoe"], 1);
    assert_eq!(outcome["outcome"]["coup"], 1);
}

fn assert_touchstone_listing(client: &mut Client) {
    let tables = client.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|t| t["game"] == GAME))
        .cloned()
        .unwrap_or_else(|| unreachable!("listed: {tables}"));
    assert_eq!(listing["name"], "Touchstone Baccarat");
    assert_eq!(listing["available"], true, "{listing}");
    for capability in ["runs", "projection"] {
        assert_eq!(listing[capability]["available"], false, "{listing}");
        assert_eq!(
            listing[capability]["reason"],
            shared_shoe_reason(),
            "{listing}"
        );
    }
}

fn assert_opened_touchstone(opened: &Value, start: i64) -> (u64, u64) {
    assert_eq!(
        kinds(&opened["events"]),
        ["table_opened", "shoe", "game_state"]
    );
    assert_eq!(opened["state"]["balance"], start);
    assert_eq!(
        opened["state"]["game"],
        json!({"charged": [], "late_shoe": false, "book": {"stake": 0, "fee": 0}})
    );
    let table = &opened["state"]["table"];
    assert_eq!(table["name"], "Touchstone Baccarat");
    assert_eq!(table["backend"], "local");
    assert!(table["chips"]
        .as_array()
        .is_some_and(|chips| !chips.is_empty()));
    assert_eq!(table["limits"]["stake_quantum"], 100);
    assert!(table["limits"]["table_limit"]
        .as_i64()
        .is_some_and(|limit| limit > 0));
    assert!(table["unit"].is_object());
    // GW-07's measured Normal cadence and GW-09's Turbo (EDGE's design), served as the
    // table's; Ultra never comes (a shared shoe).
    let cadence = &table["cadence"];
    assert_eq!(cadence["source"]["device"], "desktop 1440x900", "{cadence}");
    assert_eq!(cadence["units"], "seconds");
    let rates = cadence["rates"]
        .as_object()
        .unwrap_or_else(|| unreachable!("cadence rates: {cadence}"));
    assert_eq!(
        rates.keys().map(String::as_str).collect::<Vec<_>>(),
        ["normal", "turbo"]
    );
    assert_eq!(cadence["unavailable"]["ultra"], shared_shoe_reason());
    assert_a_fresh_shoe(&opened["state"]["shoe"])
}

fn place_and_quote_journey_book(client: &mut Client, dir: &Path, start: i64) -> Value {
    step(client, "select_chip", &json!({"value": 100}));
    let before = journal(dir).0.len();
    step(client, "place", &json!({"target": "player", "chips": 1}));
    let placed = step(client, "place", &json!({"target": "tie", "chips": 1}));
    assert_eq!(placed["state"]["balance"], start - 240);
    let placed = step(
        client,
        "place",
        &json!({"target": "player_pair", "chips": 1}),
    );
    assert_eq!(
        placed["state"]["book"],
        json!({"player": 100, "tie": 100, "player_pair": 100})
    );
    assert_eq!(placed["state"]["balance"], start - 360);
    assert_eq!(journal(dir).0.len(), before, "edits journal nothing");

    let quoted = step(client, "quote", &json!({}));
    assert_eq!(
        quoted["ok"]["quote"]["admissibility"],
        json!({"ok": true}),
        "{quoted}"
    );
    assert_eq!(quoted["ok"]["quote"]["stake"], 300);
    assert_eq!(quoted["ok"]["quote"]["fees"], 60);
    let quote_id = quoted["ok"]["quote"]["quote_id"].clone();
    let target = step(client, "quote", &json!({"target": "player"}));
    assert_eq!(target["ok"]["target"]["cost"]["fees"], 20, "{target}");
    assert!(target["ok"]["target"]["live_maximum"]
        .as_i64()
        .is_some_and(|n| n >= 0));
    let before_commit = client.call("events", &json!({"since": 0}));
    assert!(
        events_of(&before_commit, "game_state")
            .iter()
            .all(|event| event["state"]["charged"] == json!([])),
        "no assay before commitment"
    );

    quote_id
}

fn assert_committed_assays(committed: &Value, opened: &Value, quote_id: &Value) {
    assert!(committed["ok"].is_object(), "{committed}");
    let all = kinds(&committed["events"]);
    assert_eq!(all[..3], ["committed", "accepted", "game_state"], "{all:?}");
    // The stone clears (the clearing `game_state`) before the cards are gathered (`shoe`).
    assert_eq!(
        all[all.len() - 5..],
        [
            "outcome_determined",
            "settled",
            "credited",
            "game_state",
            "shoe"
        ],
        "{all:?}"
    );
    let accepted = events_of(committed, "accepted")[0];
    assert_eq!(&accepted["quote_id"], quote_id);
    assert_eq!(accepted["stake"], 300);
    assert_eq!(accepted["fees"], 60);
    let states = events_of(committed, "game_state");
    assert_eq!(states.len(), 2, "one assay and one clearing step");
    let assays = states[0]["state"]["charged"]
        .as_array()
        .unwrap_or_else(|| unreachable!("array in public event"));
    assert_eq!(assays.len(), 5);
    assert!(assays.iter().all(|assay| assay["card"].is_object()
        && [2, 3, 5, 8].contains(&assay["charge"].as_u64().unwrap_or(0))));
    assert_eq!(
        states[0]["state"]["late_shoe"],
        opened["state"]["game"]["late_shoe"]
    );
    assert_eq!(states[1]["state"]["charged"], json!([]));
}

fn assert_public_deal(committed: &Value) {
    // Every card lands face down in deal order, then is turned.
    let order = deal_order(committed);
    assert_deal_order(&order);
    assert!(events_of(committed, "dealt")
        .iter()
        .all(|event| event["card"].is_null()));
    let turned = events_of(committed, "turned");
    assert_eq!(turned.len(), order.len(), "every card is turned once");
    let turned_order: Vec<(&str, u64)> = turned
        .iter()
        .take(4)
        .map(|event| {
            (
                event["spot"]
                    .as_str()
                    .unwrap_or_else(|| unreachable!("string in public event")),
                event["index"]
                    .as_u64()
                    .unwrap_or_else(|| unreachable!("integer in public event")),
            )
        })
        .collect();
    assert_eq!(
        turned_order,
        [("player", 0), ("player", 1), ("banker", 0), ("banker", 1)]
    );
    assert_stamps_never_go_back(committed);
    let committed_at = events_of(committed, "committed")[0]["at"]
        .as_u64()
        .unwrap_or_default();
    assert!(events_of(committed, "dealt")[0]["reveal_at"]
        .as_u64()
        .is_some_and(|at| at >= committed_at));
}

fn assert_public_outcome(committed: &Value) -> i64 {
    let states = events_of(committed, "game_state");
    let outcome = &events_of(committed, "outcome_determined")[0];
    assert_the_outcome_is_the_turned_cards(committed, outcome);
    let facts = &outcome["outcome"];
    assert_eq!(facts["charged"], states[0]["state"]["charged"]);
    assert!(facts["natural"].is_boolean());
    for side in ["player", "banker"] {
        assert!(facts["totals"][side]
            .as_u64()
            .is_some_and(|total| total <= 9));
    }
    for target in ["player", "banker", "tie", "player_pair", "banker_pair"] {
        assert!(
            facts["charges"][target]
                .as_u64()
                .is_some_and(|mark| mark >= 1),
            "{facts}"
        );
    }
    for arc in facts["arcs"]
        .as_array()
        .unwrap_or_else(|| unreachable!("array in public event"))
    {
        assert!(["player", "banker"].contains(&arc["spot"].as_str().unwrap_or_default()));
        assert!(arc["index"].as_u64().is_some_and(|index| index <= 2));
        for target in ["player", "banker", "tie", "player_pair", "banker_pair"] {
            assert!(
                arc["marks"][target].as_u64().is_some_and(|mark| mark >= 1),
                "every arc carries every target's running mark: {arc}"
            );
        }
    }
    for side in ["player", "banker"] {
        assert!(
            facts["pairs"][side].is_boolean(),
            "pairs is required: {facts}"
        );
    }
    assert!(facts.get("capped").is_none() || facts["capped"] == true);
    let returns = outcome["returns"]
        .as_object()
        .unwrap_or_else(|| unreachable!("returns: {outcome}"));
    assert!(
        returns
            .keys()
            .all(|k| k == "player" || k == "tie" || k == "player_pair"),
        "{outcome}"
    );
    assert_eq!(returns.len(), 3);
    let gross: i64 = returns.values().filter_map(Value::as_i64).sum();
    let settled = events_of(committed, "settled")[0];
    assert_eq!(settled["gross"], gross);
    assert_eq!(settled["net"], gross - 360);

    gross
}

fn assert_settlement_journal(
    committed: &Value,
    dir: &Path,
    start: i64,
    burned: u64,
    initial_dealt: u64,
    gross: i64,
) {
    // The shoe after the coup: the face-up cards left the unseen composition.
    let after = &events_of(committed, "shoe")[0]["view"];
    assert_eq!(
        after["dealt"],
        initial_dealt + deal_order(committed).len() as u64
    );
    assert_eq!(
        after["burned"], burned,
        "the burn is the shoe's, not the coup's"
    );
    assert_eq!(committed["state"]["shoe"], *after);

    let journal_now = journal_available(dir);
    assert_eq!(events_of(committed, "credited")[0]["balance"], journal_now);
    assert_eq!(committed["state"]["balance"], journal_now);
    assert_eq!(
        journal_now,
        start - 360 + gross,
        "the balance is the journal's"
    );
}

fn assert_coup_statistics(client: &mut Client, committed: &Value) {
    let outcomes = events_of(committed, "outcome_determined");
    let facts = &outcomes[0]["outcome"];
    let statistics = step(client, "statistics", &json!({"window": 100}));
    assert_eq!(statistics["ok"]["statistics"]["coups"], 1);
    let winner = facts["winner"].as_str().unwrap_or_default();
    for side in ["player", "banker", "tie"] {
        assert_eq!(
            statistics["ok"]["statistics"]["wins"][side],
            u64::from(side == winner)
        );
    }
}

#[test]
fn an_agent_places_player_tie_and_a_pair_quotes_the_fee_and_reads_the_coup() {
    let dir = state_dir("touchstone-journey");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    assert_touchstone_listing(&mut client);
    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    let start = journal_available(&dir);
    let (burned, initial_dealt) = assert_opened_touchstone(&opened, start);
    let quote_id = place_and_quote_journey_book(&mut client, &dir, start);
    let committed = step(&mut client, "commit", &json!({"quote_id": quote_id}));
    assert_committed_assays(&committed, &opened, &quote_id);
    assert_public_deal(&committed);
    let gross = assert_public_outcome(&committed);
    assert_settlement_journal(&committed, &dir, start, burned, initial_dealt, gross);
    assert_coup_statistics(&mut client, &committed);
}

/// Each event's `reveal_at` less the commit's `at`, for every event of `kind`.
fn offsets(reply: &Value, kind: &str) -> Vec<u64> {
    let at = events_of(reply, "committed")[0]["at"]
        .as_u64()
        .unwrap_or_default();
    events_of(reply, kind)
        .iter()
        .filter_map(|event| event["reveal_at"].as_u64())
        .map(|reveal| reveal - at)
        .collect()
}

/// The spec's "Offsets from `committed`" at Normal (REA desktop 1440x900, GW-07): the coup's
/// `game_state` at 2.96 s, the slides 0.532 s apart from 5.24 s, the faces P1 7.46, P2 8.06,
/// B1 8.58, B2 9.35 s (GW-R1) and the derived thirds 10.00 / 11.28 s; the result no earlier than its
/// card count's row (9.66 / 10.12 / 11.40 s); the clearing `game_state` and the gather at one
/// branch's after-result offsets.
#[test]
fn a_coup_is_stamped_at_the_measured_normal_cadence() {
    let dir = state_dir("touchstone-normal-cadence");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    for _ in 0..12 {
        let committed = coup(&mut client, 100, &[("player", 1)]);
        assert!(committed["ok"].is_object(), "{committed}");
        let states = offsets(&committed, "game_state");
        assert_eq!(states.len(), 2, "{committed}");
        assert_eq!(states[0], 2_960, "the assay cards");
        let dealt = offsets(&committed, "dealt");
        let turned = offsets(&committed, "turned");
        let cards = dealt.len();
        assert_eq!(dealt[..4], [5_240, 5_772, 6_304, 6_836]);
        assert_eq!(turned[..4], [7_460, 8_060, 8_580, 9_350]);
        let thirds = [10_000, 11_280];
        assert_eq!(
            dealt[4..],
            thirds[..cards - 4],
            "a third card lands face down"
        );
        assert_eq!(turned[4..], thirds[..cards - 4], "and turns as it lands");
        let result = offsets(&committed, "outcome_determined")[0];
        let row = [9_660, 10_120, 11_400][cards - 4];
        assert!(result >= row && result > turned[cards - 1], "{result}");
        let branch = [
            (2_040, 2_720),
            (2_020, 4_260),
            (1_980, 6_660),
            (1_890, 4_220),
        ];
        let after = (states[1] - result, offsets(&committed, "shoe")[0] - result);
        assert!(branch.contains(&after), "{after:?} after the result");
        assert_stamps_never_go_back(&committed);
        step(&mut client, "clear", &json!({}));
    }
}

/// Places `book` (target, chips) after selecting `chip`, then commits.
fn coup(client: &mut Client, chip: i64, book: &[(&str, u32)]) -> Value {
    step(client, "select_chip", &json!({"value": chip}));
    for (target, chips) in book {
        let placed = step(client, "place", &json!({"target": target, "chips": chips}));
        assert!(placed["ok"].is_object(), "{placed}");
    }
    step(client, "commit", &json!({}))
}

fn transcript_header(dir: &Path) -> edge_table_server::transcript::Header {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    edge_table_server::transcript::parse(&text)
        .unwrap_or_else(|e| unreachable!("transcript: {e}"))
        .0
}

/// Lowercase hex, as the seed file is written.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

fn seed_file(dir: &Path, byte: u8) -> (std::path::PathBuf, [u8; 32]) {
    let seed = [byte; 32];
    let path = dir.with_extension("seed");
    std::fs::write(&path, hex(&seed)).unwrap_or_else(|e| unreachable!("seed file: {e}"));
    (path, seed)
}

/// Three coups, the second with a side bet.
fn script(client: &mut Client) -> Value {
    step(client, "open_table", &json!({"game": GAME}));
    coup(client, 100, &[("player", 1)]);
    coup(client, 100, &[("banker", 2), ("player_pair", 1)]);
    let last = coup(client, 100, &[("tie", 1), ("player", 1)]);
    assert!(last["ok"].is_object(), "{last}");
    last
}

#[test]
fn the_transcript_replays_to_the_same_snapshot_and_journal() {
    use craps_terminal::economy::{
        clock::{ScriptedClock, UnixTime},
        units::Cents,
    };
    use edge_table_server::{
        backend::local::{LocalLedger, DEVELOPMENT},
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };
    let dir = state_dir("touchstone-replay");
    let (seed_path, seed) = seed_file(&dir, 0x3b);
    let server = funded(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    let served = script(&mut client)["state"].clone();
    drop(client);
    drop(server);

    let header = transcript_header(&dir);
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (_, records) = transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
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
    assert!(snapshot["shoe"]["dealt"].as_u64().unwrap_or_default() >= 12);
}

#[test]
fn two_servers_on_one_seed_deal_the_same_shoe_and_assay_cards() {
    use edge_table_server::transcript::canonical_journal;
    let mut runs = Vec::new();
    for name in ["touchstone-seed-a", "touchstone-seed-b"] {
        let dir = state_dir(name);
        let (seed_path, _) = seed_file(&dir, 0x6e);
        let server = funded(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let mut client = Client::connect(&server);
        let last = script(&mut client);
        let events = client.call("events", &json!({"since": 0}))["events"].clone();
        drop(client);
        drop(server);
        runs.push((dir, last, events));
    }
    let cards = |events: &Value| -> Vec<Value> {
        events
            .as_array()
            .into_iter()
            .flatten()
            .filter(|event| {
                event["kind"] == "turned"
                    || event["kind"] == "shoe"
                    || event["kind"] == "game_state"
            })
            .map(|event| {
                let mut event = event.clone();
                if let Some(map) = event.as_object_mut() {
                    map.remove("reveal_at");
                }
                event
            })
            .collect()
    };
    assert_eq!(
        cards(&runs[0].2),
        cards(&runs[1].2),
        "the same shoe and cards"
    );
    assert!(!cards(&runs[0].2).is_empty());
    let journals: Vec<Vec<Value>> = runs
        .iter()
        .map(|(dir, _, _)| {
            let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
            let (_, records) = edge_table_server::transcript::parse(&text)
                .unwrap_or_else(|e| unreachable!("transcript: {e}"));
            canonical_journal(&records)
        })
        .collect();
    assert_eq!(journals[0], journals[1], "the same canonical journal");
}

/// "Refusals write nothing" as the reference table has it: a refusal of the table (an empty
/// or stale commit, an edit over a limit) writes no journal record; the economy's refusal of a
/// committed book writes only its own `Refused` audit record, exactly as American Roulette's
/// `LocalLedger::admit` and the terminal's `Wallet::play` do, and moves no money, book, shoe or
/// chance.
#[test]
fn refusals_preserve_the_book_and_finances_and_seat_refusals_are_audited() {
    let dir = state_dir("touchstone-refusals");
    let (seed_path, _) = seed_file(&dir, 0x61);
    let server = serve_with(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    let before = journal(&dir).0;
    let empty = step(&mut client, "commit", &json!({}));
    assert!(empty["refused"].is_object(), "{empty}");
    assert_eq!(journal(&dir).0, before);

    step(&mut client, "select_chip", &json!({"value": 100}));
    step(&mut client, "place", &json!({"target": "player"}));
    let quoted = step(&mut client, "quote", &json!({}));
    step(&mut client, "place", &json!({"target": "banker"}));
    let before_state = client.call("state", &json!({}))["state"].clone();
    let stale = step(
        &mut client,
        "commit",
        &json!({"quote_id": quoted["ok"]["quote"]["quote_id"]}),
    );
    assert_eq!(stale["refused"]["rule"], "quote_changed", "{stale}");
    assert_eq!(stale["state"]["book"], before_state["book"]);
    assert_eq!(stale["state"]["shoe"], before_state["shoe"]);
    assert_eq!(stale["state"]["game"], before_state["game"]);
    assert_eq!(journal(&dir).0, before);

    let over = step(
        &mut client,
        "place",
        &json!({"target": "tie", "chips": 251}),
    );
    assert!(over["refused"].is_object(), "{over}");
    assert_eq!(over["state"]["book"], before_state["book"]);
    assert_eq!(journal(&dir).0, before);

    // Reach the actual seat refusal: at genesis the authored Tie maximum fails A1.
    step(&mut client, "clear", &json!({}));
    let placed = step(&mut client, "place", &json!({"target": "tie"}));
    let quoted = step(&mut client, "quote", &json!({}));
    let quoted = &quoted["ok"]["quote"]["admissibility"]["refused"];
    assert_eq!(quoted["rule"], "A1", "{quoted}");
    let limit = quoted["live_limit"].clone();
    assert!(
        limit.as_i64().is_some_and(|n| n >= 0),
        "a numeric limit: {quoted}"
    );
    let refused = step(&mut client, "commit", &json!({}));
    assert_eq!(refused["refused"]["rule"], "A1", "{refused}");
    assert_eq!(kinds(&refused["events"]), ["committed", "refused"]);
    // The quote, the reply, the public refusal and the journal carry one live limit.
    assert_eq!(refused["refused"]["live_limit"], limit, "{refused}");
    assert_eq!(events_of(&refused, "refused")[0]["live_limit"], limit);
    for field in ["book", "shoe", "game", "balance"] {
        assert_eq!(refused["state"][field], placed["state"][field]);
    }
    let after = journal(&dir).0;
    assert_eq!(after[..before.len()], before);
    assert_eq!(after.len(), before.len() + 1);
    let craps_terminal::economy::journal::events::EconomicEvent::Refused(journaled) =
        &after[before.len()].event
    else {
        unreachable!(
            "the seat refusal is journaled: {:?}",
            after[before.len()].event
        )
    };
    assert_eq!(json!(journaled.live_limit.map(|cents| cents.0)), limit);
    assert_eq!(
        journal_available(&dir),
        placed["state"]["balance"].as_i64().unwrap_or_default() + 120
    );

    // The refused seat never calls the draw closure: a subsequent legal coup is
    // identical to a fresh server's first coup, including its assay selection.
    step(&mut client, "clear", &json!({}));
    let after_refusal = coup(&mut client, 100, &[("player", 1)]);
    let twin_dir = state_dir("touchstone-refusals-control");
    let (twin_seed, _) = seed_file(&twin_dir, 0x61);
    let twin_server = serve_with(
        &twin_dir,
        &["--seed-file", twin_seed.to_str().unwrap_or_default()],
    );
    let mut twin = Client::connect(&twin_server);
    step(&mut twin, "open_table", &json!({"game": GAME}));
    let first = coup(&mut twin, 100, &[("player", 1)]);
    assert!(after_refusal["ok"].is_object(), "{after_refusal}");
    assert!(first["ok"].is_object(), "{first}");
    assert_eq!(
        events_of(&after_refusal, "outcome_determined")[0]["outcome"],
        events_of(&first, "outcome_determined")[0]["outcome"]
    );
    assert_eq!(after_refusal["state"]["shoe"], first["state"]["shoe"]);
}

#[test]
fn ultra_explains_the_shared_shoe_and_projection_is_refused_without_writing() {
    let dir = state_dir("touchstone-unavailable");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    step(&mut client, "select_chip", &json!({"value": 100}));
    step(&mut client, "place", &json!({"target": "player"}));
    let before = journal(&dir).0;
    let normal = step(&mut client, "set_rate", &json!({"rate": "normal"}));
    assert_eq!(normal["ok"]["rate"], "normal");
    let turbo = step(&mut client, "set_rate", &json!({"rate": "turbo"}));
    assert_eq!(turbo["ok"]["rate"], "turbo", "{turbo}");
    let ultra = step(&mut client, "set_rate", &json!({"rate": "ultra"}));
    assert_eq!(ultra["refused"]["rule"], "rate_unavailable", "{ultra}");
    // The listing's Runs reason, served whole (S3 R4, shared-server reconcile ca9c784).
    assert_eq!(ultra["refused"]["reason"], shared_shoe_reason(), "{ultra}");
    let projection = step(&mut client, "project", &json!({"runs": 10}));
    assert_eq!(
        projection["refused"]["rule"], "projection_unavailable",
        "{projection}"
    );
    assert_eq!(projection["refused"]["reason"], shared_shoe_reason(), "{projection}");
    assert_eq!(journal(&dir).0, before);
}

/// GW-02 requires the economy's `SharedShoe` message on a refused projection.
#[test]
fn projection_refuses_with_the_shared_shoe_reason() {
    let dir = state_dir("touchstone-projection-shared-reason");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    step(&mut client, "select_chip", &json!({"value": 100}));
    step(&mut client, "place", &json!({"target": "player"}));
    let projection = step(&mut client, "project", &json!({"runs": 10}));
    assert_eq!(
        projection["refused"]["reason"],
        shared_shoe_reason(),
        "{projection}"
    );
}

/// The book on the felt, fees included, as the native book reports it: the last
/// `book_changed` in `reply`.
fn native_balance(reply: &Value) -> i64 {
    events_of(reply, "book_changed")
        .last()
        .and_then(|event| event["balance"].as_i64())
        .unwrap_or_else(|| unreachable!("a book_changed in the movement's reply: {reply}"))
}

/// One account movement with a book on the felt: its reply carries the movement and the
/// table's fee-inclusive `book_changed`, and the native book, the folded snapshot and the
/// journal agree that the book reserves its stakes plus their 20% fee.
fn moved(client: &mut Client, dir: &Path, tool: &str, arguments: &Value, reserved: i64) -> Value {
    let reply = step(client, tool, arguments);
    assert!(reply["refused"].is_null(), "{reply}");
    assert_eq!(
        kinds(&reply["events"])[1..],
        ["book_changed", "game_state"],
        "{reply}"
    );
    // The fee line's numbers ride beside it: the book's stake and its fee, a fifth of it.
    let stake = reply["state"]["total_bet"].as_i64().unwrap_or_default();
    let served = &events_of(&reply, "game_state")[0]["state"]["book"];
    assert_eq!(
        served,
        &json!({"stake": stake, "fee": stake / 5}),
        "{reply}"
    );
    assert_eq!(reserved, stake + stake / 5, "{reply}");
    let available = journal_available(dir);
    assert_eq!(reply["ok"]["account"]["available"], available);
    assert_eq!(native_balance(&reply), available - reserved);
    assert_eq!(reply["state"]["balance"], available - reserved);
    reply
}

/// R9 at Touchstone: 1,000 on Player costs 1,200, so of 10,000 available 8,800 is free. A
/// deposit of 100 shows 8,900, a withdrawal of 8,801 is refused at the free 8,800 and one of
/// 8,800 is accepted, leaving the book funded: it still commits.
#[test]
fn account_movements_reserve_the_book_and_its_fee() {
    let dir = state_dir("touchstone-movements");
    let server = funded(&dir, &[]);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    let start = journal_available(&dir);
    let down = step(&mut client, "withdraw", &json!({"amount": start - 10_000}));
    assert_eq!(down["state"]["balance"], 10_000, "{down}");
    step(&mut client, "select_chip", &json!({"value": 100}));
    let placed = step(
        &mut client,
        "place",
        &json!({"target": "player", "chips": 10}),
    );
    assert_eq!(placed["state"]["total_bet"], 1_000);
    assert_eq!(placed["state"]["balance"], 8_800);

    let deposit = moved(&mut client, &dir, "deposit", &json!({"amount": 100}), 1_200);
    assert_eq!(deposit["state"]["balance"], 8_900);
    let back = moved(
        &mut client,
        &dir,
        "withdraw",
        &json!({"amount": 100}),
        1_200,
    );
    assert_eq!(back["state"]["balance"], 8_800);

    let before = journal(&dir).0;
    let over = step(&mut client, "withdraw", &json!({"amount": 8_801}));
    assert_eq!(over["refused"]["rule"], "book_on_felt", "{over}");
    assert_eq!(over["refused"]["live_limit"], 8_800, "{over}");
    assert_eq!(over["state"]["balance"], 8_800);
    assert_eq!(
        journal(&dir).0,
        before,
        "a refused withdrawal journals nothing"
    );

    let all = moved(
        &mut client,
        &dir,
        "withdraw",
        &json!({"amount": 8_800}),
        1_200,
    );
    assert_eq!(all["state"]["balance"], 0);
    assert_eq!(all["state"]["book"], json!({"player": 1_000}));
    assert_eq!(journal_available(&dir), 1_200);

    let committed = step(&mut client, "commit", &json!({}));
    assert!(
        committed["ok"].is_object(),
        "the funded book commits: {committed}"
    );
}

/// Sets the economic clock file to noon of the EDGE day `days` after today's.
fn noon_after(clock: &Path, days: i64) {
    const DAY: i64 = 86_400;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or_default());
    let target = now - now.rem_euclid(DAY) + days * DAY + 12 * 3_600;
    std::fs::write(clock, (target - now).to_string()).unwrap_or_else(|e| unreachable!("{e}"));
}

/// A claim with a book on the felt: the claimed amount reaches the account, and the reply's
/// `book_changed` still holds back the book's stakes and fee. Touchstone's genesis live
/// maximum (12.00) is too small to fund a paying close in a test, so the claimable comes from
/// the account journey's known losing American Roulette seed, played over MCP in the same
/// session; the claim itself is made at Touchstone.
#[test]
fn a_claim_with_a_book_on_the_felt_keeps_its_fee_reserved() {
    let dir = state_dir("touchstone-claim");
    let (seed, _) = seed_file(&dir, 0x03);
    let clock = dir.with_extension("clock");
    std::fs::write(&clock, "0").unwrap_or_else(|e| unreachable!("clock file: {e}"));
    let server = serve_with(
        &dir,
        &[
            "--seed-file",
            seed.to_str().unwrap_or_default(),
            "--clock-file",
            clock.to_str().unwrap_or_default(),
        ],
    );
    let mut client = Client::connect(&server);
    step(
        &mut client,
        "open_table",
        &json!({"game": "american-roulette"}),
    );
    for day in 1..=2 {
        step(&mut client, "select_chip", &json!({"value": 50_000}));
        step(&mut client, "place", &json!({"target": "red"}));
        let lost = step(&mut client, "commit", &json!({}));
        assert_eq!(lost["state"]["last_net"], -50_000, "{lost}");
        noon_after(&clock, day);
    }
    step(&mut client, "open_table", &json!({"game": GAME}));
    let account = step(&mut client, "account", &json!({}));
    let claimable = account["ok"]["account"]["claimable"]
        .as_i64()
        .unwrap_or_default();
    assert!(claimable > 0, "the close paid holders: {account}");

    // Both books lost everything; fund the Touchstone book from the wallet.
    step(&mut client, "deposit", &json!({"amount": 10_000}));
    step(&mut client, "select_chip", &json!({"value": 100}));
    let placed = step(
        &mut client,
        "place",
        &json!({"target": "player", "chips": 10}),
    );
    assert_eq!(
        placed["state"]["book"],
        json!({"player": 1_000}),
        "{placed}"
    );
    let claim = moved(&mut client, &dir, "claim", &json!({}), 1_200);
    assert_eq!(events_of(&claim, "claimed")[0]["amount"], claimable);
    assert_eq!(claim["ok"]["account"]["claimable"], 0);
}

/// GW-09: `set_rate` over MCP reaches table-drawn play. A Normal coup is committed; Turbo is
/// chosen while it presents; that coup keeps Normal's stamps and the next is laid on Turbo's
/// (EDGE's design, Q138: the assay cards at 0.7 s, landings 0.25 s apart from 1.6 s, Player's
/// pair turned at 2.7 s, Banker's at 3.2 s, thirds 3.8 / 4.4 s).
#[test]
fn set_rate_turbo_applies_from_the_next_coup() {
    let dir = state_dir("touchstone-turbo-rate");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    let rates = &opened["state"]["table"]["cadence"]["rates"];
    assert_eq!(
        rates.as_object().map(|r| r.keys().cloned().collect::<Vec<_>>()),
        Some(vec!["normal".to_owned(), "turbo".to_owned()]),
        "{rates}"
    );
    assert_eq!(
        rates["turbo"]["source"], "EDGE design, no reference rate",
        "{rates}"
    );
    let first = coup(&mut client, 100, &[("player", 1)]);
    assert_eq!(events_of(&first, "committed")[0]["rate"], "normal");
    let turbo = step(&mut client, "set_rate", &json!({"rate": "turbo"}));
    assert_eq!(turbo["ok"]["rate"], "turbo", "{turbo}");
    assert_eq!(offsets(&first, "game_state")[0], 2_960, "the coup in flight kept Normal");
    step(&mut client, "clear", &json!({}));
    for _ in 0..8 {
        let committed = coup(&mut client, 100, &[("player", 1)]);
        assert_eq!(events_of(&committed, "committed")[0]["rate"], "turbo");
        assert_eq!(offsets(&committed, "game_state")[0], 700, "the assay cards");
        let dealt = offsets(&committed, "dealt");
        let turned = offsets(&committed, "turned");
        let cards = dealt.len();
        assert_eq!(dealt[..4], [1_600, 1_850, 2_100, 2_350], "{committed}");
        assert_eq!(turned[..4], [2_700, 2_700, 3_200, 3_200], "{committed}");
        assert_eq!(turned[4..], [3_800, 4_400][..cards - 4]);
        let result = offsets(&committed, "outcome_determined")[0];
        assert!(result > turned[cards - 1] && result < 5_000, "{result}");
        assert_stamps_never_go_back(&committed);
        step(&mut client, "clear", &json!({}));
    }
}

/// GW-09 asks the MCP refusal of Ultra to read the economy's Runs reason exactly. The shared
/// `ultra_unavailable` now serves the listing's Runs reason unchanged (shared-server reconcile
/// ca9c784, `tests/shared_session_contracts.rs`), so this consumer case runs.
#[test]
fn ultra_is_refused_with_the_runs_reason_exactly() {
    let dir = state_dir("touchstone-ultra-exact");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    let ultra = step(&mut client, "set_rate", &json!({"rate": "ultra"}));
    assert_eq!(ultra["refused"]["reason"], shared_shoe_reason(), "{ultra}");
}
