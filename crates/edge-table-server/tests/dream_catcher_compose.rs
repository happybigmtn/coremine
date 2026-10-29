//! DC-03, composing any Lantern Wheel book at the game seam: the module and a bare
//! `rules::Table` agree after a 200-edit seeded random script (F3), ALL SIX is one undo step
//! with the rule crate's clamps (a full number skipped, a partly full one clamped to its
//! room), a chip larger than a number's room places only the room, and double names the
//! numbers it holds at their maximum (grill Q29). Expected values are worked from the rules'
//! published limits (1 and 2 at 5,000.00, 5 at 3,000.00, 10 at 2,000.00, 20 at 1,000.00,
//! 40 at 500.00), not from the module's code.
use craps_terminal::{
    dream_catcher::rules::{Bet, Round, Sector, Table, CHIPS},
    economy::run_draw::NativeRound,
};
use edge_table_server::{
    game::{Edit, GameCommand, GameModule, OpenContext},
    games::dream_catcher::{roster, LanternWheel},
    protocol::{EventBody, Refusal, Unit},
};
use rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::BTreeMap;

fn opened(balance: i64) -> LanternWheel {
    let mut module = LanternWheel::new();
    module.open(OpenContext {
        spendable: balance,
        backend: "local".into(),
        unit: Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 100,
        },
        seat: None,
    });
    module
}

/// The book and balance an accepted edit's `book_changed` event shows.
fn shown(edit: &Edit) -> Option<(BTreeMap<String, i64>, i64)> {
    edit.events.iter().find_map(|event| match event {
        EventBody::BookChanged { book, balance, .. } => Some((book.clone(), *balance)),
        _ => None,
    })
}

fn chip(module: &mut LanternWheel, value: i64) {
    module
        .command(&GameCommand::SelectChip { value })
        .unwrap_or_else(|r| unreachable!("{r:?}"));
}

fn place(module: &mut LanternWheel, target: &str) -> Result<Edit, Refusal> {
    module.command(&GameCommand::Place {
        target: target.into(),
        chips: 1,
    })
}

fn book(pairs: &[(&str, i64)]) -> BTreeMap<String, i64> {
    pairs.iter().map(|(t, s)| ((*t).to_owned(), *s)).collect()
}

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

/// One random step: placements and ALL SIX most often (with the largest chips often enough
/// to reach every number's maximum and the balance), the other edits and a settlement less.
fn step(rng: &mut StdRng) -> Step {
    let bet = Bet::ALL[rng.random_range(0..Bet::ALL.len())];
    match rng.random_range(0..100) {
        0..=11 => Step::Chip(CHIPS[rng.random_range(0..CHIPS.len())]),
        12..=41 => Step::Place(bet, rng.random_range(1..=4)),
        42..=55 => Step::All(rng.random_range(1..=3)),
        56..=67 => Step::Undo,
        68..=73 => Step::Clear,
        74..=83 => Step::Double,
        84..=91 => Step::Rebet,
        _ => Step::Settle(bet),
    }
}

/** The module's command for an edit step. */
fn command_of(step: Step) -> GameCommand {
    match step {
        Step::Place(bet, chips) => GameCommand::Place {
            target: roster::target_id(bet),
            chips,
        },
        Step::All(chips) => GameCommand::Place {
            target: "all".into(),
            chips,
        },
        Step::Undo => GameCommand::Undo,
        Step::Clear => GameCommand::Clear,
        Step::Double => GameCommand::Double,
        _ => GameCommand::Rebet,
    }
}

/** The same step on the bare rule table, its refusal in the words the module must give;
 * `None` for a double of a book none of whose numbers can grow, which the bare table records
 * as a zero-cost edit and the module refuses (grill Q29). */
fn bare_edit(bare: &mut Table, step: Step, chip: i64) -> Option<Result<(), String>> {
    Some(match step {
        Step::Chip(_) => Ok(()),
        Step::Place(bet, chips) => {
            let full = bare.stakes.get(&bet).copied().unwrap_or(0) >= bet.limit();
            // A full number is refused in its binding rule's words (the module's one wording,
            // documented on `refusal`); every other text is the crate's.
            bare.place(bet, chip * i64::from(chips)).map_err(|text| {
                if full {
                    "Target limit reached".to_owned()
                } else {
                    text
                }
            })
        }
        Step::All(chips) => bare.all(chip * i64::from(chips)),
        Step::Undo => bare.undo(),
        Step::Clear => bare.clear(),
        Step::Double => {
            if !bare.stakes.is_empty() && bare.stakes.iter().all(|(b, s)| *s >= b.limit()) {
                return None;
            }
            bare.double()
        }
        Step::Rebet => bare.rebet(),
        Step::Settle(_) => unreachable!("settled by the caller"),
    })
}

#[test]
fn the_module_and_a_bare_rule_table_agree_after_200_seeded_random_edits() {
    // Every limit the script reached, across the seeds: a full number, a full ALL SIX or a
    // double that could not grow, and the balance.
    let mut reached = BTreeMap::<String, u32>::new();
    for seed in [3_u64, 29, 2026] {
        let mut rng = StdRng::seed_from_u64(seed);
        let start = 1_000_000;
        let mut module = opened(start);
        let mut bare = Table::new(0);
        bare.balance = start;
        let mut chip_value = CHIPS[0];
        let mut seen = (BTreeMap::new(), start);
        let (mut refused, mut accepted, mut full_doubles) = (0, 0, 0);
        for at in 0..200 {
            let step = step(&mut rng);
            let ours = match step {
                Step::Chip(value) => {
                    chip_value = value;
                    module
                        .command(&GameCommand::SelectChip { value })
                        .map(|_| ())
                        .map_err(|r| r.reason)
                }
                Step::Settle(winner) => {
                    let round = Round {
                        spins: vec![Sector::Number(winner)],
                    };
                    let theirs = bare.commit().and_then(|()| bare.settle(round.clone()));
                    let ours = module
                        .commit()
                        .and_then(|_| module.outcome(&NativeRound::Dream(round)).map(|_| ()));
                    // The ledger credits what the rule table's settlement leaves.
                    module.credited(bare.balance);
                    seen = (BTreeMap::new(), bare.balance);
                    // An empty book is the shared `empty_book` refusal, not the crate's text.
                    match (&theirs, &ours) {
                        (Err(_), Err(r)) => assert_eq!(r.rule, "empty_book", "{seed}/{at}"),
                        _ => assert_eq!(theirs.is_ok(), ours.is_ok(), "{seed}/{at} settle"),
                    }
                    continue;
                }
                _ => module.command(&command_of(step)).map_or_else(
                    |r| Err(r.reason),
                    |edit| {
                        seen = shown(&edit).unwrap_or_else(|| unreachable!("no book"));
                        Ok(())
                    },
                ),
            };
            let Some(theirs) = bare_edit(&mut bare, step, chip_value) else {
                // Grill Q29: a book none of whose numbers can grow is refused by the module.
                full_doubles += 1;
                *reached.entry("full double".into()).or_default() += 1;
                assert_eq!(ours, Err("Target limit reached".to_owned()), "{seed}/{at}");
                continue;
            };
            assert_eq!(theirs, ours, "seed {seed} step {at} {step:?}: refusal text");
            if let Err(text) = &theirs {
                *reached.entry(text.clone()).or_default() += 1;
            }
            if theirs.is_ok() {
                accepted += 1;
            } else {
                refused += 1;
            }
            let theirs_book = bare
                .stakes
                .iter()
                .map(|(b, s)| (roster::target_id(*b), *s))
                .collect();
            assert_eq!(
                seen,
                (theirs_book, bare.balance),
                "seed {seed} step {at} {step:?}: book and balance"
            );
        }
        // The script exercised both sides of the rules, not only one.
        assert!(
            accepted > 50 && refused > 10,
            "seed {seed}: {accepted} accepted, {refused} refused, {full_doubles} full doubles"
        );
    }
    for limit in [
        "Target limit reached",
        "Insufficient balance",
        "Bet on all requires affordable available targets",
        "No edit to undo",
        "Rebet requires empty unlocked book",
    ] {
        assert!(
            reached.contains_key(limit),
            "never reached {limit}: {reached:?}"
        );
    }
}

#[test]
fn all_six_skips_a_full_number_clamps_a_partly_full_one_and_is_one_undo_step() {
    let mut module = opened(10_000_000);
    // 40 full (its maximum is 500.00), 20 holding 990.00 of its 1,000.00.
    chip(&mut module, 50_000);
    place(&mut module, "forty").unwrap_or_else(|r| unreachable!("{r:?}"));
    chip(&mut module, 2_500);
    for _ in 0..39 {
        place(&mut module, "twenty").unwrap_or_else(|r| unreachable!("{r:?}"));
    }
    chip(&mut module, 500);
    place(&mut module, "twenty").unwrap_or_else(|r| unreachable!("{r:?}"));
    let before = book(&[("forty", 50_000), ("twenty", 98_000)]);
    let (start_book, start_balance) = (before.clone(), 10_000_000 - 148_000);
    chip(&mut module, 10_000);
    let all = place(&mut module, "all").unwrap_or_else(|r| unreachable!("{r:?}"));
    // Each number with room takes 100.00, 20 only its last 20.00, 40 nothing.
    let after = book(&[
        ("one", 10_000),
        ("two", 10_000),
        ("five", 10_000),
        ("ten", 10_000),
        ("twenty", 100_000),
        ("forty", 50_000),
    ]);
    assert_eq!(shown(&all), Some((after, start_balance - 42_000)));
    let undo = module
        .command(&GameCommand::Undo)
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(shown(&undo), Some((start_book, start_balance)));
}

#[test]
fn a_chip_larger_than_a_numbers_room_places_only_the_room_and_a_full_number_is_refused() {
    let mut module = opened(10_000_000);
    chip(&mut module, 50_000);
    place(&mut module, "forty").unwrap_or_else(|r| unreachable!("{r:?}"));
    let refusal = place(&mut module, "forty").err();
    assert_eq!(
        refusal.map(|r| (r.rule, r.reason, r.live_limit)),
        Some((
            "target_limit".into(),
            "Target limit reached".into(),
            Some(50_000)
        ))
    );
    // 20 at 990.00, then a 500.00 chip: only the last 10.00 is placed, for 10.00.
    chip(&mut module, 10_000);
    for _ in 0..9 {
        place(&mut module, "twenty").unwrap_or_else(|r| unreachable!("{r:?}"));
    }
    chip(&mut module, 2_500);
    for _ in 0..3 {
        place(&mut module, "twenty").unwrap_or_else(|r| unreachable!("{r:?}"));
    }
    chip(&mut module, 500);
    place(&mut module, "twenty").unwrap_or_else(|r| unreachable!("{r:?}"));
    chip(&mut module, 50_000);
    let clamped = place(&mut module, "twenty").unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(
        shown(&clamped),
        Some((
            book(&[("forty", 50_000), ("twenty", 100_000)]),
            10_000_000 - 150_000
        ))
    );
}

#[test]
fn double_names_the_numbers_held_at_their_maximum_and_refuses_a_book_that_cannot_grow() {
    let mut module = opened(10_000_000);
    chip(&mut module, 50_000);
    place(&mut module, "forty").unwrap_or_else(|r| unreachable!("{r:?}"));
    chip(&mut module, 10_000);
    place(&mut module, "one").unwrap_or_else(|r| unreachable!("{r:?}"));
    let doubled = module
        .command(&GameCommand::Double)
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(
        shown(&doubled),
        Some((
            book(&[("one", 20_000), ("forty", 50_000)]),
            10_000_000 - 70_000
        ))
    );
    let capped: Vec<&str> = doubled.detail["capped"]
        .as_array()
        .map(|a| a.iter().filter_map(|c| c["target"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(capped, ["forty"]);
    // A book of full numbers only cannot grow: refused at the first one's maximum.
    module
        .command(&GameCommand::Clear)
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    chip(&mut module, 50_000);
    place(&mut module, "forty").unwrap_or_else(|r| unreachable!("{r:?}"));
    let refusal = module.command(&GameCommand::Double).err();
    assert_eq!(
        refusal.map(|r| (r.rule, r.reason, r.live_limit)),
        Some((
            "target_limit".into(),
            "Target limit reached".into(),
            Some(50_000)
        ))
    );
}

#[test]
fn rebet_is_refused_on_a_non_empty_board_and_before_any_book_settled() {
    let mut module = opened(1_000_000);
    let first = module.command(&GameCommand::Rebet).err();
    assert_eq!(
        first.map(|r| (r.rule, r.reason)),
        Some((
            "no_affordable_previous_book".into(),
            "No affordable previous book".into()
        ))
    );
    place(&mut module, "two").unwrap_or_else(|r| unreachable!("{r:?}"));
    module.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
    module
        .outcome(&NativeRound::Dream(Round {
            spins: vec![Sector::Number(Bet::One)],
        }))
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    module.credited(1_000_000 - 10);
    place(&mut module, "five").unwrap_or_else(|r| unreachable!("{r:?}"));
    let busy = module.command(&GameCommand::Rebet).err();
    assert_eq!(
        busy.map(|r| (r.rule, r.reason)),
        Some((
            "book_not_empty".into(),
            "Rebet requires empty unlocked book".into()
        ))
    );
    module
        .command(&GameCommand::Clear)
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    let again = module
        .command(&GameCommand::Rebet)
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(shown(&again), Some((book(&[("two", 10)]), 1_000_000 - 20)));
}

#[test]
fn all_six_with_every_number_full_is_refused_whole_and_writes_nothing() {
    let mut module = opened(10_000_000);
    chip(&mut module, 50_000);
    // Each number to its maximum: 5,000.00, 5,000.00, 3,000.00, 2,000.00, 1,000.00, 500.00.
    for (target, chips) in [
        ("one", 10),
        ("two", 10),
        ("five", 6),
        ("ten", 4),
        ("twenty", 2),
        ("forty", 1),
    ] {
        for _ in 0..chips {
            place(&mut module, target).unwrap_or_else(|r| unreachable!("{target} {r:?}"));
        }
    }
    let quote = module
        .target_quote("all")
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!((quote.stake, quote.payout), (1_650_000, 0));
    let refusal = place(&mut module, "all").err();
    assert_eq!(
        refusal.map(|r| (r.rule, r.reason)),
        Some((
            "bundle_capacity".into(),
            "Bet on all requires affordable available targets".into()
        ))
    );
    // Nothing was written: one undo takes back the last 500.00 on 40.
    let undo = module
        .command(&GameCommand::Undo)
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(
        shown(&undo).map(|(book, _)| book.get("forty").copied()),
        Some(None)
    );
}
