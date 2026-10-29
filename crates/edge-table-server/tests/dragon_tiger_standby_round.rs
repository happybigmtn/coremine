//! DT-02 settlement and replay at the public `TableServer` seam. The Rust rules are the
//! independent oracle; the browser contains no settlement implementation.
use craps_terminal::{
    dragon_tiger::rules::{settle_book, Bet, Table},
    economy::{
        clock::{Clock, ScriptedClock, UnixTime},
        journal::events::EconomicEvent,
    },
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    games::dragon_tiger::{outcome, roster::target_id},
    seat::table_seed,
    server::{Command, Identity, TableServer},
    transcript,
};
use serde_json::Value;
use std::collections::BTreeMap;

const GENESIS: i64 = 1_792_000_000;

fn server(seed: [u8; 32]) -> (TableServer, JournalHandle, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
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
    (server, journal, clock)
}

fn run(server: &mut TableServer, command: Command) -> Value {
    let reply = server.execute("test", command).to_json();
    assert!(reply["ok"].is_object(), "{reply}");
    reply
}

fn book() -> BTreeMap<Bet, i64> {
    [
        (Bet::Dragon, 100),
        (Bet::Tiger, 100),
        (Bet::Tie, 100),
        (Bet::SuitedTie, 100),
    ]
    .into_iter()
    .collect()
}

fn first_hand(seed: [u8; 32]) -> Value {
    let (mut server, journal, _) = server(seed);
    run(
        &mut server,
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
    );
    run(&mut server, Command::SelectChip { value: 100 });
    for bet in Bet::ALL {
        run(
            &mut server,
            Command::Place {
                target: target_id(bet).into(),
                chips: 1,
            },
        );
    }
    let committed = run(&mut server, Command::Commit { quote_id: None });
    let events = committed["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("events"));
    let outcome = &events
        .iter()
        .find(|e| e["kind"] == "outcome_determined")
        .unwrap_or_else(|| unreachable!("outcome: {committed}"))["outcome"];
    let round = outcome::hand(outcome).unwrap_or_else(|e| unreachable!("hand: {e}"));
    let expected = settle_book(
        &book(),
        craps_terminal::dragon_tiger::rules::Round {
            dragon: round.dragon,
            tiger: round.tiger,
        },
    )
    .unwrap_or_else(|e| unreachable!("settle: {e}"));
    let rows = outcome["settlement"]
        .as_array()
        .unwrap_or_else(|| unreachable!("rows"));
    assert_eq!(rows.len(), expected.len());
    for settlement in &expected {
        let target = target_id(settlement.bet);
        let row = rows
            .iter()
            .find(|row| row["target"] == target)
            .unwrap_or_else(|| unreachable!("{target}"));
        assert_eq!(row["stake"], settlement.stake);
        assert_eq!(row["gross"], settlement.gross);
        assert_eq!(
            row["kind"],
            if settlement.half_return {
                "half_back"
            } else if settlement.gross > 0 {
                "win"
            } else {
                "lost"
            }
        );
    }
    let gross: i64 = expected.iter().map(|s| s.gross).sum();
    assert_eq!(outcome["total"]["gross"], gross);
    assert_eq!(outcome["total"]["stake"], 400);
    assert_eq!(outcome["total"]["net"], gross - 400);
    let settled = journal
        .envelopes()
        .into_iter()
        .find_map(|envelope| match envelope.event {
            EconomicEvent::Settled(s) => Some(s),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("economy settled"));
    assert_eq!(
        settled.gross.0, gross,
        "economy and per-target returns agree"
    );
    outcome.clone()
}

#[test]
fn one_thousand_seeded_hands_match_the_rust_settlement_and_economy_gross() {
    for seed in 0..1_000_u64 {
        let mut root = [0_u8; 32];
        root[..8].copy_from_slice(&seed.to_le_bytes());
        first_hand(root);
    }
}

#[test]
fn a_searched_origin_seed_serves_a_real_suited_tie_paying_both_tie_bets() {
    let root = (0..10_000_u64)
        .find_map(|seed| {
            let mut root = [0_u8; 32];
            root[..8].copy_from_slice(&seed.to_le_bytes());
            let table = Table::new(table_seed(&root, DEVELOPMENT, "dragon-tiger", 0));
            let round = table.prepare_continuation().ok()?.round();
            (round.dragon == round.tiger).then_some(root)
        })
        .unwrap_or_else(|| unreachable!("a suited tie seed in bounded search"));
    let outcome = first_hand(root);
    assert_eq!(outcome["winner"], "suited_tie");
    let rows = outcome["settlement"]
        .as_array()
        .unwrap_or_else(|| unreachable!("rows"));
    for target in ["tie", "suited_tie"] {
        assert_eq!(
            rows.iter()
                .find(|row| row["target"] == target)
                .unwrap_or_else(|| unreachable!("{target}"))["kind"],
            "win"
        );
    }
}

#[test]
fn transcript_replay_and_twin_servers_preserve_the_chain_across_two_reopens() {
    let seed = [0x42; 32];
    let (mut original, journal, clock) = server(seed);
    let (mut twin, twin_journal, _) = server(seed);
    let commands = [
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
        Command::SelectChip { value: 100 },
        Command::Place {
            target: "dragon".into(),
            chips: 1,
        },
        Command::Commit { quote_id: None },
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
        Command::Rebet,
        Command::Commit { quote_id: None },
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
        Command::Rebet,
        Command::Commit { quote_id: None },
    ];
    for command in commands {
        let reply = run(&mut original, command.clone());
        let other = run(&mut twin, command);
        assert_eq!(
            reply["state"], other["state"],
            "same commands and seed, including reopens"
        );
        assert_eq!(reply["ok"], other["ok"]);
        assert_eq!(
            transcript::canonical_journal(original.transcript()),
            transcript::canonical_journal(twin.transcript()),
            "only pacing timestamps may differ"
        );
    }
    assert_eq!(journal.envelopes(), twin_journal.envelopes());
    let mut jsonl = transcript::line(&transcript::Header::local(
        GENESIS,
        edge_table_server::backend::local::seed_digest(&seed),
    ))
    .unwrap_or_else(|e| unreachable!("header: {e}"));
    for record in original.transcript() {
        jsonl.push_str(&transcript::line(record).unwrap_or_else(|e| unreachable!("record: {e}")));
    }
    let (_, records) = transcript::parse(&jsonl).unwrap_or_else(|e| unreachable!("parse: {e}"));
    let (mut replayed, replayed_journal, replayed_clock) = server(seed);
    transcript::replay(&records, &mut replayed, &replayed_clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(original.snapshot(), replayed.snapshot());
    assert_eq!(journal.envelopes(), replayed_journal.envelopes());
    assert_eq!(
        transcript::canonical_journal(original.transcript()),
        transcript::canonical_journal(replayed.transcript())
    );
    assert_eq!(clock.now(), replayed_clock.now());
}

// Red on the `Exact::decimal` overflow (hooks.rs, shared), held by S27 item 5: see seam/issues/27-s21-follow-ups-prices-and-fees.md; not this slot's.
#[test]
fn ten_thousand_accepted_hands_have_no_internal_settlement_failure() {
    // Keep each ledger bounded while testing real economy acceptance and settlement.
    // Running-shoe SuitedTie is intentionally unpriced, so this continuation soak uses
    // mains; the seeded fresh-shoe test above exercises all four targets.
    for batch in 0..50_u64 {
        let mut seed = [0x73; 32];
        seed[..8].copy_from_slice(&batch.to_le_bytes());
        let (mut server, journal, _) = server(seed);
        run(
            &mut server,
            Command::OpenTable {
                game: "dragon-tiger".into(),
            },
        );
        run(&mut server, Command::SelectChip { value: 50 });
        for n in 0..200 {
            run(
                &mut server,
                Command::Place {
                    target: "dragon".into(),
                    chips: 1,
                },
            );
            let reply = run(&mut server, Command::Commit { quote_id: None });
            let events = reply["events"]
                .as_array()
                .unwrap_or_else(|| unreachable!("events"));
            assert!(
                events.iter().any(|event| event["kind"] == "accepted"),
                "batch {batch}, hand {n}: {reply}"
            );
            let outcome = &events
                .iter()
                .find(|event| event["kind"] == "outcome_determined")
                .unwrap_or_else(|| unreachable!("outcome"))["outcome"];
            let hand = outcome::hand(outcome).unwrap_or_else(|e| unreachable!("{e}"));
            let book = [(Bet::Dragon, 50)].into_iter().collect();
            let expected = settle_book(
                &book,
                craps_terminal::dragon_tiger::rules::Round {
                    dragon: hand.dragon,
                    tiger: hand.tiger,
                },
            )
            .unwrap_or_else(|e| unreachable!("{e}"));
            let gross = expected.iter().map(|row| row.gross).sum::<i64>();
            let settled = events
                .iter()
                .find(|event| event["kind"] == "settled")
                .unwrap_or_else(|| unreachable!("batch {batch}, hand {n}: no settled: {reply}"));
            assert_eq!(settled["gross"], gross);
            assert_eq!(outcome["total"]["gross"], gross);
            assert!(events.iter().any(|event| event["kind"] == "credited"));
        }
        let settled = journal
            .envelopes()
            .iter()
            .filter(|envelope| matches!(envelope.event, EconomicEvent::Settled(_)))
            .count();
        assert_eq!(settled, 200);
    }
}
