//! CR-03: composing a Craps book over MCP: every base target, odds taken and laid and capped,
//! a press, a take-down, unaccepted odds taken down, a total bundle undone by one `undo`, and
//! the refusals that change nothing. The game state (grill Q34) is read after every edit.
mod support;

use craps_terminal::craps::demo::{Bet, DemoTable};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use support::{serve_with, state_dir, Client};

struct Seat {
    client: Client,
    _server: support::Server,
}

impl Seat {
    fn new(name: &str, byte: u8) -> Self {
        let dir = state_dir(name);
        let seed = dir.with_extension("seed");
        std::fs::write(&seed, format!("{byte:02x}").repeat(32)).unwrap_or_else(|e| unreachable!("{e}"));
        let server = serve_with(&dir, &["--seed-file", seed.to_str().unwrap_or_default()]);
        let mut client = Client::connect(&server);
        let opened = client.call("open_table", &json!({"game": "craps"}));
        assert!(opened["ok"].is_object(), "{opened}");
        Self { client, _server: server }
    }
    fn call(&mut self, tool: &str, args: &Value) -> Value {
        for _ in 0..40 {
            let reply = self.client.call(tool, args);
            if reply["refused"]["rule"] != "rate_limit" {
                self.shape(&reply);
                return reply;
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        unreachable!("rate limit");
    }
    fn ok(&mut self, tool: &str, args: &Value) -> Value {
        let reply = self.call(tool, args);
        assert!(reply["ok"].is_object(), "{tool} {args}: {reply}");
        reply
    }
    fn place(&mut self, target: &str) -> Value {
        self.call("place", &json!({"target": target, "chips": 1}))
    }
    /// Grill Q34's shape, on every reply that carries a state.
    fn shape(&self, reply: &Value) {
        let game = &reply["state"]["game"];
        if game.is_null() {
            return;
        }
        for key in ["point", "rolls", "toggles", "contracts", "unavailable", "numbers", "bundles", "history"] {
            assert!(game.get(key).is_some(), "game.{key} missing: {game}");
        }
        assert_eq!(game["numbers"].as_object().map(|n| n.len()), Some(11));
        assert_eq!(game["bundles"].as_object().map(|n| n.len()), Some(11));
        for contract in game["contracts"].as_array().into_iter().flatten() {
            for key in ["target", "stake", "point", "locked"] {
                assert!(contract.get(key).is_some(), "contract.{key}: {contract}");
            }
            for key in ["target", "placed", "max", "ratio", "locked"] {
                assert!(contract["odds"].get(key).is_some(), "odds.{key}: {contract}");
            }
        }
    }
    fn game(&mut self) -> Value {
        self.ok("state", &json!({}))["state"]["game"].clone()
    }
    fn book(&mut self) -> Value {
        self.ok("state", &json!({}))["state"]["book"].clone()
    }
    fn roll(&mut self) -> Value {
        self.ok("commit", &json!({}))
    }
}

#[test]
fn every_base_target_places_and_unavailable_is_the_crates_availability() {
    let mut seat = Seat::new("cr03-mcp-base", 0x42);
    seat.ok("select_chip", &json!({"value": 100}));
    let oracle = DemoTable::default();
    let game = seat.game();
    let dimmed: BTreeSet<String> = game["unavailable"].as_object().into_iter().flatten().map(|(k, _)| k.clone()).collect();
    let refused: BTreeSet<String> = Bet::all().into_iter().filter(|b| oracle.availability(*b).is_err()).map(|b| b.target_id()).collect();
    assert_eq!(dimmed, refused, "unavailable dims exactly the refused spots");
    let mut placed = 0;
    for bet in Bet::all() {
        let id = bet.target_id();
        let reply = seat.place(&id);
        if dimmed.contains(&id) {
            assert!(reply["refused"].is_object(), "{id} must refuse on the come-out: {reply}");
        } else {
            assert!(reply["ok"].is_object(), "{id}: {reply}");
            placed += 1;
        }
    }
    assert_eq!(placed + dimmed.len(), 28);
    assert_eq!(seat.book().as_object().map(|b| b.len()), Some(placed));
}

#[test]
fn numbers_equal_net_for_after_every_edit() {
    let mut seat = Seat::new("cr03-mcp-numbers", 0x43);
    seat.ok("select_chip", &json!({"value": 100}));
    let mut oracle = DemoTable::default();
    for bet in [Bet::Field, Bet::Win(6), Bet::Seven] {
        assert!(seat.place(&bet.target_id())["ok"].is_object());
        oracle.place(bet, 100).unwrap_or_else(|e| unreachable!("{e}"));
        let game = seat.game();
        for total in 2..=12_u8 {
            assert_eq!(game["numbers"][total.to_string()], json!(oracle.net_for(total)), "total {total} after {bet:?}");
        }
    }
}

/// Rolls with a Pass Line and a Don't Pass until a point stands (the dark one rides too).
fn to_a_point(seat: &mut Seat) {
    for _ in 0..60 {
        let book = seat.book();
        for target in ["craps.pass", "craps.dont-pass"] {
            if book.get(target).is_none() {
                seat.place(target);
            }
        }
        if !seat.game()["point"].is_null() {
            return;
        }
        seat.roll();
        if !seat.game()["point"].is_null() {
            return;
        }
    }
    unreachable!("no point in 60 rolls");
}

#[test]
fn odds_taken_laid_capped_and_taken_down_and_locked_removals_change_nothing() {
    let mut seat = Seat::new("cr03-mcp-odds", 0x44);
    seat.ok("select_chip", &json!({"value": 100}));
    to_a_point(&mut seat);
    // Both contracts are accepted by the roll that made the point (or rolled through it).
    let game = seat.game();
    let contracts = game["contracts"].as_array().cloned().unwrap_or_default();
    let pass = contracts.iter().find(|c| c["target"] == "craps.pass").cloned();
    let dont = contracts.iter().find(|c| c["target"] == "craps.dont-pass").cloned();
    let (Some(pass), Some(dont)) = (pass, dont) else {
        // A come-out decision may have retired one: the odds checks below need both.
        return;
    };
    assert_eq!(pass["odds"]["target"], "craps.pass.odds");
    assert_eq!(dont["odds"]["target"], "craps.dont-pass.odds");
    // Take odds (light) and lay odds (dark) to the 1x cap.
    assert!(seat.place("craps.pass.odds")["ok"].is_object());
    assert!(seat.place("craps.dont-pass.odds")["ok"].is_object());
    let before = seat.ok("state", &json!({}));
    let over = seat.place("craps.pass.odds");
    assert_eq!(over["refused"]["rule"], "odds_cap", "{over}");
    assert!(over["refused"]["reason"].as_str().is_some_and(|r| r.starts_with("Odds cannot exceed")), "{over}");
    assert_eq!(seat.ok("state", &json!({}))["state"]["book"], before["state"]["book"], "a refused edit changes nothing");
    // Unaccepted odds come down; the contract's locked removal is refused and changes nothing.
    assert!(seat.ok("remove", &json!({"target": "craps.pass.odds"}))["ok"].is_object());
    assert!(seat.book().get("craps.pass.odds").is_none());
    let locked = seat.call("remove", &json!({"target": "craps.pass"}));
    assert_eq!(locked["refused"]["rule"], "contract_locked", "{locked}");
    assert!(seat.book().get("craps.pass").is_some());
}

/// The travelled Come and Don't Come contracts on the table now: (target, odds target).
fn travelled(seat: &mut Seat, prefix: &str) -> Option<(String, String)> {
    let game = seat.game();
    game["contracts"].as_array().into_iter().flatten().find_map(|c| {
        let target = c["target"].as_str()?;
        let rest = target.strip_prefix(prefix)?;
        rest.starts_with(|ch: char| ch.is_ascii_digit()).then(|| (target.to_string(), c["odds"]["target"].as_str().unwrap_or_default().to_string()))
    })
}

#[test]
fn odds_behind_a_travelled_come_and_dont_come_are_taken_laid_capped_and_taken_down() {
    let mut seat = Seat::new("cr03-mcp-come-odds", 0x47);
    seat.ok("select_chip", &json!({"value": 100}));
    let mut found = None;
    for _ in 0..200 {
        let book = seat.book();
        let point_on = !seat.game()["point"].is_null();
        if !point_on {
            for target in ["craps.pass", "craps.dont-pass"] {
                if book.get(target).is_none() {
                    seat.place(target);
                }
            }
        } else {
            for target in ["craps.come", "craps.dont-come"] {
                if book.get(target).is_none() {
                    seat.place(target);
                }
            }
        }
        seat.roll();
        if let (Some(come), Some(dont)) = (travelled(&mut seat, "craps.come."), travelled(&mut seat, "craps.dont-come.")) {
            found = Some((come, dont));
            break;
        }
    }
    let Some(((come, come_odds), (dont, dont_odds))) = found else { unreachable!("no Come and Don't Come travelled in 200 rolls") };
    assert_eq!(come_odds, format!("{come}.odds"));
    assert_eq!(dont_odds, format!("{dont}.odds"));
    for (contract, odds) in [(&come, &come_odds), (&dont, &dont_odds)] {
        // Take (Come) or lay (Don't Come) one chip of odds: the 1x cap, then a second is refused.
        let placed = seat.place(odds);
        assert!(placed["ok"].is_object(), "{odds}: {placed}");
        assert_eq!(seat.book()[odds.as_str()], 100, "{odds}");
        let before = seat.book();
        let over = seat.place(odds);
        assert_eq!(over["refused"]["rule"], "odds_cap", "{odds}: {over}");
        assert!(over["refused"]["reason"].as_str().is_some_and(|r| r.starts_with("Odds cannot exceed")), "{over}");
        assert_eq!(seat.book(), before, "a refused edit changes nothing");
        // Unaccepted odds come down; the contract itself stays.
        assert!(seat.ok("remove", &json!({"target": odds}))["ok"].is_object(), "{odds}");
        assert!(seat.book().get(odds.as_str()).is_none(), "{odds}");
        let locked = seat.call("remove", &json!({"target": contract}));
        assert_eq!(locked["refused"]["rule"], "contract_locked", "{contract}: {locked}");
        assert!(seat.book().get(contract.as_str()).is_some(), "{contract}");
    }
}

#[test]
fn a_press_a_take_down_and_a_bundle_undone_by_one_undo() {
    let mut seat = Seat::new("cr03-mcp-press", 0x45);
    seat.ok("select_chip", &json!({"value": 100}));
    assert!(seat.place("craps.win.6")["ok"].is_object());
    assert!(seat.place("craps.win.6")["ok"].is_object());
    assert_eq!(seat.book()["craps.win.6"], 200, "a press adds a chip to the riding place bet");
    seat.ok("remove", &json!({"target": "craps.win.6"}));
    assert!(seat.book().get("craps.win.6").is_none());
    let before = seat.book();
    let bundle = seat.place("craps.total.8");
    assert!(bundle["ok"].is_object(), "{bundle}");
    let spots = seat.game()["bundles"]["8"].as_array().cloned().unwrap_or_default();
    assert!(!spots.is_empty());
    for spot in &spots {
        assert_eq!(seat.book()[spot.as_str().unwrap_or_default()], 100, "{spot}");
    }
    seat.ok("undo", &json!({}));
    assert_eq!(seat.book(), before, "one undo takes the whole bundle back");
}

#[test]
fn repeat_puts_back_the_previous_rolls_wagers_as_one_edit_and_refuses_when_none() {
    let mut seat = Seat::new("cr03-mcp-repeat", 0x48);
    seat.ok("select_chip", &json!({"value": 100}));
    let none = seat.call("rebet", &json!({}));
    assert!(none["refused"]["reason"].as_str().is_some_and(|r| r.starts_with("No previous bets")), "{none}");
    for target in ["craps.field", "craps.seven", "craps.eleven"] {
        assert!(seat.place(target)["ok"].is_object());
    }
    seat.roll();
    let after_roll = seat.book();
    let repeated = seat.call("rebet", &json!({}));
    assert!(repeated["ok"].is_object(), "{repeated}");
    let book = seat.book();
    for target in ["craps.field", "craps.seven", "craps.eleven"] {
        assert_eq!(book[target], 100, "{target} is back on the felt after Repeat");
    }
    seat.ok("undo", &json!({}));
    assert_eq!(seat.book(), after_roll, "one undo takes the whole Repeat back");
}

#[test]
fn project_and_ultra_are_refused_with_the_economys_reasons() {
    let mut seat = Seat::new("cr03-mcp-refuse", 0x46);
    seat.place("craps.field");
    let project = seat.call("project", &json!({"runs": 100}));
    assert!(project["refused"].is_object(), "{project}");
    assert!(project["refused"]["reason"].as_str().is_some_and(|r| !r.is_empty()), "{project}");
    let ultra = seat.call("set_rate", &json!({"rate": "ultra"}));
    assert!(ultra["refused"].is_object(), "{ultra}");
    assert!(ultra["refused"]["reason"].as_str().is_some_and(|r| !r.is_empty()), "{ultra}");
}
