//! BA-01: Baccarat's walking skeleton accepted on the merged seam S3, through the real binary
//! over MCP on the local ledger. Each expectation comes from the rule crate itself (its
//! `score`, `Hand::natural`, `Submission`, `Bet::ratio`) or from the economy's own journal,
//! never from the slot under test.
mod support;

use craps_terminal::{
    baccarat::rules::{score, Bet, Card, Table},
    economy::run_pricing::UnavailableReason,
};
use edge_table_server::{
    cards::PublicCard,
    game::{GameCommand, GameModule as _, OpenContext},
    games::baccarat::{shoe::FAMILY, Baccarat},
    protocol::Unit,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
use support::{journal_available, serve, serve_with, state_dir, Client};

const GAME: &str = "baccarat";

fn events(reply: &Value) -> Vec<Value> {
    reply["events"].as_array().cloned().unwrap_or_default()
}

fn kinds(reply: &Value) -> Vec<String> {
    events(reply)
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn of_kind(reply: &Value, kind: &str) -> Vec<Value> {
    events(reply)
        .into_iter()
        .filter(|event| event["kind"] == kind)
        .collect()
}

/// Every `{rank, suit}` object in `value`, however deep.
fn cards_in(value: &Value, out: &mut Vec<PublicCard>) {
    match value {
        Value::Object(map) => {
            if map.len() == 2 && map.contains_key("rank") && map.contains_key("suit") {
                if let Ok(card) = serde_json::from_value(value.clone()) {
                    out.push(card);
                }
                return;
            }
            map.values().for_each(|v| cards_in(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| cards_in(v, out)),
        _ => {}
    }
}

/// The crate's card that prints as `public`.
fn crate_card(public: &Value) -> Card {
    let public: PublicCard = serde_json::from_value(public.clone())
        .unwrap_or_else(|e| unreachable!("a public card: {e}: {public}"));
    (1..=13u8)
        .flat_map(|rank| (0..4u8).map(move |suit| Card { rank, suit }))
        .find(|card| FAMILY.card(card.rank, card.suit) == Some(public))
        .unwrap_or_else(|| unreachable!("no crate card prints as {public:?}"))
}

fn crate_cards(cards: &Value) -> Vec<Card> {
    cards
        .as_array()
        .into_iter()
        .flatten()
        .map(crate_card)
        .collect()
}

/// Every `burn_card` anywhere in `value` is null.
fn assert_no_burn_card(value: &Value, at: &str) {
    match value {
        Value::Object(map) => {
            if let Some(burn) = map.get("burn_card") {
                assert_eq!(*burn, Value::Null, "burn_card shown at {at}: {value}");
            }
            map.values().for_each(|v| assert_no_burn_card(v, at));
        }
        Value::Array(items) => items.iter().for_each(|v| assert_no_burn_card(v, at)),
        _ => {}
    }
}

fn place(client: &mut Client, target: &str, chips: u32) -> Value {
    let reply = client.call("place", &json!({"target": target, "chips": chips}));
    assert!(reply["ok"].is_object(), "place {target}: {reply}");
    reply
}

fn chip(client: &mut Client, value: i64) {
    let reply = client.call("select_chip", &json!({"value": value}));
    assert!(reply["ok"].is_object(), "chip {value}: {reply}");
}

fn open(client: &mut Client) -> Value {
    let opened = client.call("open_table", &json!({"game": GAME}));
    assert!(opened["ok"].is_object(), "{opened}");
    opened
}

#[test]
fn the_listing_and_the_ultra_refusal_carry_the_shared_shoe_message() {
    let dir = state_dir("baccarat-ba01-listing");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let reply = client.call("list_tables", &json!({}));
    let baccarat = reply["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|table| table["game"] == GAME))
        .cloned()
        .unwrap_or_else(|| unreachable!("Baccarat listing: {reply}"));
    let message = UnavailableReason::SharedShoe.message();
    assert_eq!(message, "Runs unavailable · rounds share a shoe");
    assert_eq!(baccarat["available"], true, "{baccarat}");
    for feature in ["projection", "runs"] {
        assert_eq!(baccarat[feature]["available"], false, "{baccarat}");
        assert_eq!(baccarat[feature]["reason"], message, "{baccarat}");
    }
    // The listing names example targets an agent can place (CR-S6-1; Codex review of 81db0738).
    assert_eq!(
        baccarat["targets"],
        json!(["player", "banker", "tie"]),
        "{baccarat}"
    );

    open(&mut client);
    let ultra = client.call("set_rate", &json!({"rate": "ultra"}));
    assert_eq!(ultra["refused"]["rule"], "rate_unavailable", "{ultra}");
    // The listing's Runs reason, served whole (S3 R4, shared-server reconcile ca9c784).
    assert_eq!(ultra["refused"]["reason"], message, "{ultra}");
}

#[test]
fn the_ten_targets_and_their_payout_lines_are_the_crates() {
    let dir = state_dir("baccarat-ba01-roster");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let opened = open(&mut client);
    assert_eq!(
        opened["state"]["table"]["roster"]["targets"], 10,
        "{opened}"
    );
    let artifact: Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("artifacts/baccarat-roster.json"),
        )
        .unwrap_or_default(),
    )
    .unwrap_or_else(|e| unreachable!("artifact: {e}"));
    let ids: Vec<&str> = artifact["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|target| target["id"].as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "player",
            "banker",
            "tie",
            "player_pair",
            "banker_pair",
            "perfect_pair",
            "either_pair",
            "player_bonus",
            "banker_bonus",
            "super_six"
        ],
        "grill Q18's identifiers, none left out"
    );

    // The hover tooltip prints the crate's line where `n:1` cannot (N1). Over MCP the
    // tooltip of a constrained side bet is refused by the ledger (its `alone` cost quotes
    // the side bet without a main, BA-03's Q75/F27), so those lines are read from the
    // module's `TargetQuote` and from the roster artifact (the fallback N1 allows).
    chip(&mut client, 100);
    place(&mut client, "player", 2);
    let banker = client.call("quote", &json!({"target": "banker"}));
    assert_eq!(banker["ok"]["target"]["payout_line"], "0.95:1", "{banker}");
    let mut module = Baccarat::new();
    module.open(OpenContext {
        spendable: 100_000,
        backend: "local".into(),
        unit: Unit {
            symbol: "USD".into(),
            atomic_per_unit: 100,
        },
        seat: None,
    });
    for (target, line) in [
        ("banker", "0.95:1"),
        ("perfect_pair", "25:1 / 200:1"),
        ("player_bonus", "1:1 – 30:1"),
        ("banker_bonus", "1:1 – 30:1"),
    ] {
        let quote = module
            .target_quote(target)
            .unwrap_or_else(|e| unreachable!("{target}: {e:?}"));
        assert_eq!(quote.payout_line.as_deref(), Some(line), "{target}");
        let listed = artifact["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["id"] == target)
            .cloned()
            .unwrap_or_default();
        assert_eq!(listed["payout_line"], line, "{target} in the artifact");
    }
    let player = client.call("quote", &json!({"target": "player"}));
    assert_eq!(player["ok"]["target"]["payout"], 1, "{player}");
    assert_eq!(player["ok"]["target"].get("payout_line"), None, "{player}");
}

/// One coup of Player, Tie and Perfect Pair, read event by event; returns its gross.
fn play_player_tie_perfect_pair(client: &mut Client, dir: &Path, coup: u64) -> i64 {
    let start = journal_available(dir);
    chip(client, 100);
    place(client, "player", 1);
    place(client, "tie", 1);
    chip(client, 50);
    place(client, "perfect_pair", 1);
    let quoted = client.call("quote", &json!({}));
    assert_eq!(
        quoted["ok"]["quote"]["admissibility"],
        json!({"ok": true}),
        "{quoted}"
    );
    let quote_id = quoted["ok"]["quote"]["quote_id"].clone();
    let committed = client.call("commit", &json!({"quote_id": quote_id}));
    assert!(committed["ok"].is_object(), "{committed}");

    let all = kinds(&committed);
    let at_commit = all.iter().position(|k| k == "committed").unwrap_or(99);
    assert_eq!(all[at_commit + 1], "accepted", "{all:?}");
    assert_eq!(
        all[all.len() - 4..],
        ["shoe", "outcome_determined", "settled", "credited"],
        "{all:?}"
    );
    let book = json!({"player": 100, "tie": 100, "perfect_pair": 50});
    assert_eq!(of_kind(&committed, "committed")[0]["book"], book);
    let accepted = &of_kind(&committed, "accepted")[0];
    assert_eq!(accepted["quote_id"], quote_id);
    assert_eq!(accepted["stake"], 250);

    // P1 B1 P2 B2 land face down, then P1 P2 B1 B2 turn; third cards land, then turn.
    let cards: Vec<(String, String, u64)> = events(&committed)
        .iter()
        .filter(|event| event["kind"] == "dealt" || event["kind"] == "turned")
        .map(|event| {
            assert_eq!(event["kind"] == "dealt", event["card"].is_null(), "{event}");
            (
                event["kind"].as_str().unwrap_or_default().to_owned(),
                event["spot"].as_str().unwrap_or_default().to_owned(),
                event["index"].as_u64().unwrap_or(99),
            )
        })
        .collect();
    let step = |kind: &str, spot: &str, index: u64| (kind.to_owned(), spot.to_owned(), index);
    let first = [
        step("dealt", "player", 0),
        step("dealt", "banker", 0),
        step("dealt", "player", 1),
        step("dealt", "banker", 1),
        step("turned", "player", 0),
        step("turned", "player", 1),
        step("turned", "banker", 0),
        step("turned", "banker", 1),
    ];
    assert_eq!(cards[..8], first, "coup {coup}: {cards:?}");
    for pair in cards[8..].chunks(2) {
        assert_eq!(pair[0].0, "dealt", "{cards:?}");
        assert_eq!(pair[1], step("turned", &pair[0].1, 2), "{cards:?}");
    }
    let stamps: Vec<u64> = events(&committed)
        .iter()
        .filter_map(|event| event["reveal_at"].as_u64())
        .collect();
    assert!(stamps.windows(2).all(|w| w[0] <= w[1]), "{stamps:?}");

    let outcome = &of_kind(&committed, "outcome_determined")[0];
    let gross: i64 = outcome["returns"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, value)| value.as_i64())
        .sum();
    let settled = &of_kind(&committed, "settled")[0];
    assert_eq!(settled["gross"], gross);
    assert_eq!(settled["net"], gross - 250);
    let journal = journal_available(dir);
    assert_eq!(journal, start - 250 + gross, "coup {coup}");
    assert_eq!(of_kind(&committed, "credited")[0]["balance"], journal);
    assert_eq!(committed["state"]["balance"], journal, "coup {coup}");
    assert_eq!(
        client.call("state", &json!({}))["state"]["balance"],
        journal
    );
    gross
}

#[test]
fn an_agent_places_player_tie_and_perfect_pair_and_reads_each_coup() {
    let dir = state_dir("baccarat-ba01-journey");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let opened = open(&mut client);
    assert_eq!(opened["state"]["balance"], journal_available(&dir));
    let mut log = Vec::new();
    for coup in 1..=12 {
        let gross = play_player_tie_perfect_pair(&mut client, &dir, coup);
        log.push(json!({"coup": coup, "gross": gross, "balance": journal_available(&dir)}));
    }
    let stream = client.call("events", &json!({"since": 0}));
    assert_no_burn_card(&stream, "the stream");
    write_evidence("journey.json", &json!({"coups": log}));
}

/// The book `place` composes on a crate table, submitted by the crate: the expected
/// `committed.book`.
fn crate_submission(compose: &[(i64, Bet)]) -> BTreeMap<String, i64> {
    let mut table = Table::new(0);
    table.balance = 1_000_000;
    for (amount, bet) in compose {
        table
            .place(*bet, *amount)
            .unwrap_or_else(|e| unreachable!("{bet:?}: {e}"));
    }
    let submission = table.submit().unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(submission.submitted, table.active());
    assert!(submission.refund > 0, "the composed book is trimmed");
    table
        .stakes
        .iter()
        .map(|(bet, stake)| {
            (
                edge_table_server::games::baccarat::roster::target_id(*bet).to_owned(),
                *stake,
            )
        })
        .collect()
}

fn commit_composed(dir_name: &str, compose: &[(i64, Bet, &str)]) -> (Value, Value) {
    let dir = state_dir(dir_name);
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    open(&mut client);
    for (amount, _, target) in compose {
        chip(&mut client, *amount);
        place(&mut client, target, 1);
    }
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    let expected: Vec<(i64, Bet)> = compose.iter().map(|(a, b, _)| (*a, *b)).collect();
    let submitted = crate_submission(&expected);
    let book = of_kind(&committed, "committed")[0]["book"].clone();
    assert_eq!(
        book,
        json!(submitted),
        "committed.book is the crate's submitted book"
    );
    // The trim reaches the journal before the first card (S3's carrier for N3).
    let all = kinds(&committed);
    assert_eq!(all[0], "book_changed", "{all:?}");
    let submit = &events(&committed)[0];
    assert_eq!(submit["command"], "submit");
    assert_eq!(submit["book"], book);
    let first_card = all.iter().position(|k| k == "dealt").unwrap_or(0);
    assert!(first_card > 0, "{all:?}");
    (book, submit.clone())
}

#[test]
fn committed_book_is_the_crates_submitted_book() {
    // A preview stake: Player 0.50 is below its minimum and is released at Deal.
    let (preview, _) = commit_composed(
        "baccarat-ba01-preview",
        &[(50, Bet::Player, "player"), (100, Bet::Banker, "banker")],
    );
    assert_eq!(preview, json!({"banker": 100}));
    // An over-allowance side bet: Tie 0.50 is a preview, so at Deal the main is 1.00 and
    // Perfect Pair 0.75 passes its half-the-main allowance; the crate trims it to 0.50.
    let (trimmed, _) = commit_composed(
        "baccarat-ba01-allowance",
        &[
            (100, Bet::Player, "player"),
            (50, Bet::Tie, "tie"),
            (50, Bet::PerfectPair, "perfect_pair"),
            (50, Bet::PerfectPair, "perfect_pair"),
        ],
    );
    assert_eq!(trimmed, json!({"player": 100, "perfect_pair": 50}));
}

/// The turn order of a coup's cards, as the outcome's `running` lists them.
fn turn_order(player: usize, banker: usize) -> Vec<(&'static str, usize)> {
    let mut order = vec![("player", 0), ("player", 1), ("banker", 0), ("banker", 1)];
    if player > 2 {
        order.push(("player", 2));
    }
    if banker > 2 {
        order.push(("banker", 2));
    }
    order
}

#[test]
fn two_hundred_seeded_coups_score_as_the_crate_and_hide_their_cards_until_committed() {
    let dir = state_dir("baccarat-ba01-coups");
    let seed = dir.with_extension("seed");
    std::fs::write(&seed, "5a".repeat(32)).unwrap_or_else(|e| unreachable!("seed: {e}"));
    let server = serve_with(&dir, &["--seed-file", seed.to_str().unwrap_or_default()]);
    let mut client = Client::connect(&server);
    let opened = open(&mut client);
    let shoe = &opened["state"]["shoe"];
    assert!(shoe.is_object(), "a shoe view right after open: {opened}");
    assert_eq!(shoe["burn_card"], Value::Null);
    assert!(shoe["burned"].as_u64().is_some() && shoe["remaining"].as_u64().is_some());
    assert_no_burn_card(&opened, "open");

    let (mut naturals, mut thirds, mut shoes) = (0, 0, 1);
    chip(&mut client, 100);
    for coup in 1..=200 {
        let target = ["player", "banker", "tie"][coup % 3];
        let placed = place(&mut client, target, 1);
        let committed = client.call("commit", &json!({}));
        assert!(committed["ok"].is_object(), "coup {coup}: {committed}");
        assert_no_burn_card(&placed, "place");
        assert_no_burn_card(&committed, "commit");

        // Nothing before `committed` carries a card of the coup.
        let all = events(&committed);
        let at_commit = all
            .iter()
            .position(|event| event["kind"] == "committed")
            .unwrap_or_else(|| unreachable!("{committed}"));
        let mut early = Vec::new();
        cards_in(&Value::Array(all[..at_commit].to_vec()), &mut early);
        cards_in(&Value::Array(events(&placed)), &mut early);
        assert!(early.is_empty(), "coup {coup}: {early:?}");

        let outcome = &of_kind(&committed, "outcome_determined")[0]["outcome"];
        let player = crate_cards(&outcome["player"]);
        let banker = crate_cards(&outcome["banker"]);
        assert_eq!(outcome["totals"]["player"], score(&player), "{outcome}");
        assert_eq!(outcome["totals"]["banker"], score(&banker), "{outcome}");
        let running: Vec<Value> = turn_order(player.len(), banker.len())
            .into_iter()
            .map(|(spot, index)| {
                let hand = if spot == "player" { &player } else { &banker };
                json!({"spot": spot, "index": index, "total": score(&hand[..=index])})
            })
            .collect();
        assert_eq!(outcome["running"], json!(running), "coup {coup}");
        let natural = [&player, &banker].iter().any(|hand| score(&hand[..2]) >= 8);
        assert_eq!(outcome["natural"], natural, "coup {coup}: {outcome}");
        assert_eq!(outcome.get("margin"), None, "{outcome}");
        naturals += usize::from(natural);
        thirds += usize::from(player.len() > 2 || banker.len() > 2);
        if of_kind(&committed, "shoe").len() > 1 {
            shoes += 1;
        }
        assert_eq!(
            committed["state"]["balance"],
            journal_available(&dir),
            "coup {coup}"
        );
    }
    let state = client.call("state", &json!({}));
    assert_no_burn_card(&state, "state");
    assert!(naturals > 0 && thirds > 0, "{naturals} {thirds}");
    write_evidence(
        "two-hundred-coups.json",
        &json!({"coups": 200, "naturals": naturals, "third_cards": thirds,
                "shoes_seen": shoes, "final_shoe": state["state"]["shoe"]}),
    );
}

/// Writes `name` under the evidence directory when `BA01_EVIDENCE` names it.
fn write_evidence(name: &str, value: &Value) {
    if let Ok(dir) = std::env::var("BA01_EVIDENCE") {
        let _ = std::fs::create_dir_all(&dir);
        let text = serde_json::to_string_pretty(value).unwrap_or_default();
        let _ = std::fs::write(Path::new(&dir).join(name), text + "\n");
    }
}

/// The module seated on the local ledger, with `spendable` as the table believes it.
fn seated(spendable: i64) -> (Baccarat, i64) {
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
    use edge_table_server::backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend as _,
    };
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock, [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"))
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("seat: {e}"));
    let seat = ledger.seat(DEVELOPMENT);
    let available = seat
        .as_ref()
        .map_or(0, edge_table_server::seat::TableSeat::available);
    let mut module = Baccarat::new();
    module.open(OpenContext {
        spendable,
        backend: "local".into(),
        unit: Unit {
            symbol: "USD".into(),
            atomic_per_unit: 100,
        },
        seat,
    });
    (module, available)
}

fn edit(module: &mut Baccarat, command: &GameCommand) -> Value {
    let edit = module
        .command(command)
        .unwrap_or_else(|e| unreachable!("{command:?}: {e:?}"));
    serde_json::to_value(&edit.events).unwrap_or_default()
}

/// After the ledger refuses a committed book, the submitted book stays on the felt (ADR
/// BA-0003) and is where Undo starts: the submission released the preview's chips, so
/// Undo cannot bring the pre-submission stakes back. Rebet restores the preview (as the
/// crate's `submit` recorded it).
#[test]
fn after_a_ledger_refusal_the_submitted_book_stays_and_undo_cannot_restore_the_preview() {
    let (_, available) = seated(0);
    // The table believes in more than the ledger holds: the ledger refuses the book.
    let (mut module, _) = seated(available * 10);
    edit(&mut module, &GameCommand::SelectChip { value: 50 });
    edit(
        &mut module,
        &GameCommand::Place {
            target: "player".into(),
            chips: 1,
        },
    );
    edit(&mut module, &GameCommand::SelectChip { value: 50_000 });
    let chips = u32::try_from(available / 50_000 + 1).unwrap_or(1);
    edit(
        &mut module,
        &GameCommand::Place {
            target: "banker".into(),
            chips,
        },
    );
    let banker = i64::from(chips) * 50_000;
    let committed = module.commit().unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(
        serde_json::to_value(&committed).unwrap_or_default(),
        json!({"banker": banker})
    );
    let played = module.play();
    let refused = match &played {
        Ok(steps) => steps
            .iter()
            .any(|step| matches!(step, edge_table_server::seat::Step::Refused(_))),
        Err(_) => true,
    };
    assert!(refused, "the ledger refuses: {played:?}");
    module.release();

    let undo = module.command(&GameCommand::Undo);
    assert_eq!(
        undo.map(|_| ()).map_err(|refusal| refusal.rule),
        Err("nothing_to_undo".to_owned()),
        "Undo starts from the submitted book"
    );
    let cleared = edit(&mut module, &GameCommand::Clear);
    assert_eq!(cleared[0]["book"], json!({}), "{cleared}");
    let undone = edit(&mut module, &GameCommand::Undo);
    assert_eq!(
        undone[0]["book"],
        json!({"banker": banker}),
        "the felt held the submitted book"
    );
    edit(&mut module, &GameCommand::Clear);
    let rebet = edit(&mut module, &GameCommand::Rebet);
    assert_eq!(
        rebet[0]["book"],
        json!({"player": 50, "banker": banker}),
        "Rebet restores the preview"
    );
}

fn shoe_view(module: &mut Baccarat) -> edge_table_server::cards::ShoeView {
    module
        .opening()
        .into_iter()
        .find_map(|step| match step {
            edge_table_server::seat::Step::Shoe { view, .. } => Some(view),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("the opening shows the shoe"))
}

/// A table reopened without a seat shows a fresh shoe 1, not the last shoe renumbered, and
/// a coup refused for want of a seat deals, burns and reshuffles nothing (S3 review
/// finding 1).
#[test]
fn a_seatless_table_shows_a_fresh_shoe_and_a_refused_coup_touches_no_shoe() {
    let (mut module, _) = seated(10_000_000);
    edit(&mut module, &GameCommand::SelectChip { value: 100 });
    let mut coups = 0;
    while !shoe_view(&mut module).cut_reached {
        edit(
            &mut module,
            &GameCommand::Place {
                target: "player".into(),
                chips: 1,
            },
        );
        module.commit().unwrap_or_else(|e| unreachable!("{e:?}"));
        module.play().unwrap_or_else(|e| unreachable!("{e:?}"));
        coups += 1;
        assert!(coups < 200, "the cut card comes out within a shoe");
    }
    assert_eq!(shoe_view(&mut module).shoe, 1);

    module.open(OpenContext {
        spendable: 100_000,
        backend: "local".into(),
        unit: Unit {
            symbol: "USD".into(),
            atomic_per_unit: 100,
        },
        seat: None,
    });
    let fresh = shoe_view(&mut module);
    assert_eq!(
        (fresh.shoe, fresh.dealt, fresh.cut_reached),
        (1, 0, false),
        "{fresh:?}"
    );
    edit(&mut module, &GameCommand::SelectChip { value: 100 });
    edit(
        &mut module,
        &GameCommand::Place {
            target: "player".into(),
            chips: 1,
        },
    );
    module.commit().unwrap_or_else(|e| unreachable!("{e:?}"));
    let refused = module.play().map(|_| ()).map_err(|refusal| refusal.rule);
    assert_eq!(refused, Err("table_unavailable".to_owned()));
    module.release();
    assert_eq!(
        shoe_view(&mut module),
        fresh,
        "the refused coup touched no shoe"
    );
}
