//! CR-17: admission budgets and quote tokens cover the Rust seat's entire next-book plan.
mod support;

use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    ratio::Ratio,
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    game::{GameCommand, GameRegistry},
    games::craps::{book::CrapsTable, roll::Rolled},
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use rand::{rngs::StdRng, Rng as _, SeedableRng as _};
use serde_json::{json, Value};
use std::path::Path;
use support::{
    reach::{issue, Mcp},
    serve_with,
    socket::authority,
    state_dir, Client, Server,
};

/// Test-only unwrapping that names what was missing (the crate denies `unwrap`).
trait Must<T> {
    fn must(self) -> T;
}

impl<T, E: std::fmt::Debug> Must<T> for Result<T, E> {
    fn must(self) -> T {
        self.unwrap_or_else(|error| unreachable!("{error:?}"))
    }
}

impl<T> Must<T> for Option<T> {
    fn must(self) -> T {
        self.unwrap_or_else(|| unreachable!("a value was missing"))
    }
}

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}

fn log(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("journal.jsonl")).unwrap_or_default()
}

fn assert_ok(reply: &Value) {
    assert!(reply["ok"].is_object(), "{reply}");
}

/// A published table-chance seed whose Pass establishes a point and resolves promptly.
/// The Rust rules, rather than the test, decide what each roll does to the contract.
fn point_seed() -> (u8, Vec<[u8; 2]>) {
    use craps_terminal::craps::demo::{Bet, DemoTable};
    for seed in 1..=255 {
        let mut rng = StdRng::seed_from_u64(table_seed(&[seed; 32], DEVELOPMENT, "craps", 0));
        let mut table = DemoTable::default();
        table.place(Bet::Pass, 500).must();
        let mut rolls = Vec::new();
        for n in 0..8 {
            let dice = [rng.random_range(1..=6_u8), rng.random_range(1..=6_u8)];
            rolls.push(dice);
            table.roll(dice).must();
            if n == 0 && table.point.is_none() {
                break;
            }
            if n > 0 && table.wagers().is_empty() {
                return (seed, rolls);
            }
        }
    }
    unreachable!("no short point journey among the fixed development seeds")
}

fn serve_seed(dir: &Path, seed: u8) -> Server {
    let path = dir.with_extension("seed");
    std::fs::write(&path, format!("{seed:02x}").repeat(32)).must();
    serve_with(dir, &["--seed-file", path.to_str().must()])
}

#[test]
fn mcp_refuses_a_three_book_roll_before_any_admission_when_one_budget_slot_remains() {
    let dir = state_dir("craps-budget-three");
    let token = issue(
        &dir,
        &[
            "--name",
            "player",
            "--label",
            "agent",
            "--role",
            "writer",
            "--books-per-hour",
            "1",
        ],
    );
    let server = serve_seed(&dir, point_seed().0);
    let mut mcp = Mcp::open(&authority(&server.url), &token).must();
    assert_ok(&mcp.call("open_table", &json!({"game": "craps"})));
    assert_ok(&mcp.call("select_chip", &json!({"value": 500})));
    for target in ["craps.pass", "craps.dont-pass", "craps.field"] {
        assert_ok(&mcp.call("place", &json!({"target": target, "chips": 1})));
    }
    let before = mcp.call("state", &json!({}))["state"].clone();
    let journal = log(&dir);
    let refused = mcp.call("commit", &json!({}));
    assert_eq!(
        refused["budget"]["rule"], "books_per_edge_hour",
        "{refused}"
    );
    assert_eq!(refused["budget"]["used"], 0, "{refused}");
    assert_eq!(refused["budget"]["remaining"], 1, "{refused}");
    assert_eq!(
        refused["events"],
        json!([]),
        "no book was submitted: {refused}"
    );
    assert_eq!(
        refused["state"], before,
        "the layout and all balances stay unchanged"
    );
    assert_eq!(
        log(&dir),
        journal,
        "a budget refusal cannot debit or admit even the first book"
    );
}

#[test]
fn mcp_exhausted_book_budget_still_allows_a_locked_contract_to_resolve() {
    let dir = state_dir("craps-budget-continuation");
    let token = issue(
        &dir,
        &[
            "--name",
            "player",
            "--label",
            "agent",
            "--role",
            "writer",
            "--books-per-hour",
            "1",
        ],
    );
    let (seed, rolls) = point_seed();
    let server = serve_seed(&dir, seed);
    let mut mcp = Mcp::open(&authority(&server.url), &token).must();
    assert_ok(&mcp.call("open_table", &json!({"game": "craps"})));
    assert_ok(&mcp.call("select_chip", &json!({"value": 500})));
    assert_ok(&mcp.call("place", &json!({"target": "craps.pass", "chips": 1})));
    let first = mcp.call("commit", &json!({}));
    assert_ok(&first);
    assert_eq!(events_of(&first, "accepted").len(), 1, "{first}");
    assert_eq!(first["state"]["locked"], json!(["craps.pass"]), "{first}");
    let mut last = first;
    for dice in &rolls[1..] {
        let continued = mcp.call("commit", &json!({}));
        assert_ok(&continued);
        assert!(
            events_of(&continued, "accepted").is_empty(),
            "no new admission: {continued}"
        );
        assert_eq!(
            events_of(&continued, "outcome_determined")[0]["outcome"]["dice"],
            json!(dice)
        );
        last = continued;
    }
    assert!(last["state"].get("locked").is_none(), "{last}");
    assert_eq!(
        last["state"]["book"],
        json!({}),
        "the accepted contract resolved: {last}"
    );
    assert_eq!(events_of(&last, "settled").len(), 1, "{last}");
    // Resolving the old contract does not replenish the exhausted admission budget.
    assert_ok(&mcp.call("place", &json!({"target": "craps.field", "chips": 1})));
    let refused = mcp.call("commit", &json!({}));
    assert_eq!(refused["budget"]["used"], 1, "{refused}");
    assert_eq!(refused["budget"]["remaining"], 0, "{refused}");
}

fn open_quote_client(name: &str) -> (std::path::PathBuf, Server, Client) {
    let dir = state_dir(name);
    let server = serve_seed(&dir, 5);
    let mut client = Client::connect(&server);
    assert_ok(&client.call("open_table", &json!({"game": "craps"})));
    assert_ok(&client.call("select_chip", &json!({"value": 100})));
    (dir, server, client)
}

fn place(client: &mut Client, target: &str, chips: u32) {
    assert_ok(&client.call("place", &json!({"target": target, "chips": chips})));
}

#[test]
fn mcp_quote_totals_include_both_field_and_pass_books() {
    let (dir, _server, mut client) = open_quote_client("craps-quote-totals");
    place(&mut client, "craps.pass", 5);
    let pass = client.call("quote", &json!({}))["ok"]["quote"].clone();
    assert_ok(&client.call("clear", &json!({})));
    place(&mut client, "craps.field", 1);
    let field = client.call("quote", &json!({}))["ok"]["quote"].clone();
    place(&mut client, "craps.pass", 5);
    let before = log(&dir);
    let quoted = client.call("quote", &json!({}));
    assert_ok(&quoted);
    let quote = &quoted["ok"]["quote"];
    assert_eq!(quote["stake"], 600, "{quoted}");
    for key in ["fees", "max_profit"] {
        assert_eq!(
            quote[key],
            field[key].as_i64().must() + pass[key].as_i64().must(),
            "{key}: {quoted}"
        );
    }
    for key in ["expected_cost", "credit"] {
        let a: Ratio = field[key].as_str().must().parse().must();
        let b: Ratio = pass[key].as_str().must().parse().must();
        assert_eq!(
            quote[key],
            a.checked_add(b).must().to_string(),
            "{key}: {quoted}"
        );
    }
    assert_eq!(quote["admissibility"], json!({"ok": true}), "{quoted}");
    assert_eq!(log(&dir), before, "quoting all books is read-only");
}

fn assert_stale_uncharged(client: &mut Client, dir: &Path, quote_id: &Value) {
    let state = client.call("state", &json!({}))["state"].clone();
    let journal = log(dir);
    let refused = client.call("commit", &json!({"quote_id": quote_id}));
    assert_eq!(refused["refused"]["rule"], "quote_changed", "{refused}");
    assert!(events_of(&refused, "accepted").is_empty(), "{refused}");
    assert!(
        events_of(&refused, "outcome_determined").is_empty(),
        "{refused}"
    );
    assert_eq!(refused["state"]["book"], state["book"], "{refused}");
    assert_eq!(refused["state"]["balance"], state["balance"], "{refused}");
    assert_eq!(log(dir), journal, "a stale quote cannot charge either book");
}

#[test]
fn mcp_editing_only_the_second_book_invalidates_the_roll_quote_without_charge() {
    let (dir, _server, mut client) = open_quote_client("craps-quote-edit-second");
    place(&mut client, "craps.field", 1);
    place(&mut client, "craps.pass", 5);
    let quote_id = client.call("quote", &json!({}))["ok"]["quote"]["quote_id"].clone();
    assert!(quote_id.is_string());
    place(&mut client, "craps.pass", 5);
    assert_stale_uncharged(&mut client, &dir, &quote_id);
}

#[test]
fn mcp_adding_a_second_book_invalidates_the_field_quote_without_charge() {
    let (dir, _server, mut client) = open_quote_client("craps-quote-add-second");
    place(&mut client, "craps.field", 1);
    let quote_id = client.call("quote", &json!({}))["ok"]["quote"]["quote_id"].clone();
    assert!(quote_id.is_string());
    place(&mut client, "craps.pass", 5);
    assert_stale_uncharged(&mut client, &dir, &quote_id);
}

#[test]
fn mcp_editing_a_later_odds_book_invalidates_the_roll_quote_without_charge() {
    let dir = state_dir("craps-quote-edit-odds");
    let server = serve_seed(&dir, point_seed().0);
    let mut client = Client::connect(&server);
    assert_ok(&client.call("open_table", &json!({"game": "craps"})));
    assert_ok(&client.call("select_chip", &json!({"value": 100})));
    place(&mut client, "craps.pass", 5);
    let first = client.call("commit", &json!({}));
    assert_eq!(first["state"]["locked"], json!(["craps.pass"]), "{first}");
    place(&mut client, "craps.field", 1);
    place(&mut client, "craps.pass.odds", 1);
    let quote_id = client.call("quote", &json!({}))["ok"]["quote"]["quote_id"].clone();
    assert!(quote_id.is_string());
    place(&mut client, "craps.pass.odds", 1);
    assert_stale_uncharged(&mut client, &dir, &quote_id);
}

/// Runs `command` on the in-process server and asserts it was accepted.
fn accept(server: &mut TableServer, command: Command) -> Value {
    let reply = server.execute("test", command).to_json();
    assert_ok(&reply);
    reply
}

#[test]
fn quote_preflights_every_book_in_order_on_the_pending_contract_draw() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let (seed, rolls) = point_seed();
    let ledger = LocalLedger::development(clock.clone(), [seed; 32]).must();
    let journal = ledger.journal_handle();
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
    // Independent Rust seat: the production ordered preflight is the expectation, never
    // a browser or test-side recreation of its admission rules.
    let mirror_ledger = LocalLedger::development(clock, [seed; 32]).must();
    let mut mirror = CrapsTable::new(mirror_ledger.seat(DEVELOPMENT).must().wallet().clone());
    accept(
        &mut server,
        Command::OpenTable {
            game: "craps".into(),
        },
    );
    // The 990.00 Come is affordable, but fails the house's aggregate risk check;
    // the first 1.00 Field book is admissible on the pending Pass draw.
    for (target, chips) in [("craps.pass", 5), ("craps.field", 1), ("craps.come", 990)] {
        accept(&mut server, Command::SelectChip { value: 100 });
        mirror
            .command(&GameCommand::SelectChip { value: 100 })
            .must();
        let target = target.to_string();
        accept(
            &mut server,
            Command::Place {
                target: target.clone(),
                chips,
            },
        );
        mirror
            .command(&GameCommand::Place {
                target: target.clone(),
                chips,
            })
            .must();
        if target == "craps.pass" {
            let established = accept(&mut server, Command::Commit { quote_id: None });
            assert_eq!(established["state"]["locked"], json!(["craps.pass"]));
            assert!(matches!(mirror.roll(|| rolls[0]), Rolled::Drawn(_)));
        }
    }
    assert_eq!(mirror.seat().next_books(mirror.table()).len(), 2);
    let expected = mirror.seat().preflight_books(mirror.table()).must().must();
    let before = journal.envelopes();
    let quoted = server.execute("test", Command::Quote).to_json();
    assert_ok(&quoted);
    let refusal = &quoted["ok"]["quote"]["admissibility"]["refused"];
    assert_eq!(
        refusal["rule"],
        serde_json::to_value(expected.reason).must(),
        "{quoted}"
    );
    assert_eq!(
        refusal["live_limit"],
        expected
            .live_limit
            .map_or(Value::Null, |limit| Value::from(limit.0)),
        "{quoted}"
    );
    assert_eq!(
        serde_json::to_value(journal.envelopes()).must(),
        serde_json::to_value(before).must(),
        "whole-plan preflight writes nothing"
    );
    let mark = journal.envelopes().len();
    let rolled = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    assert_ok(&rolled);
    assert_eq!(
        events_of(&rolled, "accepted").len(),
        1,
        "only Field is admitted: {rolled}"
    );
    let actual = journal
        .envelopes_since(mark)
        .into_iter()
        .find_map(|envelope| match envelope.event {
            craps_terminal::economy::journal::events::EconomicEvent::Refused(refused) => {
                Some(refused)
            }
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("the later contract book must be refused: {rolled}"));
    assert_eq!(
        actual.reason, expected.reason,
        "quote and eventual sequence agree"
    );
    assert_eq!(
        actual.live_limit, expected.live_limit,
        "quote and eventual sequence agree"
    );
}

/// A one-book writer over MCP on the published point seed (carried over from the
/// unrun S5-review red tests, 3ccdaede8, so none of their cases is lost).
fn one_book_writer(name: &str) -> (std::path::PathBuf, Server, Mcp) {
    let dir = state_dir(name);
    let token = issue(
        &dir,
        &[
            "--name",
            "player",
            "--label",
            "agent",
            "--role",
            "writer",
            "--books-per-hour",
            "1",
        ],
    );
    let server = serve_seed(&dir, point_seed().0);
    let mut mcp = Mcp::open(&authority(&server.url), &token).must();
    assert_ok(&mcp.call("open_table", &json!({"game": "craps"})));
    assert_ok(&mcp.call("select_chip", &json!({"value": 500})));
    (dir, server, mcp)
}

#[test]
fn mcp_after_a_budget_refusal_the_one_book_that_fits_still_rolls() {
    let (_dir, _server, mut mcp) = one_book_writer("craps-budget-one-fits");
    for target in ["craps.pass", "craps.dont-pass", "craps.field"] {
        assert_ok(&mcp.call("place", &json!({"target": target, "chips": 1})));
    }
    let refused = mcp.call("commit", &json!({}));
    assert_eq!(refused["budget"]["remaining"], 1, "{refused}");
    for target in ["craps.pass", "craps.dont-pass"] {
        assert_ok(&mcp.call("remove", &json!({"target": target})));
    }
    let rolled = mcp.call("commit", &json!({}));
    assert_ok(&rolled);
    assert_eq!(events_of(&rolled, "accepted").len(), 1, "{rolled}");
    assert_eq!(
        events_of(&rolled, "outcome_determined").len(),
        1,
        "{rolled}"
    );
}

#[test]
fn mcp_a_new_bet_refused_beside_a_locked_contract_leaves_the_contract_rolling() {
    let (_dir, _server, mut mcp) = one_book_writer("craps-budget-beside-locked");
    let (_, rolls) = point_seed();
    assert_ok(&mcp.call("place", &json!({"target": "craps.pass", "chips": 1})));
    let first = mcp.call("commit", &json!({}));
    assert_eq!(first["state"]["locked"], json!(["craps.pass"]), "{first}");
    // A Field needs a new book the budget has no room for: refused before submission.
    assert_ok(&mcp.call("place", &json!({"target": "craps.field", "chips": 1})));
    let refused = mcp.call("commit", &json!({}));
    assert_eq!(refused["budget"]["remaining"], 0, "{refused}");
    assert_eq!(refused["events"], json!([]), "{refused}");
    assert_eq!(
        refused["state"]["locked"],
        json!(["craps.pass"]),
        "{refused}"
    );
    assert_ok(&mcp.call("remove", &json!({"target": "craps.field"})));
    // The Pass alone needs no admission and rolls on to resolution.
    let mut last = Value::Null;
    for _ in &rolls[1..] {
        last = mcp.call("commit", &json!({}));
        assert_ok(&last);
        assert!(events_of(&last, "accepted").is_empty(), "{last}");
    }
    assert!(last["state"].get("locked").is_none(), "{last}");
    assert_eq!(last["state"]["book"], json!({}), "{last}");
}

/// The plan's quote aggregates its books consistently (CR-23): a Field that earns beside
/// free odds that do not is an earning plan whose credit is the sum of the Rust book quotes;
/// odds alone earn nothing and say why, with zero credit. No book of the plan is unpriced.
#[test]
fn mcp_multi_book_quote_earns_when_any_book_earns_and_credits_the_sum() {
    let (_dir, _server, mut client) = open_quote_client("craps-quote-reasons");
    place(&mut client, "craps.field", 1);
    let field = client.call("quote", &json!({}))["ok"]["quote"].clone();
    assert_eq!(field["eligibility"], json!({"status": "earns"}), "{field}");
    assert_eq!(field["unpriced"], Value::Null, "{field}");
    assert_ok(&client.call("clear", &json!({})));

    // Establish a point under the Rust rules, then quote the Field and the Pass odds.
    let (seed, _) = point_seed();
    let dir = state_dir("craps-quote-reasons-point");
    let server = serve_seed(&dir, seed);
    let mut client = Client::connect(&server);
    assert_ok(&client.call("open_table", &json!({"game": "craps"})));
    assert_ok(&client.call("select_chip", &json!({"value": 500})));
    place(&mut client, "craps.pass", 1);
    let rolled = client.call("commit", &json!({}));
    assert_eq!(rolled["state"]["locked"], json!(["craps.pass"]), "{rolled}");
    place(&mut client, "craps.field", 1);
    let field_alone = client.call("quote", &json!({}))["ok"]["quote"].clone();
    place(&mut client, "craps.pass.odds", 1);
    let quoted = client.call("quote", &json!({}));
    assert_ok(&quoted);
    let quote = &quoted["ok"]["quote"];
    assert_eq!(quote["eligibility"], json!({"status": "earns"}), "{quoted}");
    assert_eq!(quote["unpriced"], Value::Null, "{quoted}");
    let credit = |quote: &Value| quote["credit"].as_str().unwrap().to_owned();
    assert_ne!(credit(&field_alone), "0", "{field_alone}");
    assert_eq!(credit(quote), credit(&field_alone), "{quoted}");

    // The odds alone earn nothing: no edge, with the economy's reason, and no credit.
    assert_ok(&client.call("remove", &json!({"target": "craps.field"})));
    let odds = client.call("quote", &json!({}));
    assert_ok(&odds);
    let quote = &odds["ok"]["quote"];
    assert_eq!(quote["eligibility"]["status"], "no_edge", "{odds}");
    assert_eq!(
        quote["eligibility"]["reason"], "odds_without_cost",
        "{odds}"
    );
    assert_eq!(quote["credit"], "0", "{odds}");

    // Committing the Field + odds plan: the credit of the books accepted on the roll sums to
    // the plan quote's (the quote promised what the books earn).
    place(&mut client, "craps.field", 1);
    let plan = client.call("quote", &json!({}))["ok"]["quote"].clone();
    assert_eq!(plan["eligibility"], json!({"status": "earns"}), "{plan}");
    let rolled = client.call("commit", &json!({}));
    assert_ok(&rolled);
    let accepted = events_of(&rolled, "accepted");
    assert!(
        accepted.len() >= 2,
        "Field and odds both accepted: {rolled}"
    );
    // Credits print as exact fractions ("n" or "n/d"): sum them as rationals.
    let fraction = |text: &str| -> (i128, i128) {
        match text.split_once('/') {
            Some((n, d)) => (n.parse().unwrap(), d.parse().unwrap()),
            None => (text.parse().unwrap(), 1),
        }
    };
    let (mut num, mut den) = (0i128, 1i128);
    for event in &accepted {
        let (n, d) = fraction(event["credit"].as_str().unwrap());
        (num, den) = (num * d + n * den, den * d);
    }
    let (quoted_num, quoted_den) = fraction(plan["credit"].as_str().unwrap());
    assert!(quoted_num > 0, "{plan}");
    assert_eq!(
        num * quoted_den,
        quoted_num * den,
        "accepted credits {num}/{den} != quoted {}: {rolled}",
        plan["credit"]
    );
}
