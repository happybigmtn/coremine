//! LJ-09, the Playback Rates at the Table Server's seam (spec "Timing"; grill log Q104, Q139,
//! Q156, Q167): rates change nothing but time.
//!
//! 1. A property over random books and decisions: the same seed played at Normal in one session
//!    and at Turbo in another gives identical replies once the clock (`at`, `reveal_at`, the
//!    session's `rounds_per_hour`) and the rate itself (`rate`, `rate_changed` and the event
//!    numbers it shifts) are set aside: the same quotes, outcomes,
//!    settlements, credits and carries, hand after hand (a carry earned in one hand redeems in
//!    the next), and the same account at the end.
//! 2. The table has Normal and Turbo and nothing else: `set_rate(turbo)` sets, `set_rate(ultra)`
//!    is refused for the economy's reason.
mod lightning_blackjack_support;

use craps_terminal::economy::run_pricing::UnavailableReason;
use edge_table_server::protocol::Rate;
use edge_table_server::server::{Command, TableServer};
use lightning_blackjack_support::{deal, decide, events, ok, pair, reply, MAIN};
use rand::{rngs::StdRng, Rng as _, SeedableRng as _};
use serde_json::Value;

/// A reply without the clock and the rate: all a Playback Rate may change.
fn timeless(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(key, _)| {
                    !matches!(
                        key.as_str(),
                        "at" | "reveal_at" | "rate" | "seq" | "rounds_per_hour"
                    )
                })
                .map(|(key, field)| (key.clone(), timeless(field)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .filter(|item| item["kind"] != "rate_changed")
                .map(timeless)
                .collect(),
        ),
        other => other.clone(),
    }
}

/// One session's replies over `hands` hands of seed `seed`'s random plan, at `rate`.
fn session(seed: u64, rate: Rate, hands: usize) -> Vec<(String, Value)> {
    let mut table_seed = [0x09; 32];
    table_seed[..8].copy_from_slice(&seed.to_le_bytes());
    let mut pair = pair(table_seed);
    let server = &mut pair.human;
    let mut replies = Vec::new();
    let set = ok(server, Command::SetRate { rate });
    assert_eq!(set["state"]["rate"], rate.name());
    // The plan's draws depend only on what the table offers, so both rates draw alike as long
    // as the table behaves alike.
    let mut plan = StdRng::seed_from_u64(seed);
    let log = |label: &str, value: Value, replies: &mut Vec<(String, Value)>| {
        replies.push((label.to_owned(), timeless(&value)));
        value
    };
    for hand in 0..hands {
        log("clear", reply(server, Command::Clear), &mut replies);
        let chip = [100, 200, 500][plan.random_range(0..3)];
        log(
            "chip",
            reply(server, Command::SelectChip { value: chip }),
            &mut replies,
        );
        let chips = plan.random_range(1..=3);
        log(
            "place",
            reply(
                server,
                Command::Place {
                    target: MAIN.into(),
                    chips,
                },
            ),
            &mut replies,
        );
        log("quote", reply(server, Command::Quote), &mut replies);
        let mut last = log("deal", deal(server), &mut replies);
        for step in 0.. {
            if last["state"]["phase"] != "deciding" {
                break;
            }
            assert!(step < 12, "a bounded hand");
            let actions: Vec<String> = server
                .snapshot()
                .offers
                .iter()
                .filter(|o| o.unavailable.is_none())
                .map(|o| o.action.clone())
                .collect();
            let action = actions[plan.random_range(0..actions.len())].clone();
            last = log(
                &action,
                decide(server, &action, &format!("lj09-{seed}-{hand}-{step}")),
                &mut replies,
            );
        }
    }
    log("account", reply(server, Command::Account), &mut replies);
    replies
}

/// The first path where `normal` and `turbo` differ, with both values there.
fn where_different(normal: &Value, turbo: &Value, path: &str) -> String {
    match (normal, turbo) {
        (Value::Object(left), Value::Object(right)) => left
            .keys()
            .chain(right.keys())
            .find(|key| left.get(*key) != right.get(*key))
            .map_or_else(
                || path.to_owned(),
                |key| {
                    let missing = Value::Null;
                    where_different(
                        left.get(key).unwrap_or(&missing),
                        right.get(key).unwrap_or(&missing),
                        &format!("{path}.{key}"),
                    )
                },
            ),
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => left
            .iter()
            .zip(right)
            .enumerate()
            .find(|(_, (one, other))| one != other)
            .map_or_else(
                || path.to_owned(),
                |(index, (one, other))| where_different(one, other, &format!("{path}[{index}]")),
            ),
        _ => format!("{path}: {normal} != {turbo}"),
    }
}

fn first_different(normal: &[(String, Value)], turbo: &[(String, Value)]) -> Option<usize> {
    normal.iter().zip(turbo).position(|(a, b)| a != b)
}

#[test]
fn rates_change_nothing_but_time_over_random_books_and_decisions() {
    let mut settled = 0;
    let mut carried = 0;
    for seed in 0..40 {
        let normal = session(seed, Rate::Normal, 4);
        let turbo = session(seed, Rate::Turbo, 4);
        assert_eq!(normal.len(), turbo.len(), "seed {seed}: the same steps");
        let different = first_different(&normal, &turbo);
        assert!(
            different.is_none(),
            "seed {seed}, step {} ({}): Normal and Turbo differ at {}",
            different.unwrap_or_default(),
            normal[different.unwrap_or_default()].0,
            where_different(
                &normal[different.unwrap_or_default()].1,
                &turbo[different.unwrap_or_default()].1,
                ""
            )
        );
        settled += normal
            .iter()
            .map(|(_, r)| events(r, "settled").len())
            .sum::<usize>();
        carried += normal
            .iter()
            .filter(|(_, r)| {
                r["events"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|e| e["kind"] == "game_state" && e["state"]["consumed"].is_object())
            })
            .count();
    }
    // The property covered settlements and redeemed carries, not only refusals.
    assert!(settled >= 100, "{settled} settlements");
    assert!(carried >= 5, "{carried} hands redeemed a carry");
}

#[test]
fn the_table_has_normal_and_turbo_and_refuses_ultra_for_the_economys_reason() {
    let mut pair = pair([0x19; 32]);
    let server: &mut TableServer = &mut pair.human;
    let turbo = ok(server, Command::SetRate { rate: Rate::Turbo });
    assert_eq!(turbo["ok"]["rate"], "turbo");
    assert_eq!(events(&turbo, "rate_changed")[0]["rate"], "turbo");
    let ultra = reply(server, Command::SetRate { rate: Rate::Ultra });
    assert_eq!(ultra["refused"]["rule"], "rate_unavailable", "{ultra}");
    // The shared core prefixes "Ultra needs Runs" to the economy's reason after its "Runs
    // unavailable" (seam request S3 R4 would serve it whole): the economy's words either way.
    let reason = UnavailableReason::DecisionOrContract.message();
    let why = reason.strip_prefix("Runs unavailable").unwrap_or(reason);
    assert!(
        ultra["refused"]["reason"]
            .as_str()
            .is_some_and(|said| said == reason || said == format!("Ultra needs Runs{why}")),
        "{ultra}"
    );
    assert_eq!(
        ultra["state"]["rate"], "turbo",
        "the refusal changes nothing"
    );
}

/// LJ-36: the deciding snapshot's game state carries the rate the hand was committed at, so a
/// page that reloads mid-hand plans the rest of it at that rate. `Snapshot.rate` is the next
/// hand's and may already differ; the game state never follows it.
#[test]
fn a_hands_game_state_carries_the_rate_it_was_committed_at() {
    for (rate, name) in [(Rate::Normal, "normal"), (Rate::Turbo, "turbo")] {
        let mut pair = pair([0x36; 32]);
        let server: &mut TableServer = &mut pair.human;
        ok(server, Command::SetRate { rate });
        ok(
            server,
            Command::Place {
                target: MAIN.into(),
                chips: 1,
            },
        );
        let dealt = deal(server);
        assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
        assert_eq!(
            dealt["state"]["game"]["rate"], name,
            "the deal's game state"
        );
        // The early charge publications carry only the offer; every hand state names the rate.
        let hands: Vec<&Value> = events(&dealt, "game_state")
            .into_iter()
            .filter(|event| event["state"]["hands"].is_array())
            .collect();
        assert!(!hands.is_empty());
        for event in hands {
            assert_eq!(event["state"]["rate"], name, "every hand state: {event}");
        }
        // A rate chosen mid-hand is the next hand's: the snapshot says so, the hand keeps its own.
        let other = if rate == Rate::Turbo {
            Rate::Normal
        } else {
            Rate::Turbo
        };
        let set = ok(server, Command::SetRate { rate: other });
        assert_eq!(set["state"]["rate"], other.name());
        assert_eq!(
            set["state"]["game"]["rate"], name,
            "the committed rate survives set_rate"
        );
        assert_eq!(
            server.snapshot().game.clone().unwrap_or_default()["rate"],
            name
        );
    }
}

/// Between hands there is no committed hand, so no committed rate.
#[test]
fn between_hands_the_game_state_names_no_committed_rate() {
    let mut pair = pair([0x37; 32]);
    let server: &mut TableServer = &mut pair.human;
    ok(server, Command::SetRate { rate: Rate::Turbo });
    assert!(server
        .snapshot()
        .game
        .clone()
        .unwrap_or_default()
        .get("rate")
        .is_none());
}
