//! Baccarat's book (seam S3; grill Q34, Q35, Q67-Q77) at the table server's command grammar,
//! in process on the local ledger: each shared command is the crate's own edit, refusals are
//! values with one code per crate message, and the hover tooltip prints the crate's payout.
use craps_terminal::{
    baccarat::rules::{Bet, Table, CHIPS},
    economy::clock::{ScriptedClock, UnixTime},
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{GameCommand, GameModule as _, GameRegistry, OpenContext},
    games::baccarat::{refusals, Baccarat},
    protocol::Unit,
    server::{Command, Identity, TableServer},
};
use rand::{rngs::StdRng, Rng as _, SeedableRng as _};
use serde_json::{json, Value};

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [4; 32])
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
    run(
        &mut server,
        Command::OpenTable {
            game: "baccarat".into(),
        },
    );
    server
}

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

fn place(server: &mut TableServer, target: &str, chips: u32) -> Value {
    run(
        server,
        Command::Place {
            target: target.into(),
            chips,
        },
    )
}

fn chip(server: &mut TableServer, value: i64) -> Value {
    run(server, Command::SelectChip { value })
}

/// The book and balance the server's snapshot holds.
fn shown(server: &TableServer) -> (Value, Value) {
    let snapshot = server.snapshot();
    (json!(snapshot.book), json!(snapshot.balance))
}

/// The book and balance a reply shows.
fn book_and_balance(reply: &Value) -> (Value, Value) {
    (
        reply["state"]["book"].clone(),
        reply["state"]["balance"].clone(),
    )
}

/// `place(t, 3)` leaves the book and balance three `place(t, 1)` leave (Q68, amended
/// 2026-10-22), from the same opening book.
fn batch_equals_presses(setup: &[(&str, i64, u32)], target: &str, chip_value: i64) -> Value {
    let mut batch = server();
    let mut presses = server();
    for (t, value, n) in setup {
        for s in [&mut batch, &mut presses] {
            chip(s, *value);
            let reply = place(s, t, *n);
            assert!(reply["ok"].is_object(), "setup {t}: {reply}");
        }
    }
    chip(&mut batch, chip_value);
    chip(&mut presses, chip_value);
    let three = place(&mut batch, target, 3);
    let mut last = Value::Null;
    for _ in 0..3 {
        last = place(&mut presses, target, 1);
    }
    assert_eq!(shown(&batch), shown(&presses), "{three} vs {last}");
    three
}

#[test]
fn three_chips_at_once_are_three_presses_at_every_boundary() {
    // A plain batch: three chips, all placed.
    let plain = batch_equals_presses(&[], "player", 100);
    assert_eq!(plain["ok"]["placed"], 3, "{plain}");
    assert_eq!(plain["ok"]["requested"], 3);
    assert_eq!(plain["state"]["book"], json!({"player": 300}));

    // A 1.00 Perfect Pair chip over a 1.00 Player: the first clips to 0.50, the second finds
    // no allowance left; the batch keeps the 0.50 and says why it stopped.
    let clipped = batch_equals_presses(&[("player", 100, 1)], "perfect_pair", 100);
    assert_eq!(clipped["ok"]["placed"], 1, "{clipped}");
    assert_eq!(clipped["ok"]["stopped"], "side_allowance");
    assert_eq!(clipped["ok"]["effective"], 50);
    assert_eq!(clipped["ok"]["warnings"], json!(["allowance_reached"]));
    assert_eq!(
        clipped["state"]["book"],
        json!({"player": 100, "perfect_pair": 50})
    );

    // A target reaching its maximum mid-batch: Perfect Pair's 100.00 over a 500.00 Player.
    let limit = batch_equals_presses(
        &[("player", 50_000, 1), ("perfect_pair", 500, 19)],
        "perfect_pair",
        500,
    );
    assert_eq!(limit["ok"]["placed"], 1, "{limit}");
    assert_eq!(limit["ok"]["stopped"], "target_limit");
    assert_eq!(limit["state"]["book"]["perfect_pair"], 10_000);
}

#[test]
fn a_balance_running_out_mid_batch_keeps_what_was_placed() {
    let mut s = server();
    let balance = s.snapshot().balance;
    // Leave room for exactly one more 500.00 chip.
    chip(&mut s, 50_000);
    let fill = (balance - 50_000) / 50_000;
    let filled = place(&mut s, "player", u32::try_from(fill).unwrap_or(0));
    assert!(filled["ok"].is_object(), "{filled}");
    let before = shown(&s);
    let batch = place(&mut s, "banker", 3);
    assert_eq!(batch["ok"]["placed"], 1, "{batch}");
    assert_eq!(batch["ok"]["stopped"], "insufficient_balance");
    assert_ne!(book_and_balance(&batch), before);
    assert_eq!(batch["state"]["book"]["banker"], 50_000);
}

#[test]
fn a_batch_whose_first_placement_refuses_changes_nothing() {
    let mut s = server();
    chip(&mut s, 100);
    let before = shown(&s);
    let refused = place(&mut s, "perfect_pair", 3);
    assert_eq!(refused["refused"]["rule"], "main_first", "{refused}");
    assert_eq!(book_and_balance(&refused), before);
}

#[test]
fn every_crate_refusal_maps_to_one_code() {
    let mut rng = StdRng::seed_from_u64(76);
    let mut refusals = std::collections::BTreeSet::new();
    for seed in 0..40 {
        let mut table = Table::new(seed);
        table.balance = [0, 50, 300, 5_000, 100_000][rng.random_range(0..5)];
        for _ in 0..60 {
            let bet = Bet::ALL[rng.random_range(0..Bet::ALL.len())];
            let amount = CHIPS[rng.random_range(0..CHIPS.len())];
            let result = match rng.random_range(0..6) {
                0 | 1 => table.place(bet, amount),
                2 => table.remove(bet, amount),
                3 => table.double(),
                4 => table.repeat(),
                _ => table.submit().map(|_| ()),
            };
            if let Err(message) = result {
                assert!(refusals::is_mapped(&message), "unmapped: {message}");
                let refusal = refusals::refusal(&message, Some(bet));
                assert_ne!(refusal.rule, "table_rule", "{message}");
                refusals.insert(refusal.rule);
            }
        }
    }
    for rule in [
        "insufficient_balance",
        "main_first",
        "side_allowance",
        "mode_required",
    ] {
        assert!(
            refusals.contains(rule),
            "{rule} never reached: {refusals:?}"
        );
    }
}

#[test]
fn edits_undo_clear_double_and_rebet_through_the_server() {
    let mut server = server();
    let start = server.snapshot().balance;
    chip(&mut server, 100);
    place(&mut server, "banker", 2);
    let side = place(&mut server, "perfect_pair", 1);
    assert_eq!(
        side["state"]["book"],
        json!({"banker": 200, "perfect_pair": 100})
    );
    // Half the main stake is the side wager's allowance: a second chip is clipped to nothing.
    let clipped = place(&mut server, "perfect_pair", 1);
    assert_eq!(clipped["refused"]["rule"], "side_allowance", "{clipped}");
    let removed = run(
        &mut server,
        Command::Remove {
            target: "banker".into(),
        },
    );
    assert_eq!(removed["refused"]["rule"], "side_dependent", "{removed}");

    let undone = run(&mut server, Command::Undo);
    assert_eq!(undone["state"]["book"], json!({"banker": 200}));
    assert_eq!(undone["state"]["balance"], start - 200);
    let doubled = run(&mut server, Command::Double);
    assert_eq!(doubled["state"]["book"], json!({"banker": 400}));
    let cleared = run(&mut server, Command::Clear);
    assert_eq!(cleared["state"]["book"], json!({}));
    assert_eq!(cleared["state"]["balance"], start);
    let nothing = run(&mut server, Command::Rebet);
    assert_eq!(nothing["refused"]["rule"], "no_previous_book", "{nothing}");

    place(&mut server, "player", 1);
    let dealt = run(&mut server, Command::Commit { quote_id: None });
    assert!(dealt["ok"].is_object(), "{dealt}");
    let again = run(&mut server, Command::Rebet);
    assert_eq!(again["state"]["book"], json!({"player": 100}), "{again}");
    let full = run(&mut server, Command::Rebet);
    assert_eq!(full["refused"]["rule"], "book_not_empty");

    let unknown = place(&mut server, "dragon", 1);
    assert_eq!(unknown["refused"]["rule"], "unknown_target");
    let bad_chip = chip(&mut server, 7);
    assert_eq!(bad_chip["refused"]["rule"], "chip_unavailable");
    let neighbours = run(
        &mut server,
        Command::PlaceNeighbours {
            centre: "player".into(),
            count: 1,
        },
    );
    assert_eq!(neighbours["refused"]["rule"], "not_at_this_table");
}

#[test]
fn the_tooltip_prints_the_crates_payout_where_n_to_one_cannot() {
    let mut server = server();
    chip(&mut server, 100);
    let banker = run(
        &mut server,
        Command::QuoteTarget {
            target: "banker".into(),
        },
    );
    let target = &banker["ok"]["target"];
    assert_eq!(target["payout"], 0, "{banker}");
    assert_eq!(target["payout_line"], "0.95:1");
    assert_eq!(target["limit"], 1_000_000);
    assert_eq!(target["admissibility"], json!({"ok": true}), "{banker}");
    let player = run(
        &mut server,
        Command::QuoteTarget {
            target: "player".into(),
        },
    );
    assert_eq!(player["ok"]["target"]["payout"], 1);
    assert!(player["ok"]["target"].get("payout_line").is_none());
}

/// A target's room is the crate's own `Table::quote` of the most it could take, then the
/// balance: the side wager's allowance is never restated. (Through the module: the server's
/// hover quotes a constrained side bet alone, which the ledger refuses until BA-03.)
#[test]
fn a_targets_room_is_the_crates_own_quote() {
    let mut table = Baccarat::new();
    table.open(OpenContext {
        spendable: 100_000,
        backend: "local".into(),
        unit: Unit {
            symbol: "USD".into(),
            atomic_per_unit: 100,
        },
        seat: None,
    });
    let room = |table: &Baccarat, target: &str| {
        let quote = table
            .target_quote(target)
            .unwrap_or_else(|e| unreachable!("{target}: {e:?}"));
        (quote.room, quote.room_rule)
    };
    // No main wager: the crate refuses a side wager, so it has no room, by the crate's rule.
    assert_eq!(room(&table, "perfect_pair"), (0, "main_first"));
    let place = |table: &mut Baccarat, target: &str| {
        table
            .command(&GameCommand::Place {
                target: target.into(),
                chips: 1,
            })
            .unwrap_or_else(|e| unreachable!("{target}: {e:?}"));
    };
    table
        .command(&GameCommand::SelectChip { value: 100 })
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    place(&mut table, "player");
    // Half the main stake (the crate's 1/2 coefficient), less what the side bet holds.
    assert_eq!(room(&table, "perfect_pair"), (50, "side_allowance"));
    // A side bet the crate leaves unconstrained has no allowance: the balance binds.
    assert_eq!(room(&table, "player_pair"), (99_900, "balance"));
    // A main wager below its maximum is bounded by the balance less the book.
    assert_eq!(room(&table, "player"), (99_900, "balance"));
    // At its allowance a side bet has no room, by the crate's refusal.
    table
        .command(&GameCommand::SelectChip { value: 50 })
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    place(&mut table, "perfect_pair");
    assert_eq!(room(&table, "perfect_pair"), (0, "side_allowance"));
}

/// Every refusal a player meets is EDGE's words (Q12, Q27, Q31, Q76): the crate's message
/// never reaches them, and the side bet a main stake holds up is named.
#[test]
fn refusals_speak_edges_words() {
    let mut s = server();
    chip(&mut s, 100);
    let first = place(&mut s, "perfect_pair", 1);
    assert_eq!(first["refused"]["rule"], "main_first");
    assert_eq!(
        first["refused"]["reason"],
        "Place Player, Banker or Tie first"
    );
    let six = place(&mut s, "super_six", 1);
    assert_eq!(six["refused"]["rule"], "mode_required");
    assert_eq!(
        six["refused"]["reason"],
        "Banker Six is played without commission"
    );
    place(&mut s, "tie", 1);
    chip(&mut s, 50);
    place(&mut s, "player_bonus", 1);
    let strand = run(
        &mut s,
        Command::Remove {
            target: "tie".into(),
        },
    );
    assert_eq!(strand["refused"]["rule"], "side_dependent", "{strand}");
    assert_eq!(
        strand["refused"]["reason"],
        "Remove Player Bonus first: it rests on your main stake"
    );
    let poor = {
        chip(&mut s, 50_000);
        place(&mut s, "player", 10)
    };
    assert!(poor["ok"].is_object(), "{poor}");
    let broke = place(&mut s, "banker", 1);
    assert_eq!(broke["refused"]["rule"], "insufficient_balance", "{broke}");
    for reply in [&first, &six, &strand, &broke] {
        let reason = reply["refused"]["reason"].as_str().unwrap_or_default();
        assert!(
            !reason.contains("demo") && !reason.contains("Super 6"),
            "{reason}"
        );
    }
}

/// Double grows every target it can, mains first, and names the ones it held and why (Q32).
#[test]
fn double_names_the_targets_it_held() {
    let mut s = server();
    chip(&mut s, 10_000);
    place(&mut s, "player", 1);
    chip(&mut s, 500);
    for _ in 0..20 {
        place(&mut s, "perfect_pair", 1);
    }
    assert_eq!(
        s.snapshot().book.get("perfect_pair").copied(),
        Some(5_000),
        "half the Player stake"
    );
    chip(&mut s, 50);
    place(&mut s, "player_bonus", 1);
    let doubled = run(&mut s, Command::Double);
    assert_eq!(
        doubled["state"]["book"],
        json!({"player": 20_000, "perfect_pair": 10_000, "player_bonus": 100}),
        "{doubled}"
    );
    assert_eq!(doubled["ok"]["held"], json!([]), "{doubled}");
    let again = run(&mut s, Command::Double);
    assert_eq!(
        again["state"]["book"],
        json!({"player": 40_000, "perfect_pair": 10_000, "player_bonus": 200}),
        "{again}"
    );
    assert_eq!(
        again["ok"]["held"],
        json!([{"target": "perfect_pair", "rule": "target_limit"}]),
        "{again}"
    );
    assert_eq!(
        again["ok"]["capped"],
        json!([{"target": "perfect_pair", "live_limit": 10_000}])
    );
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn first_of<'a>(reply: &'a Value, kind: &str) -> &'a Value {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == kind)
        .unwrap_or_else(|| unreachable!("no {kind}: {reply}"))
}

/// DEAL submits the book (ADR BA-0003, Q30, Q70-Q72): a preview stake is removed and
/// refunded, a side bet over its reduced allowance is trimmed, each change is published at
/// its spot before the first card, and the book dealt, quoted and committed is the submitted
/// one.
#[test]
fn the_submission_at_deal_is_shown_before_the_cards_and_is_the_book_played() {
    let mut s = server();
    let start = s.snapshot().balance;
    chip(&mut s, 50);
    place(&mut s, "player", 1);
    chip(&mut s, 100);
    place(&mut s, "tie", 1);
    chip(&mut s, 50);
    let clip = place(&mut s, "perfect_pair", 2);
    assert_eq!(clip["ok"]["placed"], 2, "{clip}");
    assert_eq!(clip["ok"]["warnings"], json!(["allowance_reached"]));
    assert_eq!(
        clip["state"]["book"],
        json!({"player": 50, "tie": 100, "perfect_pair": 75})
    );

    let quoted = run(&mut s, Command::Quote);
    let quote_id = quoted["ok"]["quote"]["quote_id"].clone();
    assert!(quote_id.is_string(), "{quoted}");
    let committed = run(
        &mut s,
        Command::Commit {
            quote_id: quote_id.as_str().map(str::to_owned),
        },
    );
    assert!(committed["ok"].is_object(), "{committed}");
    let submitted = json!({"tie": 100, "perfect_pair": 50});
    assert_eq!(first_of(&committed, "committed")["book"], submitted);
    assert_eq!(first_of(&committed, "accepted")["quote_id"], quote_id);
    assert_eq!(first_of(&committed, "accepted")["stake"], 150);

    let all = kinds(&committed);
    let state = all.iter().position(|k| k == "game_state");
    let accepted = all.iter().position(|k| k == "accepted");
    let dealt = all.iter().position(|k| k == "dealt");
    assert!(state < accepted && accepted < dealt, "{all:?}");
    assert_eq!(
        first_of(&committed, "game_state")["state"],
        json!({
            "mode": "commission",
            "submission": [
                {"target": "player", "previewed": 50, "submitted": 0},
                {"target": "perfect_pair", "previewed": 75, "submitted": 50},
            ],
        }),
        "{committed}"
    );
    let settled = first_of(&committed, "settled")["gross"]
        .as_i64()
        .unwrap_or(0);
    assert_eq!(
        s.snapshot().balance,
        start - 150 + settled,
        "the trims cost nothing"
    );
}

/// A book whose submission is empty is refused `no_valid_wager` with the preview kept, and
/// a coup without trims publishes no submission.
#[test]
fn an_empty_submission_keeps_the_preview_and_a_clean_book_publishes_none() {
    let mut s = server();
    chip(&mut s, 50);
    place(&mut s, "player", 1);
    let quote = run(&mut s, Command::Quote);
    assert_eq!(quote["refused"]["rule"], "no_valid_wager", "{quote}");
    let refused = run(&mut s, Command::Commit { quote_id: None });
    assert_eq!(refused["refused"]["rule"], "no_valid_wager", "{refused}");
    assert_eq!(
        refused["refused"]["reason"],
        "No valid wager · preview retained"
    );
    assert_eq!(refused["state"]["book"], json!({"player": 50}));
    chip(&mut s, 50);
    place(&mut s, "player", 1);
    let clean = run(&mut s, Command::Commit { quote_id: None });
    assert!(clean["ok"].is_object(), "{clean}");
    assert!(!kinds(&clean).contains(&"game_state".to_owned()), "{clean}");
}

/// F1: the allowance's base includes Tie; a 0.50 Player is a preview below its minimum.
#[test]
fn tie_alone_admits_a_perfect_pair_within_half_its_stake() {
    let mut s = server();
    chip(&mut s, 200);
    place(&mut s, "tie", 1);
    chip(&mut s, 100);
    let side = place(&mut s, "perfect_pair", 1);
    assert_eq!(side["ok"]["effective"], 100, "{side}");
    assert_eq!(side["ok"]["warnings"], json!([]));
    let more = place(&mut s, "perfect_pair", 1);
    assert_eq!(more["refused"]["rule"], "side_allowance", "{more}");

    chip(&mut s, 50);
    let preview = place(&mut s, "player", 1);
    assert_eq!(
        preview["ok"]["warnings"],
        json!(["below_minimum"]),
        "{preview}"
    );
}

/// F23 (Q35): the account moving between edits is the next placement's affordability: the
/// table's balance is the spendable less the book before every edit.
#[test]
fn a_deposit_between_edits_is_used_by_the_next_placement() {
    let mut s = server();
    let start = s.snapshot().balance;
    chip(&mut s, 50_000);
    place(&mut s, "player", 1);
    let out = run(
        &mut s,
        Command::Withdraw {
            amount: start - 60_000,
        },
    );
    assert!(out["ok"].is_object(), "{out}");
    let poor = place(&mut s, "banker", 1);
    assert_eq!(poor["refused"]["rule"], "insufficient_balance", "{poor}");
    let back = run(&mut s, Command::Deposit { amount: 50_000 });
    assert!(back["ok"].is_object(), "{back}");
    let placed = place(&mut s, "banker", 1);
    assert_eq!(placed["ok"]["placed"], 1, "{placed}");
    assert_eq!(placed["state"]["balance"], 10_000);
}

/// F7 (Q53): a pair leg has only a fresh-shoe law; mid-shoe a Player plus Player Pair book
/// still quotes and commits.
#[test]
fn a_player_and_player_pair_book_quotes_and_commits_mid_shoe() {
    let mut s = server();
    chip(&mut s, 100);
    place(&mut s, "player", 1);
    let first = run(&mut s, Command::Commit { quote_id: None });
    assert!(first["ok"].is_object(), "{first}");
    assert!(s
        .snapshot()
        .shoe
        .as_ref()
        .is_some_and(|shoe| shoe.dealt > 0));
    run(&mut s, Command::Clear);
    place(&mut s, "player", 1);
    place(&mut s, "player_pair", 1);
    let quote = run(&mut s, Command::Quote);
    assert_eq!(
        quote["ok"]["quote"]["admissibility"],
        json!({"ok": true}),
        "{quote}"
    );
    let committed = run(&mut s, Command::Commit { quote_id: None });
    assert_eq!(
        first_of(&committed, "committed")["book"],
        json!({"player": 100, "player_pair": 100}),
        "{committed}"
    );
}

fn tip(server: &mut TableServer, target: &str) -> Value {
    run(
        server,
        Command::QuoteTarget {
            target: target.into(),
        },
    )
}

/// The hover tooltip of every target answers at the opening's 0.50 chip and beside a main
/// wager (the S3 review: the cost alone went through full-book validation and failed with
/// `backend_error`): a constrained side is priced beside the main it needs, its live limit
/// is of its own leg, and with no main the reply says what to place first.
#[test]
fn every_targets_tooltip_answers_at_the_default_chip_and_beside_a_main() {
    let mut s = server();
    for id in [
        "player",
        "banker",
        "tie",
        "player_pair",
        "banker_pair",
        "perfect_pair",
        "either_pair",
        "player_bonus",
        "banker_bonus",
    ] {
        let reply = tip(&mut s, id);
        assert!(reply["ok"]["target"].is_object(), "{id}: {reply}");
    }
    let lone = tip(&mut s, "perfect_pair");
    assert_eq!(
        lone["ok"]["target"]["admissibility"]["refused"]["rule"], "main_first",
        "{lone}"
    );
    chip(&mut s, 100);
    place(&mut s, "player", 1);
    chip(&mut s, 50);
    let side = tip(&mut s, "perfect_pair");
    let target = &side["ok"]["target"];
    assert_eq!(target["admissibility"], json!({"ok": true}), "{side}");
    // Priced beside the least main that admits it: 0.50 beside a 1.00 Player.
    assert_eq!(target["cost"]["stake"], 150, "{side}");
    assert_eq!(target["live_maximum"], 50, "{side}");
    assert_eq!(target["live_rule"], "side_allowance");
    let six = tip(&mut s, "super_six");
    assert!(six["refused"]["rule"] == "mode_required", "{six}");
}

/// A side's tooltip answers at a larger chip and once the side is at its maximum (the BA-03
/// journey: a 25.00 chip over 200.00 Player and 100.00 Perfect Pair left the tooltip stale,
/// suspected of failing); the reply names the rule the crate meets first.
#[test]
fn a_sides_tooltip_answers_at_its_maximum_and_with_a_large_chip() {
    let mut s = server();
    chip(&mut s, 2_500);
    for id in ["perfect_pair", "player_bonus", "banker_bonus"] {
        let reply = tip(&mut s, id);
        assert!(
            reply["ok"]["target"].is_object(),
            "{id} with no main: {reply}"
        );
    }
    chip(&mut s, 10_000);
    place(&mut s, "player", 2);
    chip(&mut s, 2_500);
    place(&mut s, "perfect_pair", 4);
    let at_max = tip(&mut s, "perfect_pair");
    let target = &at_max["ok"]["target"];
    assert!(target.is_object(), "{at_max}");
    assert_eq!(target["live_maximum"], 0, "{at_max}");
    // Both bind; the crate checks the allowance first.
    assert_eq!(
        target["admissibility"]["refused"]["rule"], "side_allowance",
        "{at_max}"
    );
    for id in ["player_bonus", "banker_bonus", "player", "tie"] {
        let reply = tip(&mut s, id);
        assert!(
            reply["ok"]["target"].is_object(),
            "{id} beside 200.00 Player: {reply}"
        );
    }
}

fn game_states(reply: &Value) -> Vec<Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "game_state")
        .map(|event| event["state"].clone())
        .collect()
}

/// The felt's marks are the table's public state (BA-03 decision D1): what DEAL would
/// return or trim now (the crate's submission projection) and the last placement's clip,
/// published as `game_state` when they change, so the browser and an agent read the same
/// facts and the browser restates no rule.
#[test]
fn the_felt_marks_are_published_when_they_change() {
    let mut s = server();
    chip(&mut s, 50);
    let preview = place(&mut s, "player", 1);
    assert_eq!(
        game_states(&preview),
        [json!({"mode": "commission", "projection": [
            {"target": "player", "previewed": 50, "submitted": 0}
        ]})],
        "{preview}"
    );
    let raised = place(&mut s, "player", 1);
    assert_eq!(game_states(&raised), [json!({"mode": "commission"})]);
    chip(&mut s, 100);
    let clipped = place(&mut s, "perfect_pair", 1);
    assert_eq!(
        game_states(&clipped),
        [json!({"mode": "commission", "clip": {
            "target": "perfect_pair", "chip": 100, "effective": 50,
            "warnings": ["allowance_reached"]
        }})],
        "{clipped}"
    );
    assert_eq!(
        s.snapshot().game,
        Some(game_states(&clipped)[0].clone()),
        "the snapshot holds the marks"
    );
    let next = place(&mut s, "banker", 1);
    assert_eq!(game_states(&next), [json!({"mode": "commission"})]);
    let same = place(&mut s, "banker", 1);
    assert!(game_states(&same).is_empty(), "{same}");
}

/// Q76 at the module: random edit sequences, every refusal one of the table's codes in
/// EDGE's words, and every accepted edit refused by none.
#[test]
fn random_edits_refuse_only_with_the_tables_codes() {
    const CODES: [&str; 18] = [
        "insufficient_balance",
        "mode_required",
        "main_first",
        "side_allowance",
        "target_limit",
        "side_dependent",
        "no_valid_wager",
        "double_none",
        "no_previous_book",
        "previous_unavailable",
        "nothing_on_target",
        "nothing_to_undo",
        "empty_book",
        "book_not_empty",
        "chip_unavailable",
        "not_at_this_table",
        "bets_closed",
        "unknown_target",
    ];
    let ids = [
        "player",
        "banker",
        "tie",
        "player_pair",
        "banker_pair",
        "perfect_pair",
        "either_pair",
        "player_bonus",
        "banker_bonus",
        "super_six",
    ];
    let mut rng = StdRng::seed_from_u64(1076);
    let mut seen = std::collections::BTreeSet::new();
    for round in 0..30 {
        let mut table = Baccarat::new();
        table.open(OpenContext {
            spendable: [500, 5_000, 100_000, 2_000_000][round % 4],
            backend: "local".into(),
            unit: Unit {
                symbol: "USD".into(),
                atomic_per_unit: 100,
            },
            seat: None,
        });
        for _ in 0..80 {
            let target = ids[rng.random_range(0..ids.len())].to_owned();
            let command = match rng.random_range(0..9) {
                0 => GameCommand::SelectChip {
                    value: CHIPS[rng.random_range(0..CHIPS.len())],
                },
                1..=3 => GameCommand::Place {
                    target,
                    chips: rng.random_range(1..5),
                },
                4 => GameCommand::Remove { target },
                5 => GameCommand::Undo,
                6 => GameCommand::Clear,
                7 => GameCommand::Double,
                _ => GameCommand::Rebet,
            };
            match table.command(&command) {
                Ok(edit) => assert!(
                    edit.detail.get("rule").is_none(),
                    "{command:?}: {:?}",
                    edit.detail
                ),
                Err(refusal) => {
                    assert!(CODES.contains(&refusal.rule.as_str()), "{refusal:?}");
                    assert!(!refusal.reason.contains("demo"), "{refusal:?}");
                    seen.insert(refusal.rule.clone());
                }
            }
        }
        // The submission's own refusal, on what the sequence left.
        if let Err(refusal) = table.commit() {
            assert!(CODES.contains(&refusal.rule.as_str()), "{refusal:?}");
            seen.insert(refusal.rule);
        }
    }
    for rule in [
        "main_first",
        "side_allowance",
        "mode_required",
        "nothing_to_undo",
    ] {
        assert!(seen.contains(rule), "{rule} never reached: {seen:?}");
    }
}

/// The `game_state` events of `reply`, in order.
fn states(reply: &Value) -> Vec<Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "game_state")
        .map(|event| event["state"].clone())
        .collect()
}

/// Review round 1 (finding 1): a coup the ledger refuses after its submission still ends the
/// submission's marks, so the felt shows no "returned at DEAL" plate on the reopened book,
/// and the next edit's marks are judged against what the felt really shows.
#[test]
fn a_refused_coup_clears_the_submission_marks_it_published() {
    let mut s = server();
    // A 0.50 Player is a preview DEAL returns; 1,000.00 on Tie is within the balance and
    // beyond the house's single-book profit limit at genesis (A1): the ledger refuses it.
    let deposited = run(&mut s, Command::Deposit { amount: 100_000 });
    assert!(deposited["ok"].is_object(), "{deposited}");
    chip(&mut s, 50);
    place(&mut s, "player", 1);
    chip(&mut s, 50_000);
    let tie = place(&mut s, "tie", 2);
    assert_eq!(
        tie["state"]["book"],
        json!({"player": 50, "tie": 100_000}),
        "{tie}"
    );
    let refused = run(&mut s, Command::Commit { quote_id: None });
    assert!(
        kinds(&refused).contains(&"refused".to_owned()),
        "the ledger refused the coup: {refused}"
    );
    let published = states(&refused);
    assert_eq!(
        published.first().map(|state| state["submission"].clone()),
        Some(json!([{"target": "player", "previewed": 50, "submitted": 0}])),
        "{refused}"
    );
    assert_eq!(
        published.last(),
        Some(&json!({"mode": "commission"})),
        "the submission's marks end with the refused coup: {refused}"
    );
    assert!(!kinds(&refused).contains(&"dealt".to_owned()), "{refused}");
    assert_eq!(refused["state"]["game"], json!({"mode": "commission"}));
    // The reopened book: a 1.00 Player plays, and the felt has no marks to clear.
    chip(&mut s, 100);
    let next = place(&mut s, "player", 1);
    assert_eq!(
        next["state"]["game"],
        json!({"mode": "commission"}),
        "{next}"
    );
}
