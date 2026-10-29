//! MB-01 accepts the merged S2 through the real MCP binary. Rules, admission and
//! settlement are the Rust economy's; the stock and donated ledgers are kept distinct.
mod support;

use craps_terminal::{
    economy::{
        adapter::NativePlay,
        clock::{ScriptedClock, UnixTime},
        journal::events::{EconomicEvent, Envelope},
        run_draw::NativeInputs,
        units::Cents,
    },
    mega_ball::{
        economy,
        rules::{Card, Generator, STAKES},
    },
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        AccountOp, Admissibility, LedgerBackend,
    },
    game::GameRegistry,
    games::mega_ball::admission,
    protocol::{PublicEvent, Snapshot},
    server::{Identity, TableServer},
    transcript::{self, Header},
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use support::{journal, journal_available, serve_with, state_dir, Client, Server};

const GAME: &str = "mega-ball";
const DONATION: i64 = 1_000_000_000;
const SEED: [u8; 32] = [0x6d; 32];
const COUNTS: [u32; 8] = [1, 2, 5, 10, 25, 50, 51, 100];

fn evidence(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../research/evidence/mega-ball-mb01")
        .join(name)
}

fn started(name: &str, funded: bool) -> (PathBuf, Server, Client) {
    let dir = state_dir(name);
    let seed = dir.with_extension("seed");
    std::fs::write(&seed, "6d".repeat(32)).unwrap_or_else(|e| unreachable!("seed: {e}"));
    let donation = DONATION.to_string();
    let mut options = vec!["--seed-file", seed.to_str().unwrap_or_default()];
    if funded {
        options.extend(["--house-donation", donation.as_str()]);
    }
    let server = serve_with(&dir, &options);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    (dir, server, client)
}

fn call(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    for _ in 0..100 {
        let reply = client.call(tool, arguments);
        if reply["refused"]["rule"] != "rate_limit" {
            return reply;
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    unreachable!("rate limit did not clear for {tool}")
}

fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = call(client, tool, arguments);
    let events = call(client, "events", &json!({"since": 0}));
    assert!(events["ok"].is_object(), "event stream refused: {events}");
    let stream: Vec<PublicEvent> = serde_json::from_value(events["events"].clone())
        .unwrap_or_else(|e| unreachable!("events: {e}"));
    assert_eq!(
        json!(Snapshot::fold(&stream)),
        reply["state"],
        "fold after {tool}"
    );
    reply
}

fn header(dir: &Path) -> Header {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl"))
        .unwrap_or_else(|e| unreachable!("transcript: {e}"));
    transcript::parse(&text)
        .unwrap_or_else(|e| unreachable!("parse: {e}"))
        .0
}

fn twin(dir: &Path) -> LocalLedger {
    twin_on(dir, ScriptedClock::at(UnixTime(header(dir).genesis)))
}

/// A twin of the served ledger on `clock`, so a replay that sets `clock` moves the twin's economy.
fn twin_on(dir: &Path, clock: ScriptedClock) -> LocalLedger {
    let header = header(dir);
    let ledger =
        LocalLedger::development(clock, SEED).unwrap_or_else(|e| unreachable!("ledger: {e}"));
    match header.house_donation {
        Some(amount) => ledger
            .with_house_donation(Cents(amount))
            .unwrap_or_else(|e| unreachable!("donation: {e}")),
        None => ledger,
    }
}

fn answer(reply: &Value) -> Value {
    if let Some(refused) = reply.get("refused") {
        json!({"refused": refused})
    } else {
        json!({"ok": reply["ok"]})
    }
}

/// The stock ledger's 96-case admission matrix (MB-01's measured evidence, recorded over MCP
/// before MB-27). Since MB-27 the stock ledger refuses to open the table, with the economy's
/// A1 and the funded-local hint, so the purchases can no longer be placed over MCP: each
/// recorded row's direct Rust quote is re-measured on the twin ledger and must still agree,
/// every recorded purchase was refused, and the refused opening writes nothing.
#[test]
fn opening_capacity_admission_matrix_over_mcp() {
    let (dir, _server, mut client) = started("mb01-matrix", false);
    let before = journal(&dir).0;
    let reopened = step(&mut client, "open_table", &json!({"game": GAME}));
    assert_eq!(
        reopened["refused"]["rule"], "table_unavailable",
        "{reopened}"
    );
    let reason = reopened["refused"]["reason"].as_str().unwrap_or_default();
    assert!(
        reason.starts_with("A1 single-book profit")
            && reason.ends_with("start with --funded-local"),
        "{reason}"
    );
    let ledger = twin(&dir);
    let spendable = journal_available(&dir);
    let recorded: Value = serde_json::from_slice(
        &std::fs::read(evidence("admission.json"))
            .unwrap_or_else(|e| unreachable!("missing measured admission evidence: {e}")),
    )
    .unwrap_or_else(|e| unreachable!("evidence: {e}"));
    assert_eq!(recorded["house_donation_atomic"], 0);
    assert_eq!(recorded["admitted_books"], 0);
    let rows = recorded["rows"].as_array().cloned().unwrap_or_default();
    assert_eq!(rows.len(), STAKES.len() * COUNTS.len());
    let mut at = rows.iter();
    for price in STAKES {
        for count in COUNTS {
            let candidate = ledger
                .quote(
                    DEVELOPMENT,
                    &economy::request(count as usize, price),
                    &economy::bundle_rules(),
                )
                .unwrap_or_else(|e| unreachable!("candidate quote: {e}"));
            let admissibility = match &candidate.admissibility {
                Admissibility::Ok => json!({"ok": true}),
                Admissibility::Refused(r) => {
                    json!({"refused": {"rule": &r.rule, "reason": &r.reason, "live_limit": r.live_limit}})
                }
            };
            let row = at
                .next()
                .unwrap_or_else(|| unreachable!("row {price} x {count}"));
            assert_eq!(row["price_atomic"], price);
            assert_eq!(row["count"], count);
            assert_eq!(
                row["candidate_quote"],
                json!({"stake": candidate.stake, "admissibility": admissibility}),
                "{price} x {count}"
            );
            // MB-03's admission order (the table's rules, the balance, then the house) on
            // this ledger agrees with the purchase recorded over MCP: the balance in the
            // shell's words, the house in the economy's (the candidate quote's) words.
            let cards = usize::try_from(count).unwrap_or(usize::MAX);
            let expected = admission::table_rules(cards, price, "CMLOC")
                .and_then(|()| admission::balance(cards, price, spendable))
                .map_or_else(
                    |r| json!({"rule": r.rule, "reason": r.reason, "live_limit": r.live_limit}),
                    |()| admissibility["refused"].clone(),
                );
            assert!(
                expected.is_object(),
                "stock ledger admits {price} x {count}"
            );
            assert_eq!(
                row["place"]["refused"], expected,
                "MB-03 admission/recorded purchase agreement, {price} x {count}"
            );
        }
    }
    assert_eq!(
        journal(&dir).0,
        before,
        "the refused opening writes nothing"
    );
}

fn buy(client: &mut Client) -> Value {
    step(client, "select_chip", &json!({"value": 1}));
    let bought = step(client, "place", &json!({"target": "cards", "chips": 1}));
    assert!(bought["ok"].is_object(), "{bought}");
    bought["state"]["game"]["cards"].clone()
}

/// The public book's cards (`[{id, numbers}]`, MB-03) as layouts, in purchase order.
fn layouts(cards: &Value) -> Vec<Card> {
    numbers(cards)
        .into_iter()
        .map(|numbers| Card { numbers })
        .collect()
}

/// The numbers of each card of the public book (`[{id, numbers}]`), in purchase order.
fn numbers(cards: &Value) -> Vec<[u8; 25]> {
    cards
        .as_array()
        .unwrap_or_else(|| unreachable!("cards: {cards}"))
        .iter()
        .map(|card| {
            serde_json::from_value::<[u8; 25]>(card["numbers"].clone())
                .unwrap_or_else(|e| unreachable!("card numbers: {e}"))
        })
        .collect()
}

/// A published game state reduced to the price and the cards' numbers (ignoring MB-03's card
/// IDs and purchase grouping): what table chance determines.
fn chance_state(game: &Value) -> Value {
    json!({"price": game["price"], "cards": numbers(&game["cards"])})
}

fn assert_hidden_until_commit(client: &mut Client, cards: &Value, served: &Value) {
    let stream = call(client, "events", &json!({"since": 0}));
    let events: Vec<PublicEvent> = serde_json::from_value(stream["events"].clone())
        .unwrap_or_else(|e| unreachable!("events: {e}"));
    let commit_index = stream["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("stream"))
        .iter()
        .position(|e| e["kind"] == "committed")
        .unwrap_or_else(|| unreachable!("committed"));
    // Numbers in a purchased card are public. Inspect semantic draw fields, rather than
    // banning numeric coincidences between a public layout and future balls.
    for event in &stream["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("stream"))[..commit_index]
    {
        for field in ["balls", "bonus", "gilt", "outcome", "draw", "megas"] {
            assert!(event.get(field).is_none(), "early {field}: {event}");
            assert!(
                event["state"].get(field).is_none(),
                "early state {field}: {event}"
            );
        }
        if event["kind"] == "game_state" {
            assert_eq!(
                chance_state(&event["state"]),
                json!({"price": 1, "cards": numbers(cards)})
            );
        }
    }
    assert_eq!(json!(Snapshot::fold(&events)), *served);
}

#[test]
fn largest_admitted_funded_book_has_public_layouts_no_early_draw_and_twin_wallet_journal() {
    let (dir, _server, mut client) = started("mb01-draw", true);
    let initial = journal_available(&dir);
    let cards = buy(&mut client);
    let mut generator = Generator::new(edge_table_server::seat::table_seed(
        &SEED,
        DEVELOPMENT,
        GAME,
        0,
    ));
    assert_eq!(
        layouts(&cards),
        vec![generator.card()],
        "public table-chance derivation"
    );
    let before = journal(&dir).0;
    let rejected = step(
        &mut client,
        "place",
        &json!({"target": "cards", "chips": 1}),
    );
    assert_eq!(rejected["refused"]["rule"], "A6");
    assert_eq!(rejected["refused"]["reason"], "A6 Lundberg");
    assert_eq!(
        rejected["state"]["game"]["cards"], cards,
        "refusal keeps the held card"
    );
    assert_eq!(journal(&dir).0, before);
    let quote = step(&mut client, "quote", &json!({}));
    assert_eq!(quote["ok"]["quote"]["admissibility"], json!({"ok": true}));
    let committed = step(
        &mut client,
        "commit",
        &json!({"quote_id": quote["ok"]["quote"]["quote_id"]}),
    );
    assert!(committed["ok"].is_object(), "{committed}");
    let kinds: Vec<_> = committed["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("events"))
        .iter()
        .filter_map(|e| e["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "committed",
            "accepted",
            "outcome_determined",
            "game_state",
            "settled",
            "credited"
        ],
        "grill Q62: the outcome, then the draw facts, then the money (MB-29)"
    );
    let gross = committed["events"][4]["gross"].as_i64().unwrap_or(-1);
    assert_eq!(committed["state"]["balance"], journal_available(&dir));
    assert_eq!(journal_available(&dir), initial - 1 + gross);
    assert_eq!(committed["state"]["book"], json!({}));
    // MB-29: returns by card ID, a card that returned nothing omitted (grill Q64).
    let returns = if gross > 0 {
        json!({"card-1": gross})
    } else {
        json!({})
    };
    assert_eq!(committed["events"][2]["returns"], returns);
    assert_eq!(
        committed["events"][2]["outcome"]["winning_cards"],
        i64::from(gross > 0)
    );

    assert_hidden_until_commit(&mut client, &cards, &committed["state"]);

    let twin = twin(&dir);
    let genesis = twin.journal().len();
    let seat = twin
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("seat"));
    let played = seat
        .wallet()
        .play_recoverable(
            economy::request(1, 1),
            NativeInputs::MegaCards(layouts(&cards)),
        )
        .unwrap_or_else(|e| unreachable!("direct play: {e}"));
    assert!(matches!(played, NativePlay::Settled(_)));
    let economic_events = |rows: &[Envelope]| -> Vec<Value> {
        rows[genesis..].iter().map(|row| json!(row.event)).collect()
    };
    assert_eq!(
        economic_events(&journal(&dir).0),
        economic_events(&twin.journal())
    );
    assert!(!economic_events(&twin.journal()).is_empty());
}

#[test]
fn donated_capacity_refusals_follow_the_economys_precedence() {
    let (dir, _server, mut client) = started("mb01-funded-matrix", true);
    step(&mut client, "select_chip", &json!({"value": 1}));
    let before = journal(&dir).0;
    let mut rows = Vec::new();
    let ledger = twin(&dir);
    let seat = ledger
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("funded seat"));
    for count in COUNTS.into_iter().filter(|count| *count > 1) {
        let refused = step(
            &mut client,
            "place",
            &json!({"target": "cards", "chips": count}),
        );
        let rules = economy::bundle_rules();
        let quote = seat
            .wallet()
            .preview(&economy::request(count as usize, 1), &rules)
            .unwrap_or_else(|e| unreachable!("funded quote: {e}"));
        let craps_terminal::economy::admission::Verdict::Refuse { reason, live_limit } = seat
            .wallet()
            .preflight(&quote, &rules)
            .unwrap_or_else(|e| unreachable!("funded preflight: {e}"))
        else {
            unreachable!("funded multi-card candidate now admitted: {count}");
        };
        assert_eq!(refused["refused"]["rule"], json!(reason));
        assert_eq!(
            refused["refused"]["live_limit"],
            json!(live_limit.map(|c| c.0))
        );
        let terminal = economy::refusal_text(reason, count as usize, 1);
        let expected = terminal
            .strip_prefix("Refused before spin: ")
            .and_then(|text| text.strip_suffix(" · chips stay on the table"))
            .unwrap_or_else(|| unreachable!("terminal framing: {terminal}"));
        assert_eq!(refused["refused"]["reason"], expected);
        assert_eq!(refused["state"]["book"], json!({}));
        assert_eq!(journal(&dir).0, before);
        rows.push(json!({"price_atomic": 1, "count": count, "place": answer(&refused)}));
    }
    if std::env::var_os("EDGE_MB01_RECORD").is_some() {
        let measured = json!({"house_donation_atomic": DONATION, "rows": rows});
        std::fs::write(
            evidence("donated-admission.json"),
            serde_json::to_string_pretty(&measured).unwrap_or_default(),
        )
        .unwrap_or_else(|e| unreachable!("record donated: {e}"));
    }
}

#[test]
fn table_rule_refusals_precede_balance_and_house_and_write_nothing() {
    // Funded since MB-27 (the stock ledger refuses to open the table); a book of several cards
    // is still refused by the house there (A6/A2/A1), so the precedence holds.
    let (dir, _server, mut client) = started("mb01-refusals", true);
    let before = journal(&dir).0;
    for (price, count, rule, text) in [
        (
            10_000,
            101,
            "table_limit",
            "Round stake limit 10000 CMLOC reached — shared 500k CMLOC cap",
        ),
        (10_000, 401, "card_limit", "a round holds at most 400 cards"),
        (1, 401, "card_limit", "a round holds at most 400 cards"),
    ] {
        step(&mut client, "select_chip", &json!({"value": price}));
        let refused = step(
            &mut client,
            "place",
            &json!({"target": "cards", "chips": count}),
        );
        assert_eq!(refused["refused"]["rule"], rule, "{refused}");
        assert_eq!(refused["refused"]["reason"], text);
        assert_eq!(refused["state"]["book"], json!({}));
        assert_eq!(journal(&dir).0, before);
    }
    let empty = step(&mut client, "commit", &json!({}));
    assert_eq!(empty["refused"]["rule"], "empty_book");
    assert_eq!(empty["refused"]["reason"], "Buy a card before drawing");
    assert_eq!(journal(&dir).0, before);
}

#[test]
fn same_seed_is_deterministic_and_transcript_replays_the_fold_and_economy_journal() {
    let mut canonical = Vec::new();
    let mut outcomes = Vec::new();
    for name in ["mb01-replay-a", "mb01-replay-b"] {
        let (dir, server, mut client) = started(name, true);
        let cards = buy(&mut client);
        let committed = step(&mut client, "commit", &json!({}));
        assert!(committed["ok"].is_object(), "{committed}");
        outcomes.push((cards, committed["events"][2]["outcome"].clone()));
        drop(client);
        drop(server);
        let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
        let (header, records) =
            transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
        canonical.push(transcript::canonical_journal(&records));
        let clock = ScriptedClock::at(UnixTime(header.genesis));
        let mut ledger = twin_on(&dir, clock.clone());
        let handle = ledger.journal_handle();
        let seated = ledger
            .seat_for(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("seat: {e}"));
        let mut replay = TableServer::new(
            Box::new(seated),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            Box::new(clock.clone()),
        );
        transcript::replay(&records, &mut replay, &clock)
            .unwrap_or_else(|e| unreachable!("replay: {e}"));
        assert_eq!(json!(replay.snapshot()), committed["state"]);
        assert_eq!(handle.envelopes(), journal(&dir).0);
    }
    assert_eq!(outcomes[0], outcomes[1]);
    assert_eq!(
        canonical[0], canonical[1],
        "same-seed canonical journal determinism (browser parity belongs to MB-02)"
    );
}

/// Ignored regression for the missing prerequisite: a retained, authentic Accepted
/// journal prefix must survive restart before recovery of its draw can even begin.
/// This is a synthetic interruption at the export boundary, not a claim of an MCP
/// accept/settle fault injector. No such injector or durable restart seam exists in S2.
#[test]
#[ignore = "needs shared durable restart restore (runtime.rs::archive); MB-01 recovery pending"]
fn restart_preserves_an_accepted_unsettled_book_for_recovery() {
    let (dir, server, mut client) = started("mb01-recovery", true);
    buy(&mut client);
    let committed = step(&mut client, "commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    drop(client);
    drop(server);
    let rows = journal(&dir).0;
    let accepted = rows
        .iter()
        .position(|row| matches!(&row.event, EconomicEvent::Accepted(_)))
        .unwrap_or_else(|| unreachable!("accepted journal event"));
    let prefix = craps_terminal::economy::journal::store::to_jsonl(&rows[..=accepted])
        .unwrap_or_else(|e| unreachable!("prefix encode: {e}"));
    std::fs::write(dir.join("journal.jsonl"), prefix)
        .unwrap_or_else(|e| unreachable!("prefix: {e}"));
    let projection = journal(&dir).1;
    assert!(
        projection
            .state()
            .books
            .values()
            .any(|book| book.status
                == craps_terminal::economy::journal::ledger::BookStatus::Accepted),
        "accepted and unsettled precondition"
    );
    let seed = dir.with_extension("seed");
    let _restarted = serve_with(
        &dir,
        &[
            "--house-donation",
            "1000000000",
            "--seed-file",
            seed.to_str().unwrap_or_default(),
        ],
    );
    let restored = journal(&dir).0;
    assert!(restored.iter().any(|row| row == &rows[accepted]),
        "S2 archived the accepted book and started fresh; shared runtime recovery is required before MB-01 can accept this journey");
}

// Retained and integrated from the earlier standby handoff at 1cdd4754.
#[test]
fn bought_cards_follow_table_chance_and_no_draw_is_public_before_commit() {
    let (dir, _server, mut client) = started("mb01-hidden-sequence", true);
    step(&mut client, "select_chip", &json!({"value": 1}));
    let mut generator = Generator::new(edge_table_server::seat::table_seed(
        &[0x6d; 32],
        DEVELOPMENT,
        GAME,
        0,
    ));
    let mut purchases = Vec::new();
    let mut expected_states = Vec::new();
    // Refused purchases must not consume card chance; clear and undo must not rewind it.
    for removal in [Some("clear"), Some("undo"), None] {
        let bought = step(
            &mut client,
            "place",
            &json!({"target": "cards", "chips": 1}),
        );
        assert!(bought["ok"].is_object(), "{bought}");
        let expected = json!({"price": 1, "cards": [generator.card().numbers]});
        assert_eq!(chance_state(&bought["state"]["game"]), expected);
        purchases.push(expected.clone());
        expected_states.push(expected);
        if let Some(removal) = removal {
            let removed = step(&mut client, removal, &json!({}));
            let empty = json!({"price": 1, "cards": []});
            assert_eq!(chance_state(&removed["state"]["game"]), empty);
            expected_states.push(empty);
            let refused = step(
                &mut client,
                "place",
                &json!({"target": "cards", "chips": 2}),
            );
            assert_eq!(refused["refused"]["rule"], "A6", "{refused}");
            assert_eq!(refused["state"]["book"], json!({}));
        }
    }
    let quoted = step(&mut client, "quote", &json!({}));
    assert_eq!(quoted["ok"]["quote"]["admissibility"], json!({"ok": true}));
    let drawn = step(
        &mut client,
        "commit",
        &json!({"quote_id": quoted["ok"]["quote"]["quote_id"]}),
    );
    let events = drawn["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("{drawn}"));
    let kinds: Vec<_> = events
        .iter()
        .map(|e| e["kind"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        kinds,
        [
            "committed",
            "accepted",
            "outcome_determined",
            "game_state",
            "settled",
            "credited"
        ],
        "grill Q62: the outcome, then the draw facts, then the money (MB-29)"
    );
    assert_eq!(drawn["state"]["balance"], support::journal_available(&dir));
    // Scan the completed stream's entire prefix, including quote and any events the
    // commit call itself could have emitted before committed.
    let stream = step(&mut client, "events", &json!({"since": 0}));
    let stream = stream["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("events"));
    let first_commit = stream
        .iter()
        .position(|e| e["kind"] == "committed")
        .unwrap_or_else(|| unreachable!("commit event"));
    let precommit = &stream[..first_commit];
    let published_states: Vec<Value> = precommit
        .iter()
        .filter(|e| e["kind"] == "game_state")
        .map(|e| chance_state(&e["state"]))
        .collect();
    assert_eq!(
        published_states, expected_states,
        "every published card state is reconstructed"
    );
    for event in precommit {
        assert_ne!(event["kind"], "outcome_determined");
        assert_no_draw_fields(event);
    }
    record_legacy(
        "hidden-state.json",
        &json!({
            "house_donation_atomic": 1_000_000_000, "rebuilt_purchases": purchases,
            "precommit_events": precommit, "commit": drawn,
            "scope": "all admitted layouts; draw-bearing fields are absent before committed; card numbers are public"
        }),
    );
}

fn assert_no_draw_fields(value: &Value) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                assert!(
                    !["balls", "bonus", "card_returns", "outcome", "draw"].contains(&key.as_str()),
                    "future draw field {key}: {value}"
                );
                assert_no_draw_fields(value);
            }
        }
        Value::Array(values) => values.iter().for_each(assert_no_draw_fields),
        _ => {}
    }
}

fn record_legacy(name: &str, value: &Value) {
    if std::env::var_os("EDGE_MB01_RECORD").is_some() {
        std::fs::write(
            evidence(name),
            serde_json::to_string_pretty(value).unwrap_or_default(),
        )
        .unwrap_or_else(|e| unreachable!("record prior journey: {e}"));
    }
}

/// Rebuild ADR 0003 independently of the production `table_seed` helper.
fn independently_rebuilt_first_card() -> Card {
    use sha2::{Digest as _, Sha256};
    let digest = Sha256::new()
        .chain_update(b"edge-table-server-table-chance-v1")
        .chain_update(SEED)
        .chain_update(DEVELOPMENT.0.to_be_bytes())
        .chain_update(9_u64.to_be_bytes()) // mega-ball's byte length
        .chain_update(GAME.as_bytes())
        .chain_update(0_u64.to_be_bytes()) // first opening
        .finalize();
    let bytes: [u8; 8] = digest[..8]
        .try_into()
        .unwrap_or_else(|e| unreachable!("seed prefix: {e}"));
    Generator::new(u64::from_be_bytes(bytes)).card()
}

fn transport_round(dir: &Path, mut call: impl FnMut(&str, &Value) -> Value) -> Vec<Value> {
    let before = journal(dir).0;
    let mut events = Vec::<PublicEvent>::new();
    let mut replies = Vec::new();
    for (tool, arguments) in [
        ("open_table", json!({"game": GAME})),
        ("select_chip", json!({"value": 1})),
        ("place", json!({"target": "cards", "chips": 2})),
        ("place", json!({"target": "cards", "chips": 1})),
        ("quote", json!({})),
        ("commit", json!({})),
    ] {
        let reply = call(tool, &arguments);
        let delta: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
            .unwrap_or_else(|e| unreachable!("events: {e}: {reply}"));
        events.extend(delta);
        assert_eq!(
            json!(Snapshot::fold(&events)),
            reply["state"],
            "{tool} fold"
        );
        if tool != "commit" {
            assert_no_draw_fields(&reply);
            assert_eq!(journal(dir).0, before, "no economic writes before commit");
        }
        replies.push(reply);
    }
    replies
}

fn retain_transport(dir: &Path, label: &str, replies: &[Value]) {
    if let Some(destination) = std::env::var_os("MB01_EVIDENCE_DIR") {
        let destination = PathBuf::from(destination);
        std::fs::create_dir_all(&destination)
            .unwrap_or_else(|e| unreachable!("transport evidence: {e}"));
        std::fs::write(
            destination.join(format!("{label}-round.json")),
            serde_json::to_vec_pretty(replies)
                .unwrap_or_else(|e| unreachable!("transport JSON: {e}")),
        )
        .unwrap_or_else(|e| unreachable!("transport replies: {e}"));
        for name in ["transcript.jsonl", "journal.jsonl"] {
            std::fs::copy(dir.join(name), destination.join(format!("{label}-{name}")))
                .unwrap_or_else(|e| unreachable!("transport raw evidence: {e}"));
        }
    }
}

#[test]
fn browser_and_mcp_have_identical_layouts_draws_and_canonical_journals() {
    let mut canonical = Vec::new();
    let mut draws = Vec::new();
    let mut journals = Vec::new();
    for label in ["mcp", "browser"] {
        let dir = state_dir(&format!("mb01-transport-{label}"));
        let seed = dir.with_extension("seed");
        std::fs::write(&seed, "6d".repeat(32))
            .unwrap_or_else(|e| unreachable!("transport seed: {e}"));
        let server = serve_with(
            &dir,
            &[
                "--seed-file",
                seed.to_str().unwrap_or_default(),
                "--house-donation",
                "1000000000",
            ],
        );
        let replies = if label == "browser" {
            let mut socket = support::socket::Socket::connect(&server.url, &dir);
            transport_round(&dir, |tool, args| socket.call(tool, args))
        } else {
            let mut client = Client::connect(&server);
            transport_round(&dir, |tool, args| client.call(tool, args))
        };
        assert_eq!(replies[2]["refused"]["rule"], "A6");
        assert_eq!(replies[2]["refused"]["reason"], "A6 Lundberg");
        assert_eq!(
            json!(numbers(&replies[3]["state"]["game"]["cards"])),
            json!([independently_rebuilt_first_card().numbers])
        );
        assert_eq!(
            replies[4]["ok"]["quote"]["admissibility"],
            json!({"ok": true})
        );
        assert!(replies[5]["ok"].is_object(), "{}", replies[5]);
        assert_eq!(replies[5]["state"]["balance"], journal_available(&dir));
        let text = std::fs::read_to_string(dir.join("transcript.jsonl"))
            .unwrap_or_else(|e| unreachable!("transport transcript: {e}"));
        let (_, records) =
            transcript::parse(&text).unwrap_or_else(|e| unreachable!("transport parse: {e}"));
        canonical.push(transcript::canonical_journal(&records));
        draws.push(replies[5]["events"][2]["outcome"].clone());
        // Genesis timestamps can differ across servers; the actual round payloads must agree.
        journals.push(
            journal(&dir)
                .0
                .into_iter()
                .filter(|row| matches!(row.event.kind(), "accepted" | "settled" | "finalized"))
                .map(|row| json!(row.event))
                .collect::<Vec<_>>(),
        );
        retain_transport(&dir, label, &replies);
    }
    assert_eq!(draws[0], draws[1], "same seed fixes both draws");
    assert_eq!(
        canonical[0], canonical[1],
        "browser/MCP canonical journal parity"
    );
    assert_eq!(
        journals[0], journals[1],
        "browser/MCP round economics parity"
    );
}

/// The replay's twin ledger runs on the replay's clock (Codex review codex-2938831a, finding 2):
/// `transcript::replay` sets the clock it is given before each command, so a twin on a clock of its
/// own would never see an economic hour the live journey crossed.
#[test]
fn the_replay_twin_runs_on_the_replay_clock() {
    let (dir, server, client) = started("mb01-twin-clock", true);
    drop(client);
    drop(server);
    let clock = ScriptedClock::at(UnixTime(header(&dir).genesis));
    let mut ledger = twin_on(&dir, clock.clone());
    let handle = ledger.journal_handle();
    let before = handle.envelopes().len();
    clock.advance(3 * 3600);
    let read = ledger
        .account(DEVELOPMENT, AccountOp::Read)
        .unwrap_or_else(|e| unreachable!("account: {e}"));
    assert!(read.is_ok(), "the account read was refused");
    assert!(
        handle.envelopes().len() > before,
        "the twin did not see the replay clock cross three economic hours"
    );
}
