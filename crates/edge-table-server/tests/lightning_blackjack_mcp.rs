//! LJ-02 at the public seam: the real binary and stdio MCP proxy, the stream's fold,
//! the economy's exported journal, and replay through the same server seam as a browser.
//! The test-only seed finder uses the Rust rules to choose real shuffled hands.
mod support;

use craps_terminal::blackjack::economy::{winning_category, Variant};
use craps_terminal::blackjack::rules::{Bet, Decision, Phase as NativePhase, Table};
use craps_terminal::{
    economy::{
        clock::{ScriptedClock, UnixTime},
        journal::{events::EconomicEvent, ledger::Genesis, Journal},
        quote::policy::Profile,
        run_pricing::UnavailableReason,
        units::{AtomicPerChip, Cents},
    },
    lightning_blackjack::rules::{Lightning, MODEL_ID},
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        AccountOp, LedgerBackend,
    },
    game::{GameCommand, GameModule, GameRegistry, OpenContext},
    games::lightning_blackjack::{book, module::LeydenTable},
    protocol::{EventBody, PublicEvent, Snapshot},
    seat::{table_seed, Step},
    server::{Identity, TableServer},
    transcript::{self, canonical_journal},
};
use serde_json::{json, Value};
use std::{fmt::Write, path::Path};
use support::{journal_available, serve_with, state_dir, Client, Server};

const GAME: &str = "lightning-blackjack";
const MAIN: &str = "hand-1.main";
const STAKE: i64 = 100;
/// An opt-in development donation through the published economy API, recorded in the
/// transcript header. Stock genesis refuses even Main 1.00 at A5; LJ-15 measures limits.
const DONATION: i64 = 1_000_000_000;

fn events<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}

fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    let all = client.call("events", &json!({"since": 0}));
    let stream: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
        .unwrap_or_else(|e| unreachable!("events: {e}: {all}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&stream)).unwrap_or_default(),
        reply["state"],
        "fold equals served after {tool}: {reply}"
    );
    if reply["state"]["phase"] == "deciding" {
        assert!(
            reply["state"]["cards"]["dealer"][1].is_null(),
            "hole card before turned: {reply}"
        );
    }
    for event in reply["events"].as_array().into_iter().flatten() {
        assert!(
            !(event["kind"] == "book_changed" && event["command"] == "carry"),
            "the carry never becomes a second wager: {event}"
        );
        if event["kind"] == "game_state" && !event["state"]["advice"].is_null() {
            assert!(
                matches!(
                    event["state"]["stage"].as_str(),
                    Some("player" | "insurance")
                ),
                "advice only while deciding: {event}"
            );
        }
    }
    reply
}

fn seed_hex(seed: &[u8; 32]) -> String {
    seed.iter().fold(String::new(), |mut text, byte| {
        write!(&mut text, "{byte:02x}").unwrap_or_else(|e| unreachable!("seed: {e}"));
        text
    })
}

fn seeded_server(dir: &Path, seed: &[u8; 32]) -> Server {
    let path = dir.join("fixed-seed");
    std::fs::write(&path, seed_hex(seed)).unwrap_or_else(|e| unreachable!("seed: {e}"));
    let clock = dir.join("clock-offset");
    std::fs::write(&clock, "0").unwrap_or_else(|e| unreachable!("clock: {e}"));
    let server = serve_with(
        dir,
        &[
            "--seed-file",
            path.to_str().unwrap_or_default(),
            "--house-donation",
            &DONATION.to_string(),
            "--clock-file",
            clock.to_str().unwrap_or_default(),
        ],
    );
    // A healthy daily close sets the certificate's anchor to the donated capacity.
    // Donation alone raises live capacity (A5), while A6 still reads the prior anchor.
    std::fs::write(&clock, "86401").unwrap_or_else(|e| unreachable!("advance clock: {e}"));
    server
}

fn deal_native(table: &mut Table, lightning: &mut Lightning) {
    table
        .place(0, Bet::Main, STAKE)
        .unwrap_or_else(|e| unreachable!("place: {e}"));
    lightning.pending_fee = STAKE;
    lightning.allocated_lightning = STAKE.min(lightning.eligible_limit);
    let offer = lightning.pending_offer();
    lightning.freeze(table, offer);
    lightning.publish_offer();
    table.deal().unwrap_or_else(|e| unreachable!("deal: {e}"));
    table
        .reveal_opening()
        .unwrap_or_else(|e| unreachable!("opening: {e}"));
}

fn stand_native(table: &mut Table) {
    if table.phase == NativePhase::Insurance {
        table
            .decide(Decision::DeclineInsurance)
            .unwrap_or_else(|e| unreachable!("insurance: {e}"));
    }
    while table.phase == NativePhase::Player {
        table
            .decide(Decision::Stand)
            .unwrap_or_else(|e| unreachable!("stand: {e}"));
    }
    table
        .complete_dealer()
        .unwrap_or_else(|e| unreachable!("dealer: {e}"));
}

/// One first hand has an ace up, takes insurance, splits and wins. The next hand on
/// the same table wins with the first hand's earned carry. No fixture overrides a draw.
fn journey_seed() -> [u8; 32] {
    for counter in 0..=u16::MAX {
        let mut seed = [0x4c; 32];
        seed[..2].copy_from_slice(&counter.to_le_bytes());
        let (mut table, mut lightning) = book::configured(table_seed(&seed, DEVELOPMENT, GAME, 0));
        table.balance = 1_000_000_000;
        deal_native(&mut table, &mut lightning);
        if table.phase != NativePhase::Insurance {
            continue;
        }
        table
            .decide(Decision::Insure)
            .unwrap_or_else(|e| unreachable!("insure: {e}"));
        if table.can_decide(Decision::Split).is_err() {
            continue;
        }
        table
            .decide(Decision::Split)
            .unwrap_or_else(|e| unreachable!("split: {e}"));
        stand_native(&mut table);
        let results = table.projected_settlements().unwrap_or_default();
        let Some(multiplier) = Variant::Lightning(lightning.boost()).earned(&results, &table)
        else {
            continue;
        };
        table
            .settle()
            .unwrap_or_else(|e| unreachable!("settle: {e}"));
        lightning.carried_multiplier = multiplier.0;
        lightning.eligible_limit = STAKE;
        deal_native(&mut table, &mut lightning);
        stand_native(&mut table);
        let results = table.projected_settlements().unwrap_or_default();
        if winning_category(&results, &table).is_some() {
            return seed;
        }
    }
    unreachable!("no seeded insurance/split/win then covered-win sequence in 65536 candidates")
}

/// The seed recorded in the ticket for LJ-03's parity journey (Q151).
const JOURNEY_SEED: &str = "53044c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c";

#[test]
fn the_recorded_journey_seed_is_the_seed_finders() {
    assert_eq!(seed_hex(&journey_seed()), JOURNEY_SEED);
}

fn available_offer(reply: &Value, action: &str) -> Option<Value> {
    reply["state"]["offers"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|offer| offer["action"] == action && offer["unavailable"].is_null())
        .cloned()
}

fn decide(client: &mut Client, last: &Value, action: &str, request: &str) -> Value {
    let offer =
        available_offer(last, action).unwrap_or_else(|| unreachable!("{action} offered: {last}"));
    let mut arguments = json!({
        "action": action,
        "intent": last["state"]["intent"],
        "revision": last["state"]["offers_revision"],
        "request": request,
    });
    if let Some(target) = offer["target"].as_str() {
        arguments["target"] = json!(target);
    }
    let reply = step(client, "decide", &arguments);
    assert!(reply["ok"].is_object(), "{reply}");
    reply
}

fn assert_hidden(reply: &Value) {
    fn walk(value: &Value) {
        match value {
            Value::Object(fields) => {
                for (key, field) in fields {
                    if key == "history" {
                        // Previously accepted rounds' public offers remain in history.
                        continue;
                    }
                    if matches!(key.as_str(), "offer" | "round_offer" | "quotes") {
                        assert!(
                            field.is_null(),
                            "unaccepted offer leaked through {key}: {field}"
                        );
                    }
                    walk(field);
                }
            }
            Value::Array(items) => items.iter().for_each(walk),
            _ => {}
        }
    }
    walk(reply);
}

fn assert_deal(reply: &Value, covered: bool) {
    assert!(reply["ok"].is_object(), "{reply}");
    let stream = reply["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("{reply}"));
    let accepted = stream
        .iter()
        .position(|e| e["kind"] == "accepted")
        .unwrap_or_else(|| unreachable!("accepted: {reply}"));
    for event in &stream[..accepted] {
        assert_hidden(event);
    }
    let published = &stream[accepted + 1];
    assert_eq!(published["kind"], "game_state", "{reply}");
    assert_eq!(
        published["state"]["offer"].as_array().map(Vec::len),
        Some(6)
    );
    assert_eq!(
        published["state"]["consumed"].is_object(),
        covered,
        "{reply}"
    );
    let dealt = events(reply, "dealt");
    assert_eq!(dealt.len(), 4, "the four opening cards: {reply}");
    assert_eq!(dealt[0]["spot"], "hand-1/1");
    assert_eq!(dealt[1]["spot"], "dealer");
    assert_eq!(dealt[2]["spot"], "hand-1/1");
    assert_eq!(dealt[3]["spot"], "dealer");
    assert!(dealt[..3].iter().all(|event| event["card"].is_object()));
    assert!(dealt[3]["card"].is_null(), "the hole card is face down");
    assert_eq!(events(reply, "shoe").len(), 1, "a fresh shoe: {reply}");
    if reply["state"]["phase"] == "deciding" {
        assert!(reply["state"]["cards"]["dealer"][1].is_null(), "{reply}");
        assert_eq!(events(reply, "offered").len(), 1, "{reply}");
        for field in ["offer", "hands", "turn", "stage", "dealer_total", "advice"] {
            assert!(
                reply["state"]["game"].get(field).is_some(),
                "{field}: {reply}"
            );
        }
    }
}

fn assert_money(reply: &Value, dir: &Path) {
    assert_eq!(reply["state"]["balance"], journal_available(dir), "{reply}");
}

fn assert_decision_debit(before: i64, reply: &Value, dir: &Path, amount: i64, kind: &str) {
    let additions = events(reply, "stake_added");
    assert_eq!(additions.len(), 1, "{reply}");
    assert_eq!(additions[0]["amount"], amount, "{reply}");
    assert_eq!(additions[0]["stake_kind"], kind, "{reply}");
    let paid: i64 = events(reply, "settled")
        .iter()
        .map(|e| e["paid_now"].as_i64().unwrap_or_default())
        .sum();
    assert_eq!(
        journal_available(dir),
        before - amount + paid,
        "one debit: {reply}"
    );
    assert_money(reply, dir);
}

fn assert_settled(reply: &Value, dir: &Path, covered: bool) -> Value {
    let stream = reply["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("{reply}"));
    let position = |kind| {
        stream
            .iter()
            .position(|e| e["kind"] == kind)
            .unwrap_or_else(|| unreachable!("{kind}: {reply}"))
    };
    assert!(position("turned") < position("outcome_determined"));
    assert!(position("outcome_determined") < position("settled"));
    assert!(position("settled") < position("credited"));
    let outcome_event = &stream[position("outcome_determined")];
    let outcome = &outcome_event["outcome"];
    for field in [
        "dealer",
        "hands",
        "insurance",
        "fee",
        "offer",
        "consumed",
        "earned",
        "gross",
        "net",
    ] {
        assert!(outcome.get(field).is_some(), "missing {field}: {outcome}");
    }
    for field in ["cards", "total", "natural", "bust"] {
        assert!(
            outcome["dealer"].get(field).is_some(),
            "missing dealer.{field}: {outcome}"
        );
    }
    let mut gross = outcome["insurance"]["gross"].as_i64().unwrap_or_default();
    for hand in outcome["hands"].as_array().into_iter().flatten() {
        for field in [
            "id",
            "cards",
            "total",
            "result",
            "stake",
            "doubled",
            "from_split",
            "base_gross",
            "covered",
            "plain",
            "boost",
            "jar",
        ] {
            assert!(hand.get(field).is_some(), "missing hand.{field}: {hand}");
        }
        gross += hand["base_gross"].as_i64().unwrap_or_default()
            + hand["boost"].as_i64().unwrap_or_default();
        assert_eq!(
            hand["covered"].as_i64().unwrap_or_default()
                + hand["plain"].as_i64().unwrap_or_default(),
            hand["stake"].as_i64().unwrap_or_default()
        );
    }
    assert_eq!(outcome["fee"], STAKE);
    assert_eq!(
        outcome["gross"], gross,
        "display parts equal Variant::gross"
    );
    assert_eq!(outcome_event["returns"][MAIN], gross);
    assert_eq!(outcome["consumed"].is_object(), covered);
    let earned_at = stream
        .iter()
        .enumerate()
        .find(|(_, e)| e["kind"] == "game_state" && e["state"]["earned"].is_object())
        .map_or_else(|| unreachable!("earned: {reply}"), |(at, _)| at);
    assert!(position("settled") < earned_at && earned_at < position("credited"));
    assert_eq!(reply["state"]["phase"], "open");
    assert!(reply["state"]["game"]["offer"].is_null());
    assert!(reply["state"]["game"]["consumed"].is_null());
    assert!(reply["state"]["game"]["advice"].is_null());
    assert_money(reply, dir);
    assert_carry_matches_ledger(reply, outcome, dir);
    outcome.clone()
}

fn assert_carry_matches_ledger(reply: &Value, outcome: &Value, dir: &Path) {
    let (envelopes, journal) = support::journal(dir);
    let account = support::player(&envelopes);
    let carry = journal
        .state()
        .exposure
        .carries
        .get(&account)
        .unwrap_or_else(|| unreachable!("the winning hand booked a carry"));
    assert_eq!(
        reply["state"]["game"]["carry"]["multiplier"],
        carry.carry.multiplier.0
    );
    assert_eq!(
        reply["state"]["game"]["carry"]["limit"],
        carry.carry.limit.0
    );
    let booked = envelopes
        .iter()
        .rev()
        .find_map(|e| match e.event {
            EconomicEvent::CarryBooked(carry) => Some(carry),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("CarryBooked"));
    assert_eq!(outcome["earned"]["multiplier"], booked.carry.multiplier.0);
    assert_eq!(outcome["earned"]["limit"], booked.carry.limit.0);
}

#[test]
fn the_mcp_table_describes_the_fee_policy_and_refuses_projection_ultra_and_empty_commit_without_leaks(
) {
    let dir = state_dir("leyden-metadata");
    let server = seeded_server(&dir, &[0x4c; 32]);
    let mut client = Client::connect(&server);
    let listed = step(&mut client, "list_tables", &json!({}));
    let listing = listed["ok"]["tables"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|table| table["game"] == GAME)
        .unwrap_or_else(|| unreachable!("{listed}"));
    assert_eq!(listing["name"], "Leyden Twenty-One");
    assert_eq!(
        listing["round"],
        "one hand against the dealer; a win keeps its multiplier for your next hand"
    );
    assert_eq!(listing["available"], true);
    let reason = UnavailableReason::DecisionOrContract.message();
    for capability in ["projection", "runs"] {
        assert_eq!(listing[capability]["available"], false);
        assert_eq!(listing[capability]["reason"], reason);
    }
    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    assert!(opened["ok"].is_object(), "{opened}");
    assert_hidden(&opened);
    let table = &opened["state"]["table"];
    assert_eq!(table["chips"], json!([100, 200, 500, 2500, 10000, 50000]));
    assert_eq!(
        table["limits"],
        json!({"stake_quantum": 100, "table_limit": 500_000})
    );
    // LJ-07, LJ-09: the Normal and Turbo cadences on the local ledger; Ultra refused for the
    // economy's own reason.
    for rate in ["normal", "turbo"] {
        assert!(
            table["cadence"]["rates"][rate]["local"]["beats"].is_object(),
            "{table}"
        );
    }
    assert_eq!(
        table["cadence"]["rates"]["ultra"]["unavailable"], reason,
        "{table}"
    );
    assert_eq!(table["cadence"]["model_id"], MODEL_ID);
    assert_eq!(table["cadence"]["fee_rate"], "1");
    let artifact = edge_table_server::games::lightning_blackjack::roster::artifact();
    assert_eq!(artifact.model_id, MODEL_ID);
    assert_eq!(artifact.targets[0].fee_rate, "1");
    assert_eq!(
        table["roster"]["artifact"],
        edge_table_server::games::lightning_blackjack::roster::FILE
    );
    let actions: Vec<_> = table["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|action| {
            (
                action["id"].as_str().unwrap_or_default(),
                action["key"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        actions,
        [
            ("hit", "h"),
            ("stand", "s"),
            ("double", "d"),
            ("split", "p"),
            ("insurance", "y"),
            ("no_insurance", "n")
        ]
    );
    let before = std::fs::read(dir.join("journal.jsonl")).unwrap_or_default();
    let empty = step(&mut client, "commit", &json!({}));
    assert_eq!(empty["refused"]["rule"], "empty_book");
    assert_hidden(&empty);
    step(&mut client, "place", &json!({"target": MAIN}));
    for (tool, arguments) in [
        ("project", json!({"runs": 10})),
        ("set_rate", json!({"rate": "ultra"})),
    ] {
        let refused = step(&mut client, tool, &arguments);
        assert!(refused["refused"].is_object(), "{refused}");
        if tool == "project" {
            // Seam request S3 R4 (project half) landed on feature/games-local: shared
            // `project` now serves the economy's advertised reason whole.
            assert_eq!(refused["refused"]["reason"], reason, "{refused}");
        } else if tool == "set_rate" {
            // Seam request S3 R4 (set_rate half) landed with the shared-server reconcile
            // (ca9c784): `ultra_unavailable` serves the listing's Runs reason whole.
            assert_eq!(refused["refused"]["reason"], reason, "{refused}");
        }
        assert_hidden(&refused);
        assert_eq!(
            std::fs::read(dir.join("journal.jsonl")).unwrap_or_default(),
            before
        );
    }
}

#[test]
fn project_uses_the_economys_advertised_unavailable_reason() {
    let dir = state_dir("leyden-projection-policy-gap");
    let server = seeded_server(&dir, &[0x4c; 32]);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    step(&mut client, "place", &json!({"target": MAIN}));
    let projected = step(&mut client, "project", &json!({"runs": 10}));
    assert_eq!(
        projected["refused"]["reason"],
        UnavailableReason::DecisionOrContract.message()
    );
}

#[test]
fn ultra_uses_the_economys_advertised_unavailable_reason() {
    let dir = state_dir("leyden-ultra-policy-gap");
    let server = seeded_server(&dir, &[0x4c; 32]);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    let refused = step(&mut client, "set_rate", &json!({"rate": "ultra"}));
    assert_eq!(
        refused["refused"]["reason"],
        UnavailableReason::DecisionOrContract.message()
    );
}

#[test]
fn a_hit_keeps_the_hole_hidden_then_stand_settles_in_its_own_call() {
    let seed = (0..=u16::MAX)
        .find_map(|counter| {
            let mut seed = [0x48; 32];
            seed[..2].copy_from_slice(&counter.to_le_bytes());
            let (mut table, mut lightning) =
                book::configured(table_seed(&seed, DEVELOPMENT, GAME, 0));
            deal_native(&mut table, &mut lightning);
            if table.phase != NativePhase::Player || table.decide(Decision::Hit).is_err() {
                return None;
            }
            (table.phase == NativePhase::Player).then_some(seed)
        })
        .unwrap_or_else(|| unreachable!("a hand whose hit leaves a decision"));
    let dir = state_dir("leyden-hit-stand");
    let server = seeded_server(&dir, &seed);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    step(&mut client, "place", &json!({"target": MAIN}));
    let dealt = step(&mut client, "commit", &json!({}));
    assert_deal(&dealt, false);
    let before = journal_available(&dir);
    let hit = decide(&mut client, &dealt, "hit", "hit");
    assert_eq!(hit["state"]["phase"], "deciding", "{hit}");
    assert_eq!(events(&hit, "dealt").len(), 1);
    assert!(events(&hit, "turned").is_empty());
    assert!(events(&hit, "stake_added").is_empty());
    assert_eq!(journal_available(&dir), before);
    assert_money(&hit, &dir);
    let stood = decide(&mut client, &hit, "stand", "stand");
    assert_eq!(stood["state"]["phase"], "open", "{stood}");
    assert_eq!(events(&stood, "turned").len(), 1);
    assert_eq!(events(&stood, "settled").len(), 1);
    assert_money(&stood, &dir);
}

#[test]
fn stdio_insurance_split_win_reopens_and_redeems_on_a_covered_win_then_replays() {
    let seed = journey_seed();
    let dir = state_dir("leyden-carry-journey");
    let server = seeded_server(&dir, &seed);
    let mut client = Client::connect(&server);
    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    assert_hidden(&opened);
    let mut request = 0;
    let mut last = Value::Null;
    let mut expected_offer = Lightning::new(table_seed(&seed, DEVELOPMENT, GAME, 0));
    let mut outcomes = Vec::new();
    for round in 0..2 {
        if round == 1 {
            let carry = last["state"]["game"]["carry"].clone();
            step(
                &mut client,
                "open_table",
                &json!({"game": "american-roulette"}),
            );
            let reopened = step(&mut client, "open_table", &json!({"game": GAME}));
            assert_eq!(reopened["state"]["game"]["carry"], carry);
            assert_hidden(&reopened);
        }
        step(&mut client, "select_chip", &json!({"value": STAKE}));
        let placed = step(&mut client, "place", &json!({"target": MAIN}));
        assert_eq!(placed["state"]["total_bet"], STAKE);
        assert_eq!(
            placed["state"]["balance"],
            journal_available(&dir) - 2 * STAKE
        );
        assert_hidden(&placed);
        assert_betting_fields(&placed);
        let quoted = step(&mut client, "quote", &json!({}));
        assert_eq!(quoted["ok"]["quote"]["fees"], STAKE);
        assert_hidden(&quoted);
        // A deliberately stale ID must not advance chance, write money, or expose the offer.
        let before = std::fs::read(dir.join("journal.jsonl")).unwrap_or_default();
        let refused = step(&mut client, "commit", &json!({"quote_id": "0".repeat(64)}));
        assert_eq!(refused["refused"]["rule"], "quote_changed", "{refused}");
        assert_hidden(&refused);
        assert_eq!(
            std::fs::read(dir.join("journal.jsonl")).unwrap_or_default(),
            before
        );
        last = step(
            &mut client,
            "commit",
            &json!({"quote_id": quoted["ok"]["quote"]["quote_id"]}),
        );
        assert_deal(&last, round == 1);
        let published = events(&last, "game_state")[0]["state"]["offer"].clone();
        let native_offer = expected_offer.pending_offer();
        assert_eq!(published, json!(native_offer));
        expected_offer.round_offer = native_offer;
        expected_offer.publish_offer();
        assert_money(&last, &dir);
        if round == 0 {
            let before = journal_available(&dir);
            request += 1;
            last = decide(&mut client, &last, "insurance", &format!("r{request}"));
            assert_decision_debit(before, &last, &dir, STAKE / 2, "insurance");
            let before = journal_available(&dir);
            request += 1;
            last = decide(&mut client, &last, "split", &format!("r{request}"));
            assert_decision_debit(before, &last, &dir, STAKE, "split");
            assert!(
                available_offer(&last, "double").is_none(),
                "no double after split: {last}"
            );
        }
        last = finish_by_standing(&mut client, &dir, last, &mut request);
        outcomes.push(assert_settled(&last, &dir, round == 1));
    }
    assert!(
        outcomes[1]["hands"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|h| h["boost"].as_i64().unwrap_or_default() > 0),
        "the second win uses its charge: {}",
        outcomes[1]
    );
    let settled_count = support::journal(&dir)
        .0
        .iter()
        .filter(|e| matches!(e.event, EconomicEvent::Settled(_)))
        .count();
    assert_eq!(settled_count, 2, "each hand settles once");
    let stats = step(&mut client, "statistics", &json!({"window": 50}));
    assert!(stats["ok"].is_object(), "{stats}");
    assert_statistics(&stats, &outcomes);
    last = step(&mut client, "state", &json!({}));
    drop(client);
    drop(server);
    assert_transcript_replay_and_parity(&dir, seed, &last["state"]);
}

/// Every betting field of the spec's game state (ADR 0001) on a placed Main.
fn assert_betting_fields(placed: &Value) {
    // Every betting field of the spec's game state (ADR 0001).
    let betting = &placed["state"]["game"];
    for field in [
        "main",
        "fee",
        "cost",
        "qualified",
        "ordinary",
        "cover",
        "unused",
        "spot",
    ] {
        assert!(betting["betting"].get(field).is_some(), "{field}: {placed}");
    }
    assert_eq!(betting["betting"]["fee"], STAKE, "{placed}");
    assert!(betting["chips"].is_array(), "{placed}");
    assert!(betting.get("carry").is_some(), "{placed}");
}

/// The minimal statistics after the journey's two rounds.
fn assert_statistics(stats: &Value, outcomes: &[Value]) {
    // Two rounds; the first split, so three hands, each one a win, a loss or a push. The
    // journey's seed wins the split round and the covered round (at least two wins).
    let figures = &stats["ok"]["statistics"];
    let played: usize = outcomes
        .iter()
        .map(|outcome| outcome["hands"].as_array().map_or(0, Vec::len))
        .sum();
    assert_eq!(played, 3, "{outcomes:?}");
    assert_eq!(figures["rounds"], 2, "{stats}");
    assert_eq!(figures["hands"], 3, "{stats}");
    let ended = ["wins", "losses", "pushes"]
        .iter()
        .map(|field| figures[field].as_u64().unwrap_or(u64::MAX))
        .sum::<u64>();
    assert_eq!(ended, 3, "{stats}");
    assert!(figures["wins"].as_u64() >= Some(2), "{stats}");
    assert_eq!(
        figures["note"], "Each hand's jars are drawn fresh",
        "{stats}"
    );
}

fn finish_by_standing(
    client: &mut Client,
    dir: &Path,
    mut last: Value,
    request: &mut i32,
) -> Value {
    while last["state"]["phase"] == "deciding" {
        let before = std::fs::read(dir.join("journal.jsonl")).unwrap_or_default();
        *request += 1;
        let refused = step(
            client,
            "decide",
            &json!({"action": "cash_out", "intent": last["state"]["intent"], "revision": last["state"]["offers_revision"], "request": format!("r{request}")}),
        );
        assert_eq!(refused["refused"]["rule"], "not_offered", "{refused}");
        assert_eq!(
            std::fs::read(dir.join("journal.jsonl")).unwrap_or_default(),
            before
        );
        let action = if available_offer(&last, "no_insurance").is_some() {
            "no_insurance"
        } else {
            "stand"
        };
        *request += 1;
        last = decide(client, &last, action, &format!("r{request}"));
        assert_money(&last, dir);
    }
    last
}

fn assert_transcript_replay_and_parity(dir: &Path, seed: [u8; 32], served: &Value) {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (header, records) =
        transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    assert_eq!(header.house_donation, Some(DONATION));
    let ledger = LocalLedger::development(clock.clone(), seed)
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let mut replayed = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    transcript::replay(&records, &mut replayed, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(
        serde_json::to_value(replayed.snapshot()).unwrap_or_default(),
        *served
    );
    assert_eq!(journal.envelopes(), support::journal(dir).0);
    assert_eq!(
        canonical_journal(&records),
        canonical_journal(replayed.transcript())
    );

    // A browser uses the same TableServer command grammar. Run those commands under
    // its caller/identity label on an independent ledger and compare canonical journals.
    let browser_clock = ScriptedClock::at(UnixTime(header.genesis));
    let browser_ledger = LocalLedger::development(browser_clock.clone(), seed)
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
        .unwrap_or_else(|e| unreachable!("browser ledger: {e}"));
    let browser_journal = browser_ledger.journal_handle();
    let mut browser = TableServer::new(
        Box::new(browser_ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "human".into(),
        },
        Box::new(browser_clock.clone()),
    );
    for record in &records {
        browser_clock.set(UnixTime(record.time));
        browser.execute("browser-socket", record.command.clone());
    }
    assert_eq!(
        canonical_journal(&records),
        canonical_journal(browser.transcript())
    );
    assert_eq!(browser_journal.envelopes(), support::journal(dir).0);
    assert_eq!(
        browser.snapshot(),
        replayed.snapshot(),
        "two servers deal the same cards and offers"
    );
}

#[test]
fn the_shared_core_refuses_a_mid_hand_deposit_without_writes_and_double_debits_exactly_once() {
    let seed = (0..=u16::MAX)
        .find_map(|counter| {
            let mut seed = [0x44; 32];
            seed[..2].copy_from_slice(&counter.to_le_bytes());
            let (mut table, mut lightning) =
                book::configured(table_seed(&seed, DEVELOPMENT, GAME, 0));
            deal_native(&mut table, &mut lightning);
            (table.phase == NativePhase::Player && table.can_decide(Decision::Double).is_ok())
                .then_some(seed)
        })
        .unwrap_or_else(|| unreachable!("a hand that doubles"));
    let dir = state_dir("leyden-deposit-double");
    let server = seeded_server(&dir, &seed);
    let mut client = Client::connect(&server);
    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    assert!(opened["ok"].is_object(), "{opened}");
    step(&mut client, "select_chip", &json!({"value": STAKE}));
    step(&mut client, "place", &json!({"target": MAIN}));
    let dealt = step(&mut client, "commit", &json!({}));
    assert_deal(&dealt, false);
    let before_deposit = journal_available(&dir);
    let before_journal = std::fs::read(dir.join("journal.jsonl")).unwrap_or_default();
    let deposited = step(&mut client, "deposit", &json!({"amount": 1000}));
    assert_eq!(
        deposited["refused"]["rule"], "bets_closed",
        "the shared core rejects account movements while deciding"
    );
    assert_eq!(journal_available(&dir), before_deposit);
    assert_eq!(
        std::fs::read(dir.join("journal.jsonl")).unwrap_or_default(),
        before_journal
    );
    for offer in deposited["state"]["offers"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if offer["unavailable"].is_null() {
            assert!(
                offer["stake"].as_i64().unwrap_or_default() <= journal_available(&dir),
                "unfunded decision: {offer}"
            );
        }
    }
    let before = journal_available(&dir);
    let doubled = decide(&mut client, &deposited, "double", "double-after-deposit");
    assert_decision_debit(before, &doubled, &dir, STAKE, "double");
    assert_eq!(doubled["state"]["phase"], "open", "{doubled}");
    let (envelopes, journal) = support::journal(&dir);
    assert_eq!(
        envelopes
            .iter()
            .filter(|e| matches!(e.event, EconomicEvent::StakeAdded(_)))
            .count(),
        1
    );
    assert_eq!(
        envelopes
            .iter()
            .filter(|e| matches!(e.event, EconomicEvent::Settled(_)))
            .count(),
        1
    );
    assert!(
        journal.quarantine().is_empty(),
        "a reachable paid decision must replay cleanly"
    );
}

/// B1 at the module/seat seam: the shared MCP core currently prohibits this movement,
/// so exercise the real account operation and the module's movement hooks directly.
#[test]
fn a_module_rechecks_affordability_after_an_actual_mid_hand_deposit() {
    let (mut ledger, mut table, dealt) = direct_poor_hand();
    let wallet = ledger
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("a seat"))
        .wallet()
        .clone();
    let initial = dealt
        .iter()
        .find_map(|step| match step {
            Step::Offered { offers } => offers.iter().find(|offer| offer.action == "double"),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("a double offer, disabled by available balance"));
    assert!(initial.unavailable.is_some());
    assert_eq!(wallet.available().0, 0);
    let deposited = ledger
        .account(DEVELOPMENT, AccountOp::Deposit { amount: 1000 })
        .unwrap_or_else(|e| unreachable!("deposit: {e}"))
        .unwrap_or_else(|e| unreachable!("deposit refusal: {e:?}"));
    assert_eq!(deposited.available, 1000);
    table.credited(deposited.available);
    let moved = table.after_movement();
    let offered = moved
        .iter()
        .find_map(|event| match event {
            EventBody::Offered { offers, .. } => offers
                .iter()
                .find(|offer| offer.action == "double")
                .cloned(),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("an updated double offer"));
    assert!(offered.unavailable.is_none(), "{offered:?}");
    assert!(offered.stake.unwrap_or_default() <= wallet.available().0);
    let before = wallet.available().0;
    let doubled = table
        .decide(&offered)
        .unwrap_or_else(|e| unreachable!("double: {e:?}"));
    let additions: Vec<_> = doubled
        .iter()
        .filter_map(|step| match step {
            Step::StakeAdded { amount, .. } => Some(*amount),
            _ => None,
        })
        .collect();
    assert_eq!(additions, [STAKE]);
    let paid: i64 = doubled
        .iter()
        .filter_map(|step| match step {
            Step::Settled { paid_now, .. } => Some(*paid_now),
            _ => None,
        })
        .sum();
    assert_eq!(wallet.available().0, before - STAKE + paid);
    let envelopes = ledger.journal_handle().envelopes();
    let genesis = Genesis::recorded(&envelopes, Profile::Testnet, AtomicPerChip::CENTS)
        .unwrap_or_else(|| unreachable!("recorded genesis"));
    let replay = Journal::replay(genesis, &envelopes);
    assert!(
        replay.quarantine().is_empty(),
        "post-deposit decision replays cleanly"
    );
    assert_eq!(
        envelopes
            .iter()
            .filter(|e| matches!(e.event, EconomicEvent::StakeAdded(_)))
            .count(),
        1
    );
    assert_eq!(
        envelopes
            .iter()
            .filter(|e| matches!(e.event, EconomicEvent::Settled(_)))
            .count(),
        1
    );
}

fn direct_poor_hand() -> (LocalLedger, LeydenTable, Vec<Step>) {
    let seed = (0..=u16::MAX)
        .find_map(|counter| {
            let mut seed = [0x42; 32];
            seed[..2].copy_from_slice(&counter.to_le_bytes());
            // A seat used directly is unbound; TableServer normally binds its game name.
            let (mut table, mut lightning) =
                book::configured(table_seed(&seed, DEVELOPMENT, "", 0));
            deal_native(&mut table, &mut lightning);
            (table.phase == NativePhase::Player && table.can_decide(Decision::Double).is_ok())
                .then_some(seed)
        })
        .unwrap_or_else(|| unreachable!("a direct-seat hand that doubles"));
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let mut ledger = LocalLedger::development(clock.clone(), seed)
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    clock.advance(86_401);
    let account = ledger
        .account(DEVELOPMENT, AccountOp::Read)
        .unwrap_or_else(|e| unreachable!("account: {e}"))
        .unwrap_or_else(|e| unreachable!("account refusal: {e:?}"));
    ledger
        .account(
            DEVELOPMENT,
            AccountOp::Withdraw {
                amount: account.available - 2 * STAKE,
            },
        )
        .unwrap_or_else(|e| unreachable!("withdraw: {e}"))
        .unwrap_or_else(|e| unreachable!("withdraw refusal: {e:?}"));
    let seat = ledger
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("a local seat"));
    let mut table = LeydenTable::new(0);
    table.open(OpenContext {
        spendable: 2 * STAKE,
        backend: "local".into(),
        unit: ledger.currency(),
        seat: Some(seat),
    });
    table
        .command(&GameCommand::Place {
            target: MAIN.into(),
            chips: 1,
        })
        .unwrap_or_else(|e| unreachable!("place: {e:?}"));
    table
        .commit()
        .unwrap_or_else(|e| unreachable!("commit: {e:?}"));
    let dealt = table.play().unwrap_or_else(|e| unreachable!("play: {e:?}"));
    (ledger, table, dealt)
}

/// The browser package's recorded session (`web/src/games/lightning-blackjack/fixtures/session.json`)
/// as this server serves it: the parity script place, double, undo, deal, insure, split, hit, stand,
/// rebet, deal, stand on the journey seed. LJ-22: the fixture is regenerated from this script
/// (`LJ_RECORD_SESSION=<path>`), never edited by hand, and this test fails when the served session
/// drifts from it (wall-clock stamps aside).
fn record_session(name: &str) -> Value {
    let seed = journey_seed();
    let dir = state_dir(name);
    let server = seeded_server(&dir, &seed);
    let mut client = Client::connect(&server);
    let mut replies = Vec::new();
    let mut call = |client: &mut Client, tool: &str, wire: &str, arguments: Value| {
        let reply = step(client, wire, &arguments);
        assert!(reply.get("refused").is_none(), "{tool}: {reply}");
        // The table's description is recorded once, at the top, not in every reply's state.
        let mut state = reply["state"].clone();
        if let Some(fields) = state.as_object_mut() {
            fields.remove("table");
        }
        replies.push(json!({"tool": tool, "events": reply["events"], "state": state}));
        reply
    };
    let opened = call(&mut client, "open", "open_table", json!({"game": GAME}));
    call(
        &mut client,
        "select_chip",
        "select_chip",
        json!({"value": STAKE}),
    );
    call(&mut client, "place", "place", json!({"target": MAIN}));
    call(&mut client, "double", "double", json!({}));
    call(&mut client, "undo", "undo", json!({}));
    let quoted = client.call("quote", &json!({}));
    let mut last = call(
        &mut client,
        "commit",
        "commit",
        json!({"quote_id": quoted["ok"]["quote"]["quote_id"]}),
    );
    let mut request = 0;
    let mut decide_step = |last: &Value, action: &str| {
        let offer = available_offer(last, action)
            .unwrap_or_else(|| unreachable!("{action} offered: {last}"));
        request += 1;
        let mut arguments = json!({
            "action": action,
            "intent": last["state"]["intent"],
            "revision": last["state"]["offers_revision"],
            "request": format!("s{request}"),
        });
        if let Some(target) = offer["target"].as_str() {
            arguments["target"] = json!(target);
        }
        arguments
    };
    for action in ["insurance", "split", "hit", "stand"] {
        let arguments = decide_step(&last, action);
        last = call(&mut client, "decide", "decide", arguments);
    }
    assert_eq!(
        last["state"]["phase"], "open",
        "the first hand settled: {last}"
    );
    call(&mut client, "rebet", "rebet", json!({}));
    let quoted = client.call("quote", &json!({}));
    last = call(
        &mut client,
        "commit",
        "commit",
        json!({"quote_id": quoted["ok"]["quote"]["quote_id"]}),
    );
    let arguments = decide_step(&last, "stand");
    last = call(&mut client, "decide", "decide", arguments);
    assert_eq!(
        last["state"]["phase"], "open",
        "the second hand settled: {last}"
    );
    drop(client);
    drop(server);
    json!({
        "$comment": "A recorded session on the LJ-02 journey seed 53044c4c\u{2026} (house donation 1,000,000,000 and one daily close), MCP replies in order: the parity script place, double, undo, deal, insure, split, hit, stand, rebet, deal, stand. Captured from the real Table Server for the package's unit tests by tests/lightning_blackjack_mcp.rs (LJ_RECORD_SESSION); never edited by hand.",
        "table": opened["events"][0]["table"],
        "replies": replies,
    })
}

/// Wall-clock stamps differ between recordings; everything else is the served session.
fn without_clock(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(key, _)| !matches!(key.as_str(), "at" | "reveal_at" | "$comment"))
                .map(|(key, field)| (key.clone(), without_clock(field)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_clock).collect()),
        other => other.clone(),
    }
}

#[test]
fn the_packages_recorded_session_is_what_this_server_serves() {
    let recorded = record_session("leyden-session-fixture");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/lightning-blackjack/fixtures/session.json");
    if let Ok(path) = std::env::var("LJ_RECORD_SESSION") {
        std::fs::write(&path, format!("{recorded}"))
            .unwrap_or_else(|e| unreachable!("record {path}: {e}"));
        return;
    }
    let committed: Value = serde_json::from_slice(&std::fs::read(&fixture).unwrap_or_default())
        .unwrap_or_else(|e| unreachable!("{}: {e}", fixture.display()));
    assert_eq!(
        without_clock(&committed),
        without_clock(&recorded),
        "regenerate with LJ_RECORD_SESSION={}",
        fixture.display()
    );
}

/// LJ-22 (codex-e03e9533 B3, codex-c125f4ef B2): between hands, while the last hand's cards
/// still lie on the table, the module's `game_state` carries that hand's settled outcome
/// (`resting`: the snapshot's newest history entry without its spent offer, so no between-hands
/// state names an offer), so a reloaded page restores every badge from a Rust fact; a new deal
/// replaces it with the hand in play.
#[test]
fn between_hands_the_game_state_carries_the_last_outcome_while_its_cards_lie() {
    let session = record_session("leyden-session-resting");
    let replies = session["replies"]
        .as_array()
        .unwrap_or_else(|| unreachable!("{session}"));
    let spent = |outcome: &Value| {
        let mut outcome = outcome.clone();
        assert!(
            outcome["offer"].is_array(),
            "the outcome names its offer: {outcome}"
        );
        outcome.as_object_mut().map(|fields| fields.remove("offer"));
        outcome
    };
    let outcome_of = |reply: &Value| {
        events(reply, "outcome_determined").first().map_or_else(
            || unreachable!("an outcome: {reply}"),
            |event| spent(&event["outcome"]),
        )
    };
    for reply in &replies[..5] {
        assert!(
            reply["state"]["game"]["resting"].is_null(),
            "no hand yet: {reply}"
        );
    }
    let first = outcome_of(&replies[9]);
    for reply in &replies[9..11] {
        let state = &reply["state"];
        assert!(
            state["cards"].is_object(),
            "the first hand's cards lie: {reply}"
        );
        assert_eq!(
            state["game"]["resting"], first,
            "{} rests: {reply}",
            reply["tool"]
        );
        assert_eq!(state["game"]["resting"], spent(&state["history"][0]));
    }
    assert!(
        replies[11]["state"]["game"]["resting"].is_null(),
        "a new deal's hand replaces it: {}",
        replies[11]
    );
    let second = outcome_of(&replies[12]);
    assert_eq!(replies[12]["state"]["game"]["resting"], second);
    assert_eq!(spent(&replies[12]["state"]["history"][0]), second);
}
