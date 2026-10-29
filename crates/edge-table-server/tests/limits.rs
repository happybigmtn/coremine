//! Limits per identity (spec "The agent protocol"; "Identity budgets"): 20 commands a second
//! sustained with bursts of 40, and books per EDGE hour, each refusing at its bound as a
//! value naming the room left. Exact bounds at the limits module's interface (time is passed
//! in); the running server's refusals over MCP after.
mod support;

use craps_terminal::economy::clock::UnixTime;
use edge_table_server::{backend::IdentityId, limits::Limits};
use serde_json::json;
use std::time::{Duration, Instant};
use support::{
    reach::{issue, Mcp},
    serve,
    socket::authority,
    state_dir,
};

const ALICE: IdentityId = IdentityId(1);
const BOB: IdentityId = IdentityId(2);

#[test]
fn a_burst_of_40_then_20_a_second() {
    let mut limits = Limits::default();
    let start = Instant::now();
    for n in 0..40 {
        assert!(
            limits.command(ALICE, start).is_ok(),
            "command {n} of the burst"
        );
    }
    let refused = limits
        .command(ALICE, start)
        .err()
        .unwrap_or_else(|| unreachable!("the 41st in the same instant"));
    assert_eq!(refused.rule, "rate_limit");
    assert_eq!(refused.live_limit, Some(0));
    assert!(
        refused.reason.contains("retry in 50 ms"),
        "{}",
        refused.reason
    );
    assert!(
        limits.command(BOB, start).is_ok(),
        "limits are per identity"
    );

    // 20 a second: one command every 50 ms, and no more.
    let later = start + Duration::from_millis(49);
    assert!(limits.command(ALICE, later).is_err());
    let later = start + Duration::from_millis(50);
    assert!(limits.command(ALICE, later).is_ok());
    assert!(limits.command(ALICE, later).is_err());
    let second = later + Duration::from_secs(1);
    for n in 0..20 {
        assert!(
            limits.command(ALICE, second).is_ok(),
            "{n} of a second's 20"
        );
    }
    assert!(limits.command(ALICE, second).is_err());
    // A long rest refills the burst, never more.
    let rested = second + Duration::from_secs(60);
    for _ in 0..40 {
        assert!(limits.command(ALICE, rested).is_ok());
    }
    assert!(limits.command(ALICE, rested).is_err());
}

#[test]
fn books_per_edge_hour_refuse_at_the_bound_with_the_room_left_until_the_hour_ends() {
    let mut limits = Limits::default();
    // 2026-10-20 10:59:30 UTC: the EDGE hour ends at 11:00:00.
    let now = UnixTime(1_792_493_970);
    let hour_end = 1_792_494_000;
    assert!(limits.books_fit(ALICE, 3, 1, now).is_ok());
    limits.count_books(ALICE, 2, now);
    let run = limits
        .books_fit(ALICE, 3, 2, now)
        .err()
        .unwrap_or_else(|| unreachable!("two more than the one left"));
    assert_eq!(
        (run.used, run.remaining, run.resets_at),
        (2, 1, Some(hour_end))
    );
    assert!(limits.books_fit(ALICE, 3, 1, now).is_ok());
    limits.count_books(ALICE, 1, now);
    let full = limits
        .books_fit(ALICE, 3, 1, now)
        .err()
        .unwrap_or_else(|| unreachable!("at the bound"));
    assert_eq!(full.rule, "books_per_edge_hour");
    assert_eq!(
        (full.used, full.remaining, full.resets_at),
        (3, 0, Some(hour_end))
    );
    assert!(limits.books_fit(BOB, 3, 1, now).is_ok(), "per identity");
    let next_hour = UnixTime(hour_end);
    assert_eq!(
        limits.books_used(ALICE, next_hour),
        0,
        "the hour boundary resets it"
    );
    assert!(limits.books_fit(ALICE, 3, 3, next_hour).is_ok());
}

#[test]
fn the_server_refuses_past_the_rate_as_a_value_and_records_nothing_for_it() {
    let dir = state_dir("limits-rate");
    let token = issue(
        &dir,
        &["--name", "flood", "--label", "agent", "--role", "writer"],
    );
    let server = serve(&dir);
    let mut mcp =
        Mcp::open(&authority(&server.url), &token).unwrap_or_else(|s| unreachable!("{s}"));
    let replies: Vec<_> = (0..70).map(|_| mcp.call("state", &json!({}))).collect();
    assert!(
        replies[..40]
            .iter()
            .all(|reply| reply.get("refused").is_none()),
        "the burst of 40 is served"
    );
    let refused: Vec<_> = replies
        .iter()
        .filter_map(|reply| reply.get("refused"))
        .collect();
    assert!(
        !refused.is_empty(),
        "70 calls in well under a second exceed the rate"
    );
    assert_eq!(refused[0]["rule"], "rate_limit");
    assert_eq!(refused[0]["live_limit"], 0);
    let refused_reply = replies.iter().find(|reply| reply.get("refused").is_some());
    assert!(
        refused_reply.is_some_and(|reply| reply["state"]["schema"] == 2),
        "a refusal still carries the snapshot"
    );
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    assert_eq!(
        transcript.lines().count() - 1,
        replies.len() - refused.len(),
        "a rate-limited call is no command and writes nothing"
    );
}

#[test]
fn the_server_refuses_a_book_past_the_hourly_budget_with_its_room() {
    let dir = state_dir("limits-books");
    let token = issue(
        &dir,
        &[
            "--name",
            "grinder",
            "--label",
            "agent",
            "--role",
            "writer",
            "--books-per-hour",
            "2",
        ],
    );
    let server = serve(&dir);
    let mut mcp =
        Mcp::open(&authority(&server.url), &token).unwrap_or_else(|s| unreachable!("{s}"));
    mcp.call("open_table", &json!({"game": "american-roulette"}));
    for book in 0..2 {
        mcp.call("place", &json!({"target": "red"}));
        let spun = mcp.call("commit", &json!({}));
        assert!(spun["ok"]["intent"].is_number(), "book {book}: {spun}");
    }
    mcp.call("place", &json!({"target": "red"}));
    let refused = mcp.call("commit", &json!({}));
    let budget = &refused["budget"];
    assert_eq!(budget["rule"], "books_per_edge_hour", "{refused}");
    assert_eq!(
        (budget["used"].as_u64(), budget["remaining"].as_u64()),
        (Some(2), Some(0))
    );
    let resets = budget["resets_at"].as_i64().unwrap_or_default();
    assert_eq!(resets % 3600, 0, "the next EDGE hour boundary");
    assert!(refused.get("refused").is_none() && refused.get("ok").is_none());
    assert_eq!(
        refused["state"]["book"],
        json!({"red": 10}),
        "the book stays"
    );
    assert_eq!(refused["state"]["phase"], "open");
}

mod in_flight {
    //! One commit in flight per session: a backend whose book is admitted but not yet
    //! settled (as on devnet) holds the session's next commit.
    use craps_terminal::economy::{
        clock::{ScriptedClock, UnixTime},
        quote::{types::QuoteRequest, validate::ValidateBook},
    };
    use edge_table_server::{
        backend::{
            local::{LocalLedger, DEVELOPMENT},
            AccountOp, AccountResult, BackendError, IdentityId, Intent, LedgerBackend, Lifecycle,
            LiveLimit, QuoteView,
        },
        game::GameRegistry,
        protocol::Unit,
        server::{Command, Identity, TableServer},
    };

    /// The local ledger's quotes and accounts, but a book admitted is never settled.
    struct Pending(LocalLedger);

    impl LedgerBackend for Pending {
        fn name(&self) -> &'static str {
            "pending"
        }
        fn currency(&self) -> Unit {
            self.0.currency()
        }
        fn quote(
            &self,
            identity: IdentityId,
            book: &QuoteRequest,
            rules: &dyn ValidateBook,
        ) -> Result<QuoteView, BackendError> {
            self.0.quote(identity, book, rules)
        }
        fn live_limit(
            &self,
            identity: IdentityId,
            leg: &QuoteRequest,
            rules: &dyn ValidateBook,
        ) -> Result<LiveLimit, BackendError> {
            self.0.live_limit(identity, leg, rules)
        }
        fn admit(&mut self, _: IdentityId, _: &QuoteRequest) -> Result<Intent, BackendError> {
            Ok(Intent(1))
        }
        fn lifecycle(&mut self, _: Intent) -> Vec<Lifecycle> {
            vec![Lifecycle::Accepted {
                book_id: "b1".into(),
                quote_id: "q".into(),
                stake: 10,
                fees: 0,
                expected_cost: "1/1".into(),
                credit: "1/1".into(),
                max_profit: 10,
                run: None,
            }]
        }
        fn account(
            &mut self,
            identity: IdentityId,
            op: AccountOp,
        ) -> Result<AccountResult, BackendError> {
            self.0.account(identity, op)
        }
    }

    #[test]
    fn a_second_commit_while_the_first_is_in_flight_is_refused() {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), [9; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let mut server = TableServer::new(
            Box::new(Pending(ledger)),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "alice".into(),
                label: "human".into(),
            },
            Box::new(clock),
        );
        server.execute(
            "t",
            Command::OpenTable {
                game: "american-roulette".into(),
            },
        );
        server.execute(
            "t",
            Command::Place {
                target: "red".into(),
                chips: 1,
            },
        );
        let first = server
            .execute("t", Command::Commit { quote_id: None })
            .to_json();
        assert_eq!(first["state"]["phase"], "committed", "{first}");
        let second = server
            .execute("t", Command::Commit { quote_id: None })
            .to_json();
        assert_eq!(second["refused"]["rule"], "commit_in_flight", "{second}");
        assert_eq!(second["refused"]["live_limit"], 0);
    }
}
