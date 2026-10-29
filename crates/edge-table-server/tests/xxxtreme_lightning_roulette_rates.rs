//! Stormglass Roulette's Playback Rates (XLR-07; ADR 0004, CM-47's property test on this
//! table): Normal and Turbo are the table's rates, Turbo the reference's Fast. A rate sets
//! only when a spin's Result is revealed: it never changes an outcome, a quote, a credit, a
//! limit or a reservation. Ultra is refused until XLR-22.
mod support;

use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::Rate,
    server::{Command, Identity, TableServer},
};
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde_json::{json, Value};
use support::{
    reach::{issue, Mcp},
    serve,
    socket::authority,
    state_dir,
};

const GAME: &str = "xxxtreme-lightning-roulette";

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
    server.execute("test", Command::OpenTable { game: GAME.into() });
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

/// A commit reply's Result offset from its Commit, in ms, if the spin was admitted.
fn pace_ms(reply: &Value) -> Option<u64> {
    let at = event(reply, "committed").and_then(|e| e["at"].as_u64())?;
    let reveal = event(reply, "outcome_determined").and_then(|e| e["reveal_at"].as_u64())?;
    Some(reveal - at)
}

/// The bands' Result row for the spin's branch at `rate`, widened by its tolerance, in ms
/// (spec "The reveal plan": Normal desktop and Fast desktop rows).
fn result_row(rate: &str, reply: &Value) -> (u64, u64) {
    let outcome = event(reply, "outcome_determined").map_or(Value::Null, |e| e["outcome"].clone());
    let count = |key: &str| outcome[key].as_array().map_or(0, Vec::len);
    let branch = if count("restrikes") > 0 {
        2
    } else {
        usize::from(count("forks") > 0)
    };
    let rows = if rate == "normal" {
        [(14_023, 17_072), (16_727, 21_447), (15_627, 21_986)]
    } else {
        [(10_186, 13_294), (14_408, 16_296), (14_195, 17_356)]
    };
    rows[branch]
}

/// The table's targets, one to six of which make a random book: straights (zero
/// included), splits, streets, corners, first four, a line and the outside bets.
const TARGETS: [&str; 18] = [
    "straight-17",
    "straight-0",
    "straight-36",
    "split-17-20",
    "split-0-1",
    "street-1",
    "zero-street-1",
    "corner-1",
    "first-four",
    "line-1",
    "red",
    "black",
    "odd",
    "even",
    "dozen-1",
    "column-2",
    "low",
    "high",
];

fn random_book(rng: &mut StdRng) -> Vec<(String, u32)> {
    let mut book: Vec<(String, u32)> = (0..rng.random_range(1..=6))
        .map(|_| {
            let target = TARGETS[rng.random_range(0..TARGETS.len())];
            (target.to_owned(), rng.random_range(1..=4))
        })
        .collect();
    // Every book has a straight up: the strikes pay on straights.
    if !book.iter().any(|(t, _)| t.starts_with("straight-")) {
        TARGETS[rng.random_range(0..3)].clone_into(&mut book[0].0);
    }
    book
}

/// What a spin is worth, whatever its pace: the reservations, the live limits, the quote,
/// the admission, the outcome and its returns, the settlement, the credit and the account;
/// beside it, its reveal offset in ms.
fn economics(table: &mut TableServer, book: &[(String, u32)], chip: i64) -> (Value, Option<u64>) {
    run(table, Command::SelectChip { value: chip });
    let placed: Vec<Value> = book
        .iter()
        .map(|(target, chips)| {
            run(
                table,
                Command::Place {
                    target: target.clone(),
                    chips: *chips,
                },
            )["state"]["balance"]
                .clone()
        })
        .collect();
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
    // at Turbo (switching now and then): every economic fact is identical; only the pace
    // of the reveal differs, by 4.15 s before the jitter and the clamp.
    for seed in [11_u64, 29, 47] {
        let mut rng = StdRng::seed_from_u64(seed);
        let ledger_seed = u8::try_from(seed).unwrap_or(1);
        let mut normal = server(ledger_seed);
        let mut turbo = server(ledger_seed);
        run(&mut turbo, Command::SetRate { rate: Rate::Turbo });
        let mut faster = 0;
        let mut admitted = 0;
        for round in 0..25 {
            let book = random_book(&mut rng);
            // Small chips: a straight's live maximum (A1) is a few units at this table, and
            // the table's hourly exposure (A2) fills on a clock that never moves. Refusals
            // are economic facts too, and equal at both rates.
            let chip = [10, 10, 10, 50][rng.random_range(0..4)];
            let at_turbo = turbo.snapshot().rate == Rate::Turbo;
            let (a, n) = economics(&mut normal, &book, chip);
            let (b, t) = economics(&mut turbo, &book, chip);
            assert_eq!(a, b, "seed {seed} round {round}: {book:?}");
            if round % 7 == 3 {
                let back = if at_turbo { Rate::Normal } else { Rate::Turbo };
                run(&mut turbo, Command::SetRate { rate: back });
            }
            if a["outcome"]["outcome"]["pocket"].is_string() {
                admitted += 1;
            } else {
                assert_eq!(n, t, "a refused spin has no pace");
                continue;
            }
            if at_turbo {
                let (n, t) = (n.unwrap_or(0), t.unwrap_or(0));
                assert!(n > t + 3_000, "seed {seed} round {round}: {n} vs {t}");
                faster += 1;
            } else {
                assert_eq!(n, t, "the same rate paces the same spin the same");
            }
        }
        assert!(
            admitted >= 15,
            "seed {seed}: most books were admitted ({admitted})"
        );
        assert!(
            faster >= 8,
            "seed {seed}: admitted rounds ran at Turbo ({faster})"
        );
    }
}

#[test]
fn an_agent_sets_turbo_over_mcp_and_ultra_is_refused_until_its_ticket() {
    let dir = state_dir("xlr-rates-mcp");
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "agent", "--role", "writer"],
    );
    let server = serve(&dir);
    let authority = authority(&server.url);
    let mut agent = Mcp::open(&authority, &alice).unwrap_or_else(|s| unreachable!("{s}"));
    agent.call("open_table", &json!({"game": GAME}));
    agent.call("place", &json!({"target": "straight-17"}));
    let first = agent.call("commit", &json!({}));
    let (lo, hi) = result_row("normal", &first);
    let normal = pace_ms(&first).unwrap_or_default();
    assert!((lo..=hi).contains(&normal), "{normal}: {first}");

    let set = agent.call("set_rate", &json!({"rate": "turbo"}));
    assert_eq!(set["ok"]["rate"], "turbo", "{set}");
    for _ in 0..4 {
        agent.call("place", &json!({"target": "straight-17"}));
        let spin = agent.call("commit", &json!({}));
        assert_eq!(
            event(&spin, "committed").map(|e| &e["rate"]),
            Some(&json!("turbo"))
        );
        let (lo, hi) = result_row("turbo", &spin);
        let turbo = pace_ms(&spin).unwrap_or_default();
        assert!((lo..=hi).contains(&turbo), "{turbo}: {spin}");
    }

    let ultra = agent.call("set_rate", &json!({"rate": "ultra"}));
    assert_eq!(ultra["refused"]["rule"], "rate_unavailable", "{ultra}");
    assert_eq!(ultra["state"]["rate"], "turbo");
}
