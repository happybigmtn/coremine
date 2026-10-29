//! BJ-03 / ADR 0004: edits through the public MCP grammar. Chip removal follows the
//! target's placement history (Q87), and undo revalidates against today's spendable.
mod support;

use serde_json::{json, Value};
use support::{serve, state_dir, Client, Server};

struct Session {
    client: Client,
    _server: Server,
    last: std::time::Instant,
}

impl Session {
    fn open(name: &str) -> Self {
        let server = serve(&state_dir(name));
        let mut client = Client::connect(&server);
        let opened = client.call("open_table", &json!({"game": "blackjack"}));
        assert!(opened["ok"].is_object(), "{opened}");
        Self {
            client,
            _server: server,
            last: std::time::Instant::now(),
        }
    }

    fn call(&mut self, tool: &str, arguments: &Value) -> Value {
        if let Some(wait) = std::time::Duration::from_millis(60).checked_sub(self.last.elapsed()) {
            std::thread::sleep(wait);
        }
        let reply = self.client.call(tool, arguments);
        self.last = std::time::Instant::now();
        reply
    }

    fn accepted(&mut self, tool: &str, arguments: &Value) -> Value {
        let reply = self.call(tool, arguments);
        assert!(reply["ok"].is_object(), "{tool}: {reply}");
        reply
    }

    fn chip(&mut self, value: i64) {
        self.accepted("select_chip", &json!({"value": value}));
    }

    fn place(&mut self, target: &str, chips: u32) {
        self.accepted("place", &json!({"target": target, "chips": chips}));
    }

    fn book(&mut self) -> Value {
        self.call("events", &json!({"since": u64::MAX}))["state"]["book"].clone()
    }

    fn settle_by_standing(&mut self) {
        for request in 0..6 {
            let state = self.call("events", &json!({"since": u64::MAX}))["state"].clone();
            if state["phase"] == "open" {
                return;
            }
            assert_eq!(state["phase"], "deciding", "{state}");
            let offer = state["offers"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|offer| offer["action"] == "no_insurance" || offer["action"] == "stand")
                .unwrap_or_else(|| {
                    unreachable!("a stand or insurance refusal is offered: {state}")
                });
            let mut arguments = json!({
                "action": offer["action"],
                "intent": state["intent"],
                "revision": state["offers_revision"],
                "request": format!("bj24-stand-{request}"),
            });
            if let Some(target) = offer.get("target") {
                arguments["target"] = target.clone();
            }
            self.accepted("decide", &arguments);
        }
        unreachable!("one unsplit hand settles after declining insurance and standing")
    }
}

#[test]
fn remove_after_a_mixed_chip_double_takes_the_last_repeated_chip_and_undo_keeps_edit_boundaries() {
    let mut session = Session::open("bj24-remove-mixed-double");
    session.chip(100);
    session.place("hand-1.main", 1);
    session.chip(50);
    session.place("hand-1.main", 1);
    session.accepted("double", &json!({}));
    assert_eq!(session.book(), json!({"hand-1.main": 300}));
    session.chip(10_000);
    session.accepted("remove", &json!({"target": "hand-1.main"}));
    assert_eq!(session.book(), json!({"hand-1.main": 250}));
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), json!({"hand-1.main": 300}));
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), json!({"hand-1.main": 150}));
}

#[test]
fn remove_after_a_capped_double_takes_the_last_chip_of_its_largest_first_decomposition() {
    let mut session = Session::open("bj24-remove-capped-double");
    session.chip(100);
    session.place("hand-1.main", 1);
    session.place("hand-1.perfect-pairs", 1);
    session.chip(10_000);
    session.place("hand-1.perfect-pairs", 3);
    let before = session.book();
    session.accepted("double", &json!({}));
    assert_eq!(
        session.book(),
        json!({"hand-1.main": 200, "hand-1.perfect-pairs": 50_000})
    );
    // The capped addition is 199.00 = 100 + 3×25 + 4×5 + 2×2, largest first.
    session.chip(50);
    session.accepted("remove", &json!({"target": "hand-1.perfect-pairs"}));
    assert_eq!(
        session.book(),
        json!({"hand-1.main": 200, "hand-1.perfect-pairs": 49_800})
    );
    session.accepted("undo", &json!({}));
    assert_eq!(session.book()["hand-1.perfect-pairs"], 50_000);
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), before);
}

#[test]
fn remove_after_a_favourite_takes_one_chip_and_undo_restores_the_whole_favourite() {
    let mut session = Session::open("bj24-remove-favourite");
    session.chip(50);
    session.place("hand-1.main", 3);
    let saved = session.accepted("save_favourite", &json!({"name": "one fifty"}));
    let id = saved["ok"]["favourite"]["id"].clone();
    session.accepted("clear", &json!({}));
    session.place("hand-3.main", 1);
    session.accepted("place_favourite", &json!({"id": id}));
    assert_eq!(
        session.book(),
        json!({"hand-1.main": 150, "hand-3.main": 50})
    );
    session.chip(10_000);
    session.accepted("remove", &json!({"target": "hand-1.main"}));
    assert_eq!(
        session.book(),
        json!({"hand-1.main": 100, "hand-3.main": 50})
    );
    session.accepted("undo", &json!({}));
    assert_eq!(
        session.book(),
        json!({"hand-1.main": 150, "hand-3.main": 50})
    );
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), json!({"hand-3.main": 50}));
}

#[test]
fn a_favourite_preserves_target_limit_precedence_over_balance_and_refuses_the_whole_edit() {
    let mut session = Session::open("bj24-favourite-refusal-precedence");
    session.chip(50);
    session.place("hand-1.main", 1);
    session.place("hand-1.perfect-pairs", 3);
    let saved = session.accepted("save_favourite", &json!({"name": "side limit"}));
    let id = saved["ok"]["favourite"]["id"].clone();
    session.accepted("clear", &json!({}));
    session.chip(10_000);
    session.place("hand-1.main", 5);
    session.chip(100);
    session.place("hand-1.perfect-pairs", 499);
    let before = session.book();
    assert_eq!(
        before,
        json!({"hand-1.main": 50_000, "hand-1.perfect-pairs": 49_900})
    );
    // Only 1.00 remains. After the favourite's Main, the side's whole 1.50
    // exceeds its maximum; that native refusal outranks the insufficient balance.
    let refused = session.call("place_favourite", &json!({"id": id}));
    assert_eq!(refused["refused"]["rule"], "target_limit", "{refused}");
    assert_eq!(refused["refused"]["live_limit"], 50_000, "{refused}");
    assert_eq!(session.book(), before);
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), json!({"hand-1.main": 50_000}));
}

#[test]
fn remove_after_a_rebet_takes_one_chip_and_undo_restores_the_whole_rebet() {
    let mut session = Session::open("bj24-remove-rebet");
    session.chip(50);
    session.place("hand-1.main", 1);
    session.chip(100);
    session.place("hand-1.main", 1);
    session.accepted("commit", &json!({}));
    session.settle_by_standing();
    assert_eq!(session.book(), json!({}));
    session.accepted("rebet", &json!({}));
    assert_eq!(session.book(), json!({"hand-1.main": 150}));
    session.chip(10_000);
    session.accepted("remove", &json!({"target": "hand-1.main"}));
    assert_eq!(session.book(), json!({"hand-1.main": 100}));
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), json!({"hand-1.main": 150}));
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), json!({}));
}

#[test]
fn remove_takes_the_targets_last_chip_regardless_of_the_selected_chip() {
    let mut session = Session::open("bj03-remove-last-chip");
    session.chip(50);
    session.place("hand-1.main", 1);
    session.chip(100);
    session.place("hand-1.main", 1);
    // An intervening placement on another target does not change this target's history.
    session.place("hand-3.main", 1);
    session.chip(10_000);
    session.accepted("remove", &json!({"target": "hand-1.main"}));
    assert_eq!(
        session.book(),
        json!({"hand-1.main": 50, "hand-3.main": 100})
    );
    session.accepted("undo", &json!({}));
    assert_eq!(
        session.book(),
        json!({"hand-1.main": 150, "hand-3.main": 100})
    );
}

#[test]
fn a_multichip_placement_removes_one_original_chip_and_undoes_as_one_edit() {
    let mut session = Session::open("bj03-remove-multichip");
    session.chip(100);
    session.place("hand-2.main", 3);
    session.chip(50);
    session.accepted("remove", &json!({"target": "hand-2.main"}));
    assert_eq!(session.book(), json!({"hand-2.main": 200}));
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), json!({"hand-2.main": 300}));
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), json!({}));
}

#[test]
fn removing_the_last_main_chip_under_sides_is_atomic_and_preserves_undo() {
    let mut session = Session::open("bj03-remove-under-side");
    session.chip(100);
    session.place("hand-1.main", 1);
    session.chip(50);
    session.place("hand-1.main", 1);
    session.place("hand-1.perfect-pairs", 1);
    session.chip(10_000);
    session.accepted("remove", &json!({"target": "hand-1.main"}));
    let before = json!({"hand-1.main": 100, "hand-1.perfect-pairs": 50});
    assert_eq!(session.book(), before);
    let refused = session.call("remove", &json!({"target": "hand-1.main"}));
    assert_eq!(refused["refused"]["rule"], "side_needs_main", "{refused}");
    assert_eq!(
        refused["refused"]["reason"],
        "Remove the spot's side bets first"
    );
    assert_eq!(session.book(), before);
    session.accepted("undo", &json!({}));
    assert_eq!(
        session.book(),
        json!({"hand-1.main": 150, "hand-1.perfect-pairs": 50})
    );
}

#[test]
fn undo_is_refused_whole_if_a_withdrawal_makes_the_old_book_unaffordable() {
    let mut session = Session::open("bj03-undo-withdrawal");
    session.chip(500);
    session.place("hand-1.main", 1);
    session.accepted("clear", &json!({}));
    let account = session.accepted("account", &json!({}));
    let available = account["ok"]["account"]["available"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("{account}"));
    session.accepted("withdraw", &json!({"amount": available - 100}));
    let refused = session.call("undo", &json!({}));
    assert_eq!(
        refused["refused"]["rule"], "insufficient_balance",
        "{refused}"
    );
    assert_eq!(session.book(), json!({}));
    // The rejected edit leaves its history intact, so replenishing the balance allows
    // exactly the same undo to restore the cleared book.
    session.accepted("deposit", &json!({"amount": 400}));
    session.accepted("undo", &json!({}));
    assert_eq!(session.book(), json!({"hand-1.main": 500}));
}
