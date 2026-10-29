//! Duty of care (S21 §6): voluntary limits the player sets, held only by the Table Server that
//! hosts the identity's session. A session time limit, a loss limit (realized net over the
//! session), reality checks at a chosen interval and self-exclusion for a chosen period. A
//! reached limit refuses `commit` (and a Run) as a value that writes nothing, equally over MCP.
//! Lowering a limit applies at once; raising or removing one, or ending self-exclusion early,
//! applies only after the stated cooling-off delay. The limits make no backend call: they
//! never leave the server that holds them.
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
    care::{LimitKind, COOLING_OFF_SECS},
    game::GameRegistry,
    protocol::Unit,
    server::{Command, Identity, TableServer},
    tools,
};
use serde_json::{json, Value};
use std::{cell::Cell, rc::Rc};

/// The local ledger, counting every call the Table Server makes to it.
struct Counted {
    inner: LocalLedger,
    calls: Rc<Cell<u64>>,
}

impl Counted {
    fn tick(&self) {
        self.calls.set(self.calls.get() + 1);
    }
}

impl LedgerBackend for Counted {
    fn name(&self) -> &'static str {
        self.inner.name()
    }
    fn quote(
        &self,
        identity: IdentityId,
        book: &QuoteRequest,
        rules: &dyn ValidateBook,
    ) -> Result<QuoteView, BackendError> {
        self.tick();
        self.inner.quote(identity, book, rules)
    }
    fn live_limit(
        &self,
        identity: IdentityId,
        leg: &QuoteRequest,
        rules: &dyn ValidateBook,
    ) -> Result<LiveLimit, BackendError> {
        self.tick();
        self.inner.live_limit(identity, leg, rules)
    }
    fn admit(&mut self, identity: IdentityId, book: &QuoteRequest) -> Result<Intent, BackendError> {
        self.tick();
        self.inner.admit(identity, book)
    }
    fn lifecycle(&mut self, intent: Intent) -> Vec<Lifecycle> {
        self.tick();
        self.inner.lifecycle(intent)
    }
    fn currency(&self) -> Unit {
        self.inner.currency()
    }
    fn account(
        &mut self,
        identity: IdentityId,
        op: AccountOp,
    ) -> Result<AccountResult, BackendError> {
        self.tick();
        self.inner.account(identity, op)
    }
}

fn server(seed: u8) -> (TableServer, ScriptedClock, Rc<Cell<u64>>) {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let calls = Rc::new(Cell::new(0));
    let ledger = Counted {
        inner: LocalLedger::development(clock.clone(), [seed; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}")),
        calls: calls.clone(),
    };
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
    server.execute(
        "test",
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    (server, clock, calls)
}

fn set(server: &mut TableServer, limit: LimitKind, value: Option<u64>) -> Value {
    server
        .execute("test", Command::SetLimit { limit, value })
        .to_json()
}

/// One chip on red, committed, with the reveal's time let pass.
fn play(server: &mut TableServer, clock: &ScriptedClock) -> Value {
    server.execute(
        "test",
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    );
    let reply = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    clock.advance(30);
    server.execute("test", Command::State);
    reply
}

fn limits(server: &mut TableServer) -> Value {
    server.execute("test", Command::Limits).to_json()["ok"]["limits"].clone()
}

/// A refused commit writes nothing: no backend call, no intent, the balance and the history
/// unchanged; the stream carries only its public `refused` event (as every refused commit).
fn assert_refused_writing_nothing(server: &mut TableServer, calls: &Rc<Cell<u64>>, rule: &str) {
    let before = server.snapshot().clone();
    server.execute(
        "test",
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    );
    let placed = server.snapshot().clone();
    let before_calls = calls.get();
    let reply = server.execute("test", Command::Commit { quote_id: None });
    let json = reply.to_json();
    assert_eq!(json["refused"]["rule"], rule, "{json}");
    assert_eq!(
        calls.get(),
        before_calls,
        "a refused commit calls no backend"
    );
    assert_eq!(reply.events.len(), 1, "only the refusal itself");
    assert_eq!(
        serde_json::to_value(&reply.events[0]).unwrap_or_default()["kind"],
        "refused"
    );
    assert_eq!(server.snapshot().balance, placed.balance);
    assert_eq!(server.snapshot().history, before.history);
    assert_eq!(server.snapshot().intent, None);
    server.execute("test", Command::Clear);
}

#[test]
fn a_session_time_limit_refuses_commit_once_reached() {
    let (mut server, clock, calls) = server(1);
    let reply = set(&mut server, LimitKind::SessionMinutes, Some(10));
    assert_eq!(reply["ok"]["limits"]["active"]["session_minutes"], 10);
    assert!(play(&mut server, &clock)["ok"].is_object());
    clock.advance(10 * 60);
    assert_refused_writing_nothing(&mut server, &calls, "limit_reached");
}

#[test]
fn a_loss_limit_refuses_commit_once_the_realized_net_reaches_it() {
    let (mut server, clock, calls) = server(2);
    set(&mut server, LimitKind::Loss, Some(1));
    let mut rounds = 0;
    while server.snapshot().history.is_empty()
        || limits(&mut server)["session"]["net"].as_i64().unwrap_or(0) > -1
    {
        assert!(
            play(&mut server, &clock)["ok"].is_object(),
            "admitted while above the limit"
        );
        rounds += 1;
        assert!(rounds < 40, "never lost a round");
    }
    assert_refused_writing_nothing(&mut server, &calls, "limit_reached");
}

#[test]
fn lowering_applies_at_once_and_raising_or_removing_waits_out_the_cooling_off() {
    let (mut server, clock, _) = server(3);
    assert_eq!(COOLING_OFF_SECS, 24 * 3600);
    set(&mut server, LimitKind::SessionMinutes, Some(60));
    set(&mut server, LimitKind::SessionMinutes, Some(30));
    assert_eq!(
        limits(&mut server)["active"]["session_minutes"],
        30,
        "lower: at once"
    );
    let raised = set(&mut server, LimitKind::SessionMinutes, Some(90));
    let pending = &raised["ok"]["limits"]["pending"];
    assert_eq!(
        raised["ok"]["limits"]["active"]["session_minutes"], 30,
        "higher: not yet"
    );
    assert_eq!(pending[0]["limit"], "session_minutes");
    assert_eq!(pending[0]["value"], 90);
    assert_eq!(pending[0]["applies_at"], 1_792_000_000 + COOLING_OFF_SECS);
    let removed = set(&mut server, LimitKind::Loss, Some(500));
    assert_eq!(
        removed["ok"]["limits"]["active"]["loss"], 500,
        "a new limit is a lowering"
    );
    set(&mut server, LimitKind::Loss, None);
    assert_eq!(limits(&mut server)["active"]["loss"], 500, "removing waits");
    clock.advance(cooling() - 1);
    assert_eq!(limits(&mut server)["active"]["session_minutes"], 30);
    clock.advance(1);
    let now = limits(&mut server);
    assert_eq!(now["active"]["session_minutes"], 90);
    assert!(now["active"].get("loss").is_none());
    assert_eq!(now["pending"], json!([]));
}

#[test]
fn self_exclusion_refuses_commit_and_ends_early_only_after_the_cooling_off() {
    let (mut server, clock, calls) = server(4);
    let excluded = set(&mut server, LimitKind::SelfExclusionDays, Some(7));
    assert_eq!(
        excluded["ok"]["limits"]["excluded_until"],
        1_792_000_000 + 7 * 86_400
    );
    assert_refused_writing_nothing(&mut server, &calls, "limit_reached");
    set(&mut server, LimitKind::SelfExclusionDays, None);
    assert_refused_writing_nothing(&mut server, &calls, "limit_reached");
    clock.advance(cooling());
    assert!(limits(&mut server).get("excluded_until").is_none());
    assert!(play(&mut server, &clock)["ok"].is_object());
}

#[test]
fn a_reality_check_holds_commit_until_the_player_dismisses_its_card() {
    let (mut server, clock, calls) = server(5);
    set(&mut server, LimitKind::RealityCheckMinutes, Some(30));
    assert!(play(&mut server, &clock)["ok"].is_object());
    clock.advance(30 * 60);
    assert_refused_writing_nothing(&mut server, &calls, "reality_check");
    let card = limits(&mut server)["reality_check"].clone();
    assert_eq!(card["due"], true);
    assert_eq!(card["elapsed_minutes"], 30);
    assert!(card["expected_cost_text"]
        .as_str()
        .is_some_and(|text| text.ends_with("CMLOC")));
    assert!(card["net_text"]
        .as_str()
        .is_some_and(|text| text.ends_with("CMLOC")));
    let dismissed = server
        .execute("test", Command::DismissRealityCheck)
        .to_json();
    assert_eq!(dismissed["ok"]["limits"]["reality_check"]["due"], false);
    assert!(play(&mut server, &clock)["ok"].is_object());
}

#[test]
fn the_limits_never_leave_the_server_and_can_be_deleted() {
    let (mut server, clock, calls) = server(6);
    let before = calls.get();
    set(&mut server, LimitKind::SessionMinutes, Some(20));
    set(&mut server, LimitKind::Loss, Some(300));
    set(&mut server, LimitKind::RealityCheckMinutes, Some(15));
    limits(&mut server);
    server.execute("test", Command::DismissRealityCheck);
    let deleted = server.execute("test", Command::DeleteLimits).to_json();
    assert_eq!(
        calls.get(),
        before,
        "no limit command calls the ledger backend"
    );
    // Deleting is removing every limit: it waits out the cooling-off like any removal.
    assert_eq!(
        deleted["ok"]["limits"]["pending"].as_array().map(Vec::len),
        Some(3)
    );
    clock.advance(cooling());
    let gone = limits(&mut server);
    assert_eq!(gone["active"], json!({}));
    assert_eq!(gone["pending"], json!([]));
}

#[test]
fn the_limits_are_tools_of_the_shared_grammar() {
    let names: Vec<String> = tools::list()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect();
    for name in [
        "limits",
        "set_limit",
        "dismiss_reality_check",
        "delete_limits",
    ] {
        assert!(names.contains(&name.to_owned()), "{name}");
    }
    assert!(matches!(
        tools::command("set_limit", &json!({"limit": "loss", "value": 500})),
        Ok(Command::SetLimit {
            limit: LimitKind::Loss,
            value: Some(500)
        })
    ));
    assert!(matches!(
        tools::command(
            "set_limit",
            &json!({"limit": "session_minutes", "value": null})
        ),
        Ok(Command::SetLimit { value: None, .. })
    ));
    assert!(tools::command("set_limit", &json!({"limit": "streak"})).is_err());
}

fn cooling() -> i64 {
    i64::try_from(COOLING_OFF_SECS).unwrap_or(i64::MAX)
}

#[test]
fn a_limit_past_any_clock_holds_and_never_wraps_into_an_early_end() {
    let (mut server, clock, calls) = server(9);
    // A session time limit no session reaches: play goes on.
    set(&mut server, LimitKind::SessionMinutes, Some(u64::MAX));
    assert!(play(&mut server, &clock)["ok"].is_object());
    // Self-exclusion for longer than the clock can count: it holds.
    let excluded = set(&mut server, LimitKind::SelfExclusionDays, Some(u64::MAX));
    assert!(excluded["ok"].is_object(), "{excluded}");
    assert_refused_writing_nothing(&mut server, &calls, "limit_reached");
    clock.advance(cooling());
    assert_refused_writing_nothing(&mut server, &calls, "limit_reached");
}

/// codex-75ef9782 B1: a refused limits command still answers with the caller's next page and
/// moves the caller's cursor past it, as every reply does: a round another caller (MCP)
/// settled reaches the browser in the refusal, and the browser's next read is empty. The
/// shell must take that page in (`web/src/shell/staged.test.ts`, limits replies).
#[test]
fn a_refused_limit_still_carries_the_callers_next_page_and_moves_its_cursor() {
    let (mut server, clock, _) = server(10);
    server.execute("browser", Command::State);
    server.execute(
        "mcp",
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    );
    server.execute("mcp", Command::Commit { quote_id: None });
    clock.advance(30);
    let refused = server
        .execute(
            "browser",
            Command::SetLimit {
                limit: LimitKind::Loss,
                value: Some(0),
            },
        )
        .to_json();
    assert_eq!(refused["refused"]["rule"], "invalid_limit");
    let kinds: Vec<&str> = refused["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("events: {refused}"))
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    for kind in ["committed", "outcome_determined", "settled", "credited"] {
        assert!(
            kinds.contains(&kind),
            "{kind} missing from the refusal's page: {kinds:?}"
        );
    }
    let next = server
        .execute("browser", Command::Events { since: None })
        .to_json();
    assert_eq!(
        next["events"],
        json!([]),
        "the refusal moved the cursor past the round"
    );
}
