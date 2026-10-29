//! Playback Rates (CM-47; spec "Playback Rates", ADR 0004): `set_rate` (the browser's `>`) sets
//! the session's rate, shared by every viewer, from the next round. A rate sets only when a
//! round's Result is revealed: it never changes an outcome, a quote, a credit, a limit or a
//! reservation. Ultra stays unavailable until CM-51.
mod support;

use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::Rate,
    server::{Command, Identity, TableServer},
    tools,
};
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde_json::{json, Value};
use support::{
    reach::{issue, Mcp},
    serve,
    socket::authority,
    state_dir,
};

fn server(seed: u8) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    server.execute(
        "test",
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    server
}

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

fn event<'a>(reply: &'a Value, kind: &str) -> Option<&'a Value> {
    reply["events"]
        .as_array()
        .and_then(|events| events.iter().find(|e| e["kind"] == kind))
}

/// A commit reply's Result offset from its Commit (`reveal_at − at`), in milliseconds, if
/// the round was admitted.
fn pace_ms(reply: &Value) -> Option<u64> {
    let at = event(reply, "committed").and_then(|e| e["at"].as_u64())?;
    let reveal = event(reply, "outcome_determined").and_then(|e| e["reveal_at"].as_u64())?;
    Some(reveal - at)
}

fn reveal_offset_ms(reply: &Value) -> u64 {
    pace_ms(reply).unwrap_or_else(|| unreachable!("no stamped round in {reply}"))
}

/// One spin of a chip on red: the Result's offset from the Commit in seconds, and the rate
/// the round was committed at.
fn spin(server: &mut TableServer) -> (f64, Value) {
    run(
        server,
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    );
    let reply = run(server, Command::Commit { quote_id: None });
    #[expect(clippy::cast_precision_loss, reason = "milliseconds of one round")]
    let offset = reveal_offset_ms(&reply) as f64 / 1000.0;
    (
        offset,
        event(&reply, "committed").map_or(Value::Null, |e| e["rate"].clone()),
    )
}

#[test]
fn set_rate_applies_from_the_next_round_and_every_round_keeps_the_rate_it_was_committed_at() {
    let mut table = server(4);
    assert_eq!(
        table.snapshot().rate,
        Rate::Normal,
        "a session starts at Normal"
    );
    let (normal, rate) = spin(&mut table);
    assert_eq!(rate, "normal");
    assert!((14.0..=15.6).contains(&normal), "{normal}");

    let reply = run(&mut table, Command::SetRate { rate: Rate::Turbo });
    assert_eq!(reply["ok"]["rate"], "turbo", "{reply}");
    assert_eq!(reply["state"]["rate"], "turbo");
    assert_eq!(
        event(&reply, "rate_changed").map(|e| &e["rate"]),
        Some(&json!("turbo"))
    );
    for _ in 0..5 {
        let (turbo, rate) = spin(&mut table);
        assert_eq!(rate, "turbo");
        assert!((7.3..=8.4).contains(&turbo), "{turbo}");
    }

    // Back to Normal by the same command: again from the next round.
    run(&mut table, Command::SetRate { rate: Rate::Normal });
    let (normal, rate) = spin(&mut table);
    assert_eq!(rate, "normal");
    assert!((14.0..=15.6).contains(&normal), "{normal}");
}

#[test]
fn ultra_is_refused_until_runs_arrive_and_the_same_rate_changes_nothing() {
    let mut table = server(4);
    let refused = run(&mut table, Command::SetRate { rate: Rate::Ultra });
    assert_eq!(refused["refused"]["rule"], "rate_unavailable", "{refused}");
    assert_eq!(refused["state"]["rate"], "normal");
    // A refused key is part of the public stream, as every refused edit is.
    assert!(event(&refused, "refused").is_some());

    let same = run(&mut table, Command::SetRate { rate: Rate::Normal });
    assert_eq!(same["ok"]["rate"], "normal");
    assert!(event(&same, "rate_changed").is_none(), "{same}");
}

#[test]
fn set_rate_needs_a_table_and_the_rate_survives_reopening_it() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [4; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let identity = Identity {
        id: DEVELOPMENT,
        name: "dev".into(),
        label: "agent".into(),
    };
    let mut bare = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        identity,
        Box::new(clock),
    );
    let refused = run(&mut bare, Command::SetRate { rate: Rate::Turbo });
    assert_eq!(refused["refused"]["rule"], "no_table", "{refused}");

    let mut table = server(4);
    run(&mut table, Command::SetRate { rate: Rate::Turbo });
    let reopened = run(
        &mut table,
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    assert_eq!(
        reopened["state"]["rate"], "turbo",
        "the rate is the session's, not the table's"
    );
}

#[test]
fn the_set_rate_tool_is_the_chevron_key() {
    assert_eq!(
        tools::command("set_rate", &json!({"rate": "turbo"})),
        Ok(Command::SetRate { rate: Rate::Turbo })
    );
    assert!(tools::command("set_rate", &json!({"rate": "warp"})).is_err());
    assert!(tools::command("set_rate", &json!({})).is_err());
    let listed = tools::list()
        .into_iter()
        .find(|tool| tool["name"] == "set_rate")
        .unwrap_or_default();
    assert_eq!(
        listed["inputSchema"]["properties"]["rate"]["enum"],
        json!(["normal", "turbo", "ultra"])
    );
    assert!(
        listed["description"]
            .as_str()
            .is_some_and(|d| d.starts_with('>')),
        "{listed}"
    );
}

/// A random book of one to six targets from a spread of families, in whole chips.
fn random_book(rng: &mut StdRng) -> Vec<(String, u32)> {
    const TARGETS: [&str; 14] = [
        "straight-17",
        "straight-0",
        "straight-00",
        "split-17-20",
        "split-0-00",
        "corner-17",
        "red",
        "black",
        "odd",
        "even",
        "dozen-1",
        "column-2",
        "low",
        "high",
    ];
    (0..rng.random_range(1..=6))
        .map(|_| {
            let target = TARGETS[rng.random_range(0..TARGETS.len())];
            (target.to_owned(), rng.random_range(1..=4))
        })
        .collect()
}

/// What a round is worth, whatever its pace: the quote, the admission, the outcome and its
/// returns, the settlement and the credit, and the live maximum of every target touched;
/// and, beside it, its reveal offset in milliseconds (the pace).
fn economics(table: &mut TableServer, book: &[(String, u32)], chip: i64) -> (Value, Option<u64>) {
    run(table, Command::SelectChip { value: chip });
    let mut placed = Vec::new();
    for (target, chips) in book {
        placed.push(
            run(
                table,
                Command::Place {
                    target: target.clone(),
                    chips: *chips,
                },
            )["state"]["balance"]
                .clone(),
        );
    }
    let limits: Vec<Value> = book
        .iter()
        .map(|(target, _)| {
            run(
                table,
                Command::QuoteTarget {
                    target: target.clone(),
                },
            )["ok"]
                .clone()
        })
        .collect();
    let quote = run(table, Command::Quote)["ok"].clone();
    let reply = run(
        table,
        Command::Commit {
            quote_id: quote["quote"]["quote_id"].as_str().map(str::to_owned),
        },
    );
    let strip = |kind: &str| {
        let mut e = event(&reply, kind).cloned().unwrap_or(Value::Null);
        if let Value::Object(map) = &mut e {
            for stamp in ["seq", "at", "reveal_at", "rate"] {
                map.remove(stamp);
            }
        }
        e
    };
    let account = run(table, Command::Account)["ok"].clone();
    let worth = json!({
        "reservations": placed,
        "limits": limits,
        "quote": quote,
        "committed": strip("committed"),
        "accepted": strip("accepted"),
        "outcome": strip("outcome_determined"),
        "settled": strip("settled"),
        "credited": strip("credited"),
        "refused": reply["refused"],
        "account": account,
    });
    (worth, pace_ms(&reply))
}

#[test]
fn a_rate_never_changes_a_quote_an_outcome_a_credit_a_limit_or_a_reservation() {
    // The same random books on two ledgers of the same seed, one session at Normal and one
    // switching to Turbo: every economic fact is identical; only the reveal's pace differs.
    for seed in [11_u64, 29, 47] {
        let mut rng = StdRng::seed_from_u64(seed);
        let ledger_seed = u8::try_from(seed).unwrap_or(1);
        let mut normal = server(ledger_seed);
        let mut turbo = server(ledger_seed);
        run(&mut turbo, Command::SetRate { rate: Rate::Turbo });
        let mut differed = false;
        for round in 0..25 {
            let book = random_book(&mut rng);
            let chip = [10, 50, 100, 500][rng.random_range(0..4)];
            let (a, n) = economics(&mut normal, &book, chip);
            let (b, t) = economics(&mut turbo, &book, chip);
            assert_eq!(a, b, "seed {seed} round {round}: {book:?}");
            assert!(a["outcome"]["outcome"]["pocket"].is_string(), "{a}");
            differed |= n != t;
            // Switching the Turbo session's rate between rounds changes nothing either.
            if round % 7 == 3 {
                let back = if turbo.snapshot().rate == Rate::Turbo {
                    Rate::Normal
                } else {
                    Rate::Turbo
                };
                run(&mut turbo, Command::SetRate { rate: back });
            }
        }
        assert!(differed, "the reveals were paced differently");
    }
}

#[test]
fn an_agent_sets_the_rate_over_mcp_mid_session_and_every_viewer_sees_it() {
    let dir = state_dir("rates-mcp");
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "agent", "--role", "writer"],
    );
    let eve = issue(
        &dir,
        &[
            "--name",
            "eve",
            "--label",
            "human",
            "--role",
            "watcher",
            "--sessions",
            "alice",
        ],
    );
    let server = serve(&dir);
    let authority = authority(&server.url);
    let mut agent = Mcp::open(&authority, &alice).unwrap_or_else(|s| unreachable!("{s}"));
    let mut watcher = Mcp::open(&authority, &eve).unwrap_or_else(|s| unreachable!("{s}"));
    agent.call("open_table", &json!({"game": "american-roulette"}));
    agent.call("place", &json!({"target": "red"}));
    let first = agent.call("commit", &json!({}));
    assert!(
        (14_000..=15_600).contains(&reveal_offset_ms(&first)),
        "{first}"
    );

    let set = agent.call("set_rate", &json!({"rate": "turbo"}));
    assert_eq!(set["ok"]["rate"], "turbo", "{set}");
    let seen = watcher.call("state", &json!({}));
    assert_eq!(
        seen["state"]["rate"], "turbo",
        "the rate is shared by every viewer: {seen}"
    );

    agent.call("place", &json!({"target": "red"}));
    let second = agent.call("commit", &json!({}));
    assert_eq!(
        event(&second, "committed").map(|e| &e["rate"]),
        Some(&json!("turbo"))
    );
    assert!(
        (7_300..=8_400).contains(&reveal_offset_ms(&second)),
        "{second}"
    );

    let ultra = agent.call("set_rate", &json!({"rate": "ultra"}));
    assert_eq!(ultra["refused"]["rule"], "rate_unavailable", "{ultra}");
}
