//! The refusal codes name what the rule crate decided (grill Q40): random edit sequences
//! drive the crate's own `Table`, through early and late shoes and every balance, and every
//! crate refusal must map to exactly one code whose predicate holds, while no accepted edit
//! has one. Then the same through the module's shared grammar: every refusal carries one of
//! the codes of grill Q39 and EDGE's own text.
use craps_terminal::boosted_baccarat::rules::{Bet, Table};
use edge_table_server::{
    game::GameCommand,
    games::lightning_baccarat::{
        module::LightningBaccarat,
        refusals::{late_shoe, name, CrateEdit, Refusal},
        GAME,
    },
    protocol::PublicBook,
};
use rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::BTreeMap;

const CHIPS: [i64; 7] = [100, 200, 500, 2_500, 10_000, 50_000, 100_000];

fn any_bet(rng: &mut StdRng) -> Bet {
    Bet::ALL[rng.random_range(0..Bet::ALL.len())]
}

fn any_stake(rng: &mut StdRng) -> i64 {
    CHIPS[rng.random_range(0..CHIPS.len())] * rng.random_range(0..4)
}

fn any_edit(rng: &mut StdRng) -> CrateEdit {
    match rng.random_range(0..5) {
        0 | 1 => CrateEdit::Place {
            bet: any_bet(rng),
            amount: any_stake(rng),
        },
        2 => CrateEdit::Remove {
            bet: any_bet(rng),
            amount: CHIPS[rng.random_range(0..CHIPS.len())],
        },
        3 => {
            if rng.random_bool(0.5) {
                CrateEdit::Double
            } else {
                CrateEdit::Repeat
            }
        }
        _ => CrateEdit::Favourite(
            (0..rng.random_range(0..3))
                .map(|_| (any_bet(rng), any_stake(rng).max(100)))
                .collect::<BTreeMap<_, _>>(),
        ),
    }
}

/// The codes each of the crate's refusal messages can be named (the test's oracle only:
/// the module never reads these strings).
fn crate_family(message: &str) -> &'static [&'static str] {
    if message.contains("limits $1") {
        &["target_limit", "below_step"]
    } else if message.starts_with("Balance must cover") {
        &["insufficient_balance"]
    } else if message.starts_with("After 312 cards") {
        &["pair_late_shoe"]
    } else if message.starts_with("Remove dependent") {
        &["pair_dependent"]
    } else if message.starts_with("No previous wagers") {
        &["empty_book", "no_previous_book"]
    } else if message.starts_with("Complete book exceeds") {
        &["target_limit", "pair_late_shoe"]
    } else {
        &[]
    }
}

#[test]
fn every_crate_refusal_has_exactly_one_code_and_no_accepted_edit_has_one() {
    let mut seen: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut late_edits = 0;
    for seed in 0..12 {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut table = Table::new(seed, GAME.rules);
        for _ in 0..4_000 {
            if rng.random_range(0..10) == 0 {
                let round = table.next_round();
                table.settle(round).unwrap_or_else(|e| unreachable!("{e}"));
                table.balance = rng.random_range(0..400_000);
                continue;
            }
            if rng.random_range(0..20) == 0 {
                table.clear();
            }
            if rng.random_range(0..10) == 0 {
                table.balance = rng.random_range(0..400_000);
            }
            let edit = any_edit(&mut rng);
            let book = table.book.clone();
            let named = name(&table, &edit);
            let applied = edit.apply(&mut table);
            late_edits += usize::from(late_shoe(&table));
            match (applied, named) {
                (Ok(()), None) => {}
                (Err(message), Some(code)) => {
                    assert_ne!(code, Refusal::Unnamed);
                    let family = crate_family(&message);
                    assert!(
                        family.contains(&code.code()),
                        "{edit:?} on {book:?}: the crate said {message:?}, named {code:?}"
                    );
                    assert_eq!(table.book, book, "a refusal changed the book");
                    *seen.entry(code.code()).or_default() += 1;
                }
                (Ok(()), Some(code)) => {
                    unreachable!("{edit:?} accepted but named {code:?} on {book:?}")
                }
                (Err(e), None) => unreachable!("{edit:?} refused ({e}) but unnamed on {book:?}"),
            }
        }
    }
    assert!(
        late_edits > 1_000,
        "the late shoe was exercised: {late_edits}"
    );
    // Every crate-decided code was met at least once.
    for code in [
        "target_limit",
        "below_step",
        "insufficient_balance",
        "pair_late_shoe",
        "pair_dependent",
        "empty_book",
        "no_previous_book",
    ] {
        assert!(seen.contains_key(code), "{code} never met: {seen:?}");
    }
}

/// The codes of grill Q39, plus the roster's own `unknown_target`.
const CODES: [&str; 14] = [
    "target_limit",
    "below_step",
    "insufficient_balance",
    "pair_late_shoe",
    "pair_dependent",
    "nothing_on_target",
    "nothing_to_undo",
    "empty_book",
    "book_not_empty",
    "no_previous_book",
    "bets_closed",
    "chip_unavailable",
    "not_at_this_table",
    "unknown_target",
];

fn any_command(rng: &mut StdRng) -> GameCommand {
    let ids = ["player", "banker", "tie", "player_pair", "banker_pair"];
    let id = ids[rng.random_range(0..ids.len())].to_owned();
    match rng.random_range(0..9) {
        0 => GameCommand::SelectChip {
            value: CHIPS[rng.random_range(0..CHIPS.len())],
        },
        1 | 2 => GameCommand::Place {
            target: id,
            chips: rng.random_range(0..4),
        },
        3 => GameCommand::Remove { target: id },
        4 => GameCommand::Undo,
        5 => GameCommand::Clear,
        6 => GameCommand::Double,
        7 => GameCommand::Rebet,
        _ => {
            let target = id;
            let stake = CHIPS[rng.random_range(0..3)];
            GameCommand::PlaceFavourite {
                book: PublicBook::from([(target, stake)]),
            }
        }
    }
}

#[test]
fn every_module_refusal_is_a_known_code_with_edge_text() {
    for seed in 0..8 {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut table = LightningBaccarat::new(seed);
        table.open(rng.random_range(0..200_000));
        for _ in 0..3_000 {
            if rng.random_range(0..50) == 0 {
                table.credited(rng.random_range(0..200_000));
            }
            let command = any_command(&mut rng);
            let before = table.public_book();
            if let Err(refusal) = table.command(&command) {
                assert!(CODES.contains(&refusal.rule.as_str()), "{refusal:?}");
                assert!(!refusal.reason.contains('$'), "{refusal:?}");
                assert_eq!(
                    table.public_book(),
                    before,
                    "{command:?} refused but changed"
                );
            }
        }
    }
}
