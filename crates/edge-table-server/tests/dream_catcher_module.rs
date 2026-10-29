//! DC-01, the Lantern Wheel's module at the game seam (ADR DC-0001, DC-0002): the module
//! against a bare `rules::Table` over the same scripted edits (F3), a constructed capped
//! chain (Q128), the outcome's panes, the roster artifact's wheel, `release` after a refused
//! admission (F18), the refusals the shared grammar has no use for here, and the slot never
//! drawing for itself (Q24). Expected values are worked from the rules' published numbers
//! (odds 1–40, the 20,000 to 1 cap, the pane counts), not from the module's code.
use craps_terminal::{
    dream_catcher::{
        rules::{Bet, Round, Sector, Table},
        wheel::SECTORS,
    },
    economy::{
        clock::{ScriptedClock, UnixTime},
        run_draw::NativeRound,
    },
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{GameCommand, GameModule, GameRegistry, OpenContext},
    games::dream_catcher::{roster, LanternWheel},
    protocol::{EventBody, Refusal, Unit},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

fn unit() -> Unit {
    Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit: 100,
    }
}

fn opened(balance: i64) -> LanternWheel {
    let mut module = LanternWheel::new();
    module.open(OpenContext {
        spendable: balance,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    });
    module
}

fn place(module: &mut LanternWheel, target: &str, chips: u32) -> Result<(), Refusal> {
    module
        .command(&GameCommand::Place {
            target: target.into(),
            chips,
        })
        .map(|_| ())
}

fn x(m: u8) -> Sector {
    Sector::Multiplier(m)
}

fn n(bet: Bet) -> Sector {
    Sector::Number(bet)
}

/// Commits `book` (target, chips of 0.10) and reads `spins` as the drawn round.
fn round_of(book: &[(&str, u32)], spins: Vec<Sector>) -> (Value, BTreeMap<String, i64>) {
    let mut module = opened(100_000);
    for (target, chips) in book {
        place(&mut module, target, *chips).unwrap_or_else(|r| unreachable!("{r:?}"));
    }
    module.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
    module
        .outcome(&NativeRound::Dream(Round { spins }))
        .unwrap_or_else(|r| unreachable!("{r:?}"))
}

#[test]
fn a_capped_chain_returns_the_rule_crates_capped_gross_and_says_capped() {
    let spins = vec![x(7), x(7), x(7), x(7), x(7), n(Bet::Forty)];
    let (outcome, returns) = round_of(&[("forty", 1), ("one", 1)], spins.clone());
    // 7^5 × 40 = 672,280 to 1 is capped at 20,000 to 1: 0.10 returns 2,000.10.
    assert_eq!(returns["forty"], 200_010);
    assert_eq!(returns["forty"], Round { spins }.gross(Bet::Forty, 10));
    assert_eq!(returns["one"], 0);
    assert_eq!(outcome["capped"], true);
    assert_eq!(outcome["boost"], 16_807);
    assert_eq!(outcome["winner"], "forty");
    let boosts = outcome["boosts"].as_array().cloned().unwrap_or_default();
    assert_eq!(boosts.len(), 5);
    assert_eq!(
        boosts[0],
        json!({"after": 0, "odds": {"one": 7, "two": 14, "five": 35, "ten": 70, "twenty": 140, "forty": 280}})
    );
    assert_eq!(
        boosts[4]["odds"],
        json!({"one": 16_807, "two": 20_000, "five": 20_000, "ten": 20_000, "twenty": 20_000, "forty": 20_000})
    );
    let running: Vec<Value> = outcome["spins"]
        .as_array()
        .map(|s| s.iter().map(|s| s["boost"].clone()).collect())
        .unwrap_or_default();
    assert_eq!(
        running,
        json!([7, 49, 343, 2_401, 16_807, 16_807])
            .as_array()
            .cloned()
            .unwrap_or_default()
    );
}

#[test]
fn a_plain_win_pays_its_odds_and_is_not_capped() {
    let (outcome, returns) = round_of(&[("five", 2), ("two", 1)], vec![n(Bet::Five)]);
    assert_eq!(returns["five"], 120, "0.20 at 5 to 1 returns 1.20");
    assert_eq!(returns["two"], 0);
    assert_eq!(outcome["capped"], false);
    assert_eq!(outcome["boost"], 1);
    assert_eq!(outcome["boosts"], json!([]));
    let (_, returns) = round_of(&[("two", 1)], vec![x(2), x(7), n(Bet::Two)]);
    assert_eq!(returns["two"], 290, "0.10 at 2 × 14 = 28 to 1 returns 2.90");
}

#[test]
fn every_stop_lands_on_a_pane_of_its_own_sector_in_the_published_wheel() {
    let wheel = roster::artifact().wheel;
    let sectors = [
        n(Bet::One),
        n(Bet::Two),
        n(Bet::Five),
        n(Bet::Ten),
        n(Bet::Twenty),
        n(Bet::Forty),
    ];
    for (i, last) in sectors.into_iter().enumerate() {
        for chain in [vec![], vec![x(2)], vec![x(7), x(2), x(7)]] {
            let mut spins = chain.clone();
            spins.push(last);
            for rounds in 0..=i {
                let mut module = opened(100_000);
                // A different round key each time: the module counts its rounds.
                let mut outcome = Value::Null;
                for _ in 0..=rounds {
                    place(&mut module, "one", 1).unwrap_or_else(|r| unreachable!("{r:?}"));
                    module.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
                    outcome = module
                        .outcome(&NativeRound::Dream(Round {
                            spins: spins.clone(),
                        }))
                        .unwrap_or_else(|r| unreachable!("{r:?}"))
                        .0;
                }
                for stop in outcome["spins"].as_array().cloned().unwrap_or_default() {
                    let pane = usize::try_from(stop["pane"].as_u64().unwrap_or(99)).unwrap_or(99);
                    assert_eq!(
                        Some(&stop["sector"]),
                        wheel.get(pane).map(|s| json!(s)).as_ref()
                    );
                    let rest = stop["rest"].as_f64().unwrap_or(-1.0);
                    assert!(
                        (0.1..=0.9).contains(&rest),
                        "rest {rest} in the pane's middle 80%"
                    );
                }
            }
        }
    }
}

#[test]
fn the_roster_publishes_six_numbers_the_all_bundle_and_the_wheel_in_sectors_order() {
    let artifact = roster::artifact();
    let ids: Vec<&str> = artifact.targets.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["one", "two", "five", "ten", "twenty", "forty"]);
    let payouts: Vec<u16> = artifact.targets.iter().map(|t| t.payout).collect();
    assert_eq!(payouts, [1, 2, 5, 10, 20, 40]);
    assert_eq!(artifact.bundles["all"], ids);
    assert_eq!(artifact.wheel.len(), 54);
    let count = |label: &str| artifact.wheel.iter().filter(|s| *s == label).count();
    let counts: Vec<usize> = ["one", "two", "five", "ten", "twenty", "forty", "x2", "x7"]
        .into_iter()
        .map(count)
        .collect();
    assert_eq!(counts, [23, 15, 7, 4, 2, 1, 1, 1]);
    let sectors: Vec<String> = SECTORS.into_iter().map(roster::sector_label).collect();
    assert_eq!(artifact.wheel, sectors, "the wheel is wheel::SECTORS");
    assert_eq!(artifact.wheel[0], "x2");
    assert_eq!(artifact.wheel[27], "x7");

    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("artifacts/dream-catcher-roster.json");
    if std::env::var_os("DC_ROSTER_BLESS").is_some() {
        std::fs::write(&file, roster::artifact_json().unwrap_or_default())
            .unwrap_or_else(|e| unreachable!("{e}"));
    }
    assert_eq!(
        std::fs::read_to_string(file).unwrap_or_default(),
        roster::artifact_json().unwrap_or_default(),
        "the checked-in artifact is the generated one"
    );
}

/// One scripted edit, applied to the module through the shared grammar and to a bare rule
/// table through its own methods.
#[derive(Clone, Copy, Debug)]
enum Step {
    Chip(i64),
    Place(Bet, u32),
    All(u32),
    Undo,
    Clear,
    Double,
    Rebet,
    Settle(Bet),
}

fn id(bet: Bet) -> String {
    roster::target_id(bet)
}

/// The scripted edits: every refusal the rule table has before a book exists, limits,
/// clamps, ALL SIX, undo across a clear, settlement and rebet.
const SCRIPT: [Step; 31] = {
    use Step::{All, Chip, Clear, Double, Place, Rebet, Settle, Undo};
    [
        Undo,
        Double,
        Rebet,
        Chip(10),
        Place(Bet::One, 1),
        Place(Bet::Forty, 3),
        All(1),
        Undo,
        Double,
        Double,
        Chip(50_000),
        Place(Bet::Forty, 1),
        Place(Bet::Two, 3),
        Chip(10),
        Clear,
        Undo,
        Undo,
        Place(Bet::Five, 2),
        All(2),
        Settle(Bet::Five),
        Rebet,
        Rebet,
        Clear,
        Rebet,
        Chip(100),
        Place(Bet::Ten, 1),
        Settle(Bet::One),
        Undo,
        Chip(10_000),
        All(2),
        All(1),
    ]
};

#[test]
fn the_module_and_a_bare_rule_table_agree_on_book_balance_and_refusal_text_at_every_step() {
    use Step::{All, Chip, Clear, Double, Place, Rebet, Settle, Undo};
    let script = SCRIPT;
    let start = 100_000;
    let mut module = opened(start);
    let mut bare = Table::new(0);
    bare.balance = start;
    let mut chip = 10;
    // The module's book and balance as its own `book_changed` events show them.
    let mut seen: (BTreeMap<String, i64>, i64) = (BTreeMap::new(), start);
    for (at, step) in script.into_iter().enumerate() {
        let edit = |result: Result<edge_table_server::game::Edit, Refusal>,
                    seen: &mut (BTreeMap<String, i64>, i64)| {
            result.map(|edit| {
                for event in edit.events {
                    if let EventBody::BookChanged { book, balance, .. } = event {
                        *seen = (book, balance);
                    }
                }
            })
        };
        let (theirs, ours): (Result<(), String>, Result<(), Refusal>) = match step {
            Chip(value) => {
                chip = value;
                let ours = module.command(&GameCommand::SelectChip { value });
                (Ok(()), edit(ours, &mut seen))
            }
            Place(bet, chips) => {
                let ours = module.command(&GameCommand::Place {
                    target: id(bet),
                    chips,
                });
                (
                    bare.place(bet, chip * i64::from(chips)),
                    edit(ours, &mut seen),
                )
            }
            All(chips) => {
                let ours = module.command(&GameCommand::Place {
                    target: "all".into(),
                    chips,
                });
                (bare.all(chip * i64::from(chips)), edit(ours, &mut seen))
            }
            Undo => (
                bare.undo(),
                edit(module.command(&GameCommand::Undo), &mut seen),
            ),
            Clear => (
                bare.clear(),
                edit(module.command(&GameCommand::Clear), &mut seen),
            ),
            Double => (
                bare.double(),
                edit(module.command(&GameCommand::Double), &mut seen),
            ),
            Rebet => (
                bare.rebet(),
                edit(module.command(&GameCommand::Rebet), &mut seen),
            ),
            Settle(winner) => {
                let round = Round {
                    spins: vec![n(winner)],
                };
                let theirs = bare.commit().and_then(|()| bare.settle(round.clone()));
                let ours = module
                    .commit()
                    .and_then(|_| module.outcome(&NativeRound::Dream(round)).map(|_| ()));
                // The ledger credits what the rule table's settlement leaves.
                module.credited(bare.balance);
                seen = (BTreeMap::new(), bare.balance);
                (theirs, ours)
            }
        };
        assert_eq!(
            theirs.as_ref().err(),
            ours.as_ref().err().map(|r| &r.reason),
            "step {at} {step:?}: refusal text"
        );
        let book: BTreeMap<String, i64> = bare.stakes.iter().map(|(b, s)| (id(*b), *s)).collect();
        assert_eq!(
            seen,
            (book, bare.balance),
            "step {at} {step:?}: book and balance"
        );
    }
}

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [0x2a; 32])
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
    server.execute(
        "t",
        Command::OpenTable {
            game: "dream-catcher".into(),
        },
    );
    server
}

#[test]
fn remove_and_place_neighbours_are_refused_not_at_this_table_and_change_nothing() {
    let mut server = server();
    server.execute(
        "t",
        Command::Place {
            target: "two".into(),
            chips: 1,
        },
    );
    let before = server.snapshot().clone();
    for command in [
        Command::Remove {
            target: "two".into(),
        },
        Command::PlaceNeighbours {
            centre: "two".into(),
            count: 2,
        },
    ] {
        let reply = server.execute("t", command).to_json();
        assert_eq!(reply["refused"]["rule"], "not_at_this_table", "{reply}");
        assert_eq!(
            reply["refused"]["reason"],
            "This table takes chips back with undo"
        );
        assert_eq!(
            reply["events"].as_array().map(Vec::len),
            Some(1),
            "only the refusal"
        );
        assert_eq!(reply["state"]["book"], json!({"two": 10}));
        assert_eq!(reply["state"]["balance"], before.balance);
    }
    server.execute("t", Command::Clear);
    let empty = server
        .execute("t", Command::Commit { quote_id: None })
        .to_json();
    assert_eq!(empty["refused"]["rule"], "empty_book", "{empty}");
    assert_eq!(empty["refused"]["reason"], "Place a bet first");
}

#[test]
fn a_refused_admission_releases_the_rule_table_with_its_book() {
    let mut server = server();
    server.execute(
        "t",
        Command::Place {
            target: "all".into(),
            chips: 1,
        },
    );
    let refused = server
        .execute("t", Command::Commit { quote_id: None })
        .to_json();
    assert_eq!(refused["refused"]["rule"], "A1", "{refused}");
    assert_eq!(refused["state"]["phase"], "open");
    let book = json!({"one": 10, "two": 10, "five": 10, "ten": 10, "twenty": 10, "forty": 10});
    assert_eq!(refused["state"]["book"], book);
    // Unlocked: the rule table takes the next edit.
    let placed = server
        .execute(
            "t",
            Command::Place {
                target: "one".into(),
                chips: 1,
            },
        )
        .to_json();
    assert!(placed["ok"].is_object(), "{placed}");
    assert_eq!(placed["state"]["book"]["one"], 20);
    let target = server
        .execute(
            "t",
            Command::QuoteTarget {
                target: "all".into(),
            },
        )
        .to_json();
    assert_eq!(
        target["ok"]["target"]["payout"], 0,
        "ALL SIX is a bundle: {target}"
    );
    assert_eq!(target["ok"]["target"]["name"], "ALL SIX");
}

#[test]
fn the_slot_never_draws_for_itself() {
    let slot = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/games/dream_catcher");
    let mut checked = 0;
    for entry in std::fs::read_dir(slot)
        .unwrap_or_else(|e| unreachable!("{e}"))
        .flatten()
    {
        let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
        assert!(
            !text.contains(&["demonstration", "_round"].concat()),
            "{} names the rule table's own draw",
            entry.path().display()
        );
        checked += 1;
    }
    assert!(checked >= 3, "the slot's files were read");
}

/// CM-50 offers Runs at every ledger-drawn table the economy prices, the Lantern Wheel
/// among them: each Run round reads its drawn round through `Round::gross` against the
/// book, which stays committed for the next round, and its stops are placed on panes as a
/// single round's are, each round keyed apart.
#[test]
fn a_run_round_reads_its_outcome_and_keeps_the_book_committed() {
    let mut module = opened(100_000);
    place(&mut module, "two", 1).unwrap_or_else(|r| unreachable!("{r:?}"));
    place(&mut module, "five", 2).unwrap_or_else(|r| unreachable!("{r:?}"));
    module.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
    let chain = vec![x(2), n(Bet::Two)];
    let (first, returns) = module
        .run_outcome(&NativeRound::Dream(Round {
            spins: chain.clone(),
        }))
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(returns["two"], Round { spins: chain }.gross(Bet::Two, 10));
    assert_eq!(returns["five"], 0);
    assert_eq!(first["winner"], "two");
    assert_eq!(first["boost"], 2);
    // The book is still committed: an edit is refused and a second Run round reads it.
    assert_eq!(
        place(&mut module, "one", 1).map_err(|r| r.rule),
        Err("bets_closed".into())
    );
    let (second, returns) = module
        .run_outcome(&NativeRound::Dream(Round {
            spins: vec![n(Bet::Five)],
        }))
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(returns["five"], 120);
    assert_eq!(second["spins"].as_array().map(Vec::len), Some(1));
    assert!(module.run_hold_ms(edge_table_server::protocol::Rate::Normal) > 0);
}

/// DC-19 (review codex-4f780cd9 B1): a Run round's Result offset counts the bonus stops of
/// the round being read, never the previous round's. The stop window is 5.9–8.1 s and each
/// ×2/×7 stop adds 6.327 + 6.134 = 12.461 s (cadence-bands.json), so a one-bonus chain's
/// offset lies in 18.361–20.561 s and a plain round's in 5.9–8.1 s, whatever came before.
fn assert_run_offsets_follow_their_own_rounds(module: &mut LanternWheel) {
    use edge_table_server::protocol::Rate;
    let chain = module
        .run_outcome(&NativeRound::Dream(Round {
            spins: vec![x(2), n(Bet::Two)],
        }))
        .map_or_else(
            |r| unreachable!("{r:?}"),
            |_| module.reveal_after_ms("run-chain", Rate::Normal),
        );
    assert!(
        (18_361..=20_561).contains(&chain),
        "a one-bonus Run round reveals after its chain: {chain} ms"
    );
    let plain = module
        .run_outcome(&NativeRound::Dream(Round {
            spins: vec![n(Bet::Five)],
        }))
        .map_or_else(
            |r| unreachable!("{r:?}"),
            |_| module.reveal_after_ms("run-plain", Rate::Normal),
        );
    assert!(
        (5_900..=8_100).contains(&plain),
        "a plain Run round reveals after one stop: {plain} ms"
    );
    assert!(chain > plain);
}

#[test]
fn a_run_times_each_round_by_its_own_bonus_stops_on_a_fresh_table() {
    let mut module = opened(100_000);
    place(&mut module, "two", 1).unwrap_or_else(|r| unreachable!("{r:?}"));
    module.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_run_offsets_follow_their_own_rounds(&mut module);
}

#[test]
fn a_run_times_each_round_by_its_own_bonus_stops_after_a_single_chain() {
    let mut module = opened(100_000);
    place(&mut module, "two", 1).unwrap_or_else(|r| unreachable!("{r:?}"));
    module.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
    module
        .outcome(&NativeRound::Dream(Round {
            spins: vec![x(7), x(2), n(Bet::Two)],
        }))
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    place(&mut module, "two", 1).unwrap_or_else(|r| unreachable!("{r:?}"));
    module.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_run_offsets_follow_their_own_rounds(&mut module);
}
