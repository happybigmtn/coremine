//! The marks test at the module (grill Q10, Q11, Q12, F17): no refusal text and no displayed
//! string the module produces carries the reference's words, "Lightning", "$", "dollar" or the
//! whole word "pot"; no crate string is forwarded.
use craps_terminal::boosted_baccarat::rules::Bet;
use edge_table_server::{
    game::GameCommand,
    games::golden_wealth_baccarat::{
        boosted::{book::Book, refusals::Code, roster},
        profile::PROFILE,
    },
    protocol::PublicBook,
};
use rand::{rngs::StdRng, Rng, SeedableRng};

/// Matched anywhere, case-insensitively.
const FORBIDDEN: [&str; 14] = [
    "golden wealth",
    "golden card",
    "golden",
    "first person",
    "evolution",
    "win with golden cards",
    "place your bets first",
    "deal 1 free hand",
    "repeat last bets",
    "max payout 500,000 plus the initial bet",
    "lightning",
    "$",
    "dollar",
    "whole-dollar",
];

fn has_pot(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    lower.match_indices("pot").any(|(at, _)| {
        let end = at + 3;
        let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        (at == 0 || !word(bytes[at - 1])) && (end >= bytes.len() || !word(bytes[end]))
    })
}

fn marks(text: &str) -> Vec<&'static str> {
    let lower = text.to_lowercase();
    let mut found: Vec<&'static str> = FORBIDDEN
        .iter()
        .filter(|word| lower.contains(**word))
        .copied()
        .collect();
    if has_pot(&lower) {
        found.push("pot");
    }
    found
}

fn every_code() -> Vec<Code> {
    let mut codes = vec![
        Code::BelowStep { step: 100 },
        Code::InsufficientBalance {
            balance: 12_345,
            whole_book: false,
        },
        Code::InsufficientBalance {
            balance: 0,
            whole_book: true,
        },
        Code::NothingToUndo,
        Code::EmptyBook,
        Code::BookNotEmpty,
        Code::NoPreviousBook,
        Code::BetsClosed,
        Code::ChipUnavailable,
        Code::NotAtThisTable,
        Code::UnknownTarget,
    ];
    for bet in Bet::ALL {
        codes.push(Code::TargetLimit {
            bet,
            limit: 200_000,
        });
        codes.push(Code::PairLateShoe { bet, cap: 1_100 });
        codes.push(Code::PairDependent { bet });
        codes.push(Code::NothingOnTarget { bet });
    }
    codes
}

/// Every string a driven session showed: refusal texts, book commands, target facts.
fn driven_strings() -> Vec<String> {
    let mut out = Vec::new();
    let ids = ["player", "banker", "tie", "player_pair", "banker_pair"];
    for seed in 0..6_u64 {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut book = Book::new(seed, PROFILE.rules, 3_000 * 100);
        for _ in 0..1_500 {
            if rng.random_range(0..10) == 0 {
                book.settle_coup()
                    .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
                continue;
            }
            let target = ids[rng.random_range(0..ids.len())].to_owned();
            let command = match rng.random_range(0..9) {
                0 => GameCommand::SelectChip {
                    value: [100, 2_500, 100_000, 300][rng.random_range(0..4)],
                },
                1 | 2 => GameCommand::Place {
                    target,
                    chips: rng.random_range(0..=3),
                },
                3 => GameCommand::Remove { target },
                4 => GameCommand::Undo,
                5 => GameCommand::Double,
                6 => GameCommand::Rebet,
                7 => GameCommand::PlaceFavourite {
                    book: PublicBook::from([(target, 50)]),
                },
                _ => GameCommand::Clear,
            };
            match book.command(&command) {
                Ok(edit) => out.push(format!("{:?}", edit.events)),
                Err(refusal) => out.push(refusal.reason),
            }
        }
        for id in ids {
            if let Ok(facts) = book.target(id) {
                out.push(facts.name.to_owned());
            }
        }
    }
    out
}

#[test]
fn no_module_string_carries_a_mark() {
    let mut strings: Vec<String> = every_code()
        .into_iter()
        .map(|code| code.text(PROFILE.rules))
        .collect();
    strings.extend(driven_strings());
    let artifact = roster::artifact(PROFILE.rules);
    for target in &artifact.targets {
        strings.push(target.name.clone());
        strings.push(target.printed.clone());
    }
    strings.push(PROFILE.round.to_owned());
    strings.extend(PROFILE.notes.iter().map(|note| (*note).to_owned()));
    for text in &strings {
        assert!(marks(text).is_empty(), "{text:?} carries {:?}", marks(text));
    }
}

#[test]
fn the_test_finds_the_crate_strings_it_must_never_forward() {
    // The crate's own refusal and title strings (grill Q11) are what this test exists to stop.
    for leak in [
        "Player limits $1–2000; whole-dollar chips",
        "Invalid GOLDEN selection for GOLDEN WEALTH BACCARAT",
        "Lightning card count must be 1–5",
        "the pot is yours",
    ] {
        assert!(!marks(leak).is_empty(), "{leak}");
    }
    assert!(marks("a spot with potential").is_empty());
}
