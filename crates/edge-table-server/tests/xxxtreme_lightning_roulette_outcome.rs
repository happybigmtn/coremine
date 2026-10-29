//! The public outcome of a spin (ADR 0001): for 200 spins drawn by the local ledger, the
//! module's outcome folded back to a `Round` equals the ledger's `NativeRound::Xxxtreme`, the
//! per-target returns sum to the ledger's settled gross, and `struck` and `hit` agree with the
//! strikes, forks and restrikes. Another game's round is refused.
use craps_terminal::{
    american_roulette::rules as american,
    economy::{
        clock::{ScriptedClock, UnixTime},
        run_draw::NativeRound,
    },
    xxxtreme_lightning_roulette::rules::{Chain, DoubleStrike, Lightning, Round},
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend, Lifecycle,
    },
    game::{GameCommand, GameRegistry, OpenContext},
    protocol::Unit,
};
use serde_json::Value;
use std::collections::BTreeSet;

const GAME: &str = "xxxtreme-lightning-roulette";

fn number(value: &Value) -> u8 {
    value
        .as_str()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| unreachable!("a pocket label: {value}"))
}

fn multiple(value: &Value) -> u16 {
    value
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
        .unwrap_or_else(|| unreachable!("a multiple: {value}"))
}

fn list(value: &Value) -> &Vec<Value> {
    value
        .as_array()
        .unwrap_or_else(|| unreachable!("a list: {value}"))
}

/// The public outcome back to the rule crate's round: every struck number in timeline order
/// with its final value, the forks as chains and the restrikes as doubles.
fn unfold(outcome: &Value) -> Round {
    Round {
        number: number(&outcome["pocket"]),
        lightning: list(&outcome["struck"])
            .iter()
            .map(|s| Lightning {
                number: number(&s["pocket"]),
                multiplier: multiple(&s["value"]),
            })
            .collect(),
        chains: list(&outcome["forks"])
            .iter()
            .map(|f| Chain {
                from: number(&f["from"]),
                to: number(&f["to"]),
            })
            .collect(),
        doubles: list(&outcome["restrikes"])
            .iter()
            .map(|r| DoubleStrike {
                number: number(&r["pocket"]),
                first: multiple(&r["first"]),
                second: multiple(&r["second"]),
            })
            .collect(),
    }
}

/// `struck` and `hit` say what the three lists say.
fn assert_consistent(outcome: &Value) {
    let strikes = list(&outcome["strikes"]);
    let forks = list(&outcome["forks"]);
    let restrikes = list(&outcome["restrikes"]);
    let struck = list(&outcome["struck"]);
    assert_eq!(struck.len(), strikes.len() + forks.len(), "{outcome}");
    for (index, strike) in strikes.iter().enumerate() {
        let entry = &struck[index];
        assert_eq!(entry["pocket"], strike["pocket"], "{outcome}");
        if let Some(restrike) = restrikes.iter().find(|r| r["pocket"] == strike["pocket"]) {
            assert_eq!(restrike["first"], strike["value"], "{outcome}");
            assert_eq!(
                multiple(&restrike["value"]),
                multiple(&restrike["first"]) + multiple(&restrike["second"])
            );
            assert_eq!(entry["value"], restrike["value"], "{outcome}");
            assert_eq!(entry["tier"], "restrike", "{outcome}");
        } else {
            assert_eq!(entry["value"], strike["value"], "{outcome}");
            assert_eq!(entry["tier"], "strike", "{outcome}");
        }
    }
    for (index, fork) in forks.iter().enumerate() {
        let entry = &struck[strikes.len() + index];
        assert_eq!(entry["pocket"], fork["to"], "{outcome}");
        assert_eq!(entry["value"], fork["value"], "{outcome}");
        assert_eq!(entry["tier"], "fork", "{outcome}");
        assert!(
            struck[..strikes.len() + index]
                .iter()
                .any(|s| s["pocket"] == fork["from"]),
            "a fork comes from a number already struck: {outcome}"
        );
    }
    let pockets: BTreeSet<String> = struck.iter().map(|s| s["pocket"].to_string()).collect();
    assert_eq!(pockets.len(), struck.len(), "each number once: {outcome}");
    match struck.iter().find(|s| s["pocket"] == outcome["pocket"]) {
        Some(entry) => {
            assert_eq!(outcome["hit"]["value"], entry["value"], "{outcome}");
            assert_eq!(outcome["hit"]["tier"], entry["tier"], "{outcome}");
        }
        None => assert!(outcome["hit"].is_null(), "{outcome}"),
    }
    // The wire's words are the table's.
    let text = outcome.to_string();
    for word in ["lightning", "chains", "doubles"] {
        assert!(!text.contains(word), "{word} in {outcome}");
    }
}

fn unit() -> Unit {
    Unit {
        symbol: "USD".into(),
        atomic_per_unit: 100,
    }
}

#[test]
fn two_hundred_ledger_spins_fold_back_to_the_ledgers_rounds_and_return_its_gross() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let mut ledger = LocalLedger::development(clock.clone(), [11; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let registry = GameRegistry::standard();
    let mut table = registry
        .open(GAME)
        .unwrap_or_else(|e| unreachable!("open: {e:?}"));
    table.open(OpenContext {
        spendable: 1_000_000,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    });

    // Every third straight up (so struck hits come up), an even chance, a split, a dozen
    // and the first four.
    let mut targets: Vec<String> = (0..=36)
        .step_by(3)
        .map(|n| format!("straight-{n}"))
        .collect();
    targets.extend(["red", "split-17-20", "dozen-2", "first-four"].map(str::to_owned));

    let (mut hits, mut forks, mut restrikes) = (0, 0, 0);
    for spin in 0..200 {
        // A spin a minute: the ledger's hourly table limit (A2) never binds.
        clock.advance(60);
        for target in &targets {
            table
                .command(&GameCommand::Place {
                    target: target.clone(),
                    chips: 1,
                })
                .unwrap_or_else(|e| unreachable!("place {target}: {e:?}"));
        }
        let request = table
            .quote_request()
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        table.commit().unwrap_or_else(|e| unreachable!("{e:?}"));
        let intent = ledger
            .admit(DEVELOPMENT, &request)
            .unwrap_or_else(|e| unreachable!("admit: {e}"));
        let lifecycle = ledger.lifecycle(intent);
        let native = lifecycle
            .iter()
            .find_map(|step| match step {
                Lifecycle::OutcomeDetermined(native) => Some(native.clone()),
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("spin {spin}: {lifecycle:?}"));
        let gross = lifecycle
            .iter()
            .find_map(|step| match step {
                Lifecycle::Settled { gross, .. } => Some(*gross),
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("spin {spin} settled"));
        let NativeRound::Xxxtreme(drawn) = &native else {
            unreachable!("spin {spin}: another game's round");
        };

        let (outcome, returns) = table
            .outcome(&native)
            .unwrap_or_else(|e| unreachable!("outcome: {e:?}"));
        assert_eq!(&unfold(&outcome), drawn, "spin {spin}: {outcome}");
        assert_consistent(&outcome);
        assert_eq!(returns.values().sum::<i64>(), gross, "spin {spin}");
        assert_eq!(returns.len(), targets.len());

        hits += usize::from(!outcome["hit"].is_null());
        forks += usize::from(!list(&outcome["forks"]).is_empty());
        restrikes += usize::from(!list(&outcome["restrikes"]).is_empty());
        if let Some(Lifecycle::Credited { available }) = lifecycle.last() {
            table.credited(*available);
        }
    }
    assert!(
        hits > 0 && forks > 0 && restrikes > 0,
        "the sample covers every branch: {hits} hits, {forks} forks, {restrikes} restrikes"
    );
}

#[test]
fn a_worked_round_folds_into_adr_0001s_example() {
    // ADR 0001's example: 7 struck 100× then restruck +500×, 29 struck 50×, 22 forked from 7.
    let round = Round {
        number: 17,
        lightning: vec![
            Lightning {
                number: 7,
                multiplier: 600,
            },
            Lightning {
                number: 29,
                multiplier: 50,
            },
            Lightning {
                number: 22,
                multiplier: 100,
            },
        ],
        chains: vec![Chain { from: 7, to: 22 }],
        doubles: vec![DoubleStrike {
            number: 7,
            first: 100,
            second: 500,
        }],
    };
    let mut table = GameRegistry::standard()
        .open(GAME)
        .unwrap_or_else(|e| unreachable!("open: {e:?}"));
    table.open(OpenContext {
        spendable: 1_000_000,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    });
    for target in ["straight-7", "straight-17", "red"] {
        table
            .command(&GameCommand::Place {
                target: target.into(),
                chips: 1,
            })
            .unwrap_or_else(|e| unreachable!("{e:?}"));
    }
    table.commit().unwrap_or_else(|e| unreachable!("{e:?}"));
    let (outcome, returns) = table
        .outcome(&NativeRound::Xxxtreme(round))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    let expected: Value = serde_json::from_str(
        r#"{
          "pocket": "17",
          "strikes":   [{"pocket": "7", "value": 100}, {"pocket": "29", "value": 50}],
          "forks":     [{"from": "7", "to": "22", "value": 100}],
          "restrikes": [{"pocket": "7", "first": 100, "second": 500, "value": 600}],
          "struck":    [{"pocket": "7", "value": 600, "tier": "restrike"},
                        {"pocket": "29", "value": 50, "tier": "strike"},
                        {"pocket": "22", "value": 100, "tier": "fork"}],
          "hit": null
        }"#,
    )
    .unwrap_or_default();
    assert_eq!(outcome, expected);
    // 17 is black and unstruck: a straight up on it returns 20×, red nothing, 7 nothing.
    assert_eq!(returns["straight-17"], 200);
    assert_eq!(returns["straight-7"], 0);
    assert_eq!(returns["red"], 0);
}

#[test]
fn a_struck_pocket_is_the_hit_at_its_final_value() {
    let round = Round {
        number: 7,
        lightning: vec![Lightning {
            number: 7,
            multiplier: 600,
        }],
        chains: vec![],
        doubles: vec![DoubleStrike {
            number: 7,
            first: 100,
            second: 500,
        }],
    };
    let mut table = GameRegistry::standard()
        .open(GAME)
        .unwrap_or_else(|e| unreachable!("open: {e:?}"));
    table.open(OpenContext {
        spendable: 1_000_000,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    });
    table
        .command(&GameCommand::Place {
            target: "straight-7".into(),
            chips: 1,
        })
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    table.commit().unwrap_or_else(|e| unreachable!("{e:?}"));
    let (outcome, returns) = table
        .outcome(&NativeRound::Xxxtreme(round))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(
        outcome["hit"],
        serde_json::json!({"value": 600, "tier": "restrike"})
    );
    assert_eq!(returns["straight-7"], 6_000, "0.10 × 600");
}

#[test]
fn another_games_round_is_refused_foreign_outcome() {
    let mut table = GameRegistry::standard()
        .open(GAME)
        .unwrap_or_else(|e| unreachable!("open: {e:?}"));
    table.open(OpenContext {
        spendable: 1_000_000,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    });
    table
        .command(&GameCommand::Place {
            target: "red".into(),
            chips: 1,
        })
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    table.commit().unwrap_or_else(|e| unreachable!("{e:?}"));
    let foreign = NativeRound::American(american::Round {
        number: american::Pocket::Number(17),
    });
    let refused = table
        .outcome(&foreign)
        .err()
        .unwrap_or_else(|| unreachable!("another game's round is refused"));
    assert_eq!(refused.rule, "foreign_outcome");
}
