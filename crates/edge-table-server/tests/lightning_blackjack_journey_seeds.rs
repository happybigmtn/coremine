//! LJ-04: the browser journeys' seeds (web/journeys/lightning-blackjack/decisions.journey.ts
//! and compose.journey.ts). Each is a server seed whose identity's first Leyden hand, a Main of
//! 5.00, is dealt the situation one journey step needs: found with the rule crate's own table
//! and the public chance derivation (the twin, which never reads the module), and pinned here
//! so the journey's constants cannot drift from what the server deals.
mod lightning_blackjack_support;

use craps_terminal::blackjack::rules::{Phase, Table};
use lightning_blackjack_support::{seed_where, twin, twin_deal, twin_earned, twin_stand};

/// The Main every journey hand stakes (one 5.00 chip).
const MAIN: i64 = 500;

/// The twin's first hand on `seed`, dealt and opened.
fn first_hand(seed: &[u8; 32]) -> Table {
    let (mut table, mut lightning) = twin(seed);
    twin_deal(&mut table, &mut lightning, MAIN);
    table
}

fn value(rank: u8) -> u8 {
    rank.min(10)
}

fn player(table: &Table) -> Vec<u8> {
    table.seats[0].hands[0]
        .cards
        .iter()
        .map(|c| c.rank)
        .collect()
}

fn hard_total(cards: &[u8]) -> u8 {
    cards.iter().map(|&r| value(r)).sum()
}

fn ace_up(table: &Table) -> bool {
    table.dealer[0].rank == 1
}

fn dealer_natural(table: &Table) -> bool {
    let up = value(table.dealer[0].rank);
    let hole = value(table.dealer[1].rank);
    (up == 1 && hole == 10) || (up == 10 && hole == 1)
}

fn pair(cards: &[u8]) -> bool {
    value(cards[0]) == value(cards[1])
}

/// The situations, each a predicate on the twin's first hand.
fn insure_then_split(t: &Table) -> bool {
    let p = player(t);
    t.phase == Phase::Insurance
        && ace_up(t)
        && !dealer_natural(t)
        && pair(&p)
        && p[0] != 1
        && value(p[0]) <= 4
}

fn split_aces(t: &Table) -> bool {
    let p = player(t);
    t.phase == Phase::Player && !ace_up(t) && p == [1, 1]
}

fn double_down(t: &Table) -> bool {
    let p = player(t);
    t.phase == Phase::Player && !ace_up(t) && !pair(&p) && !p.contains(&1) && {
        let total = hard_total(&p);
        (9..=11).contains(&total)
    }
}

fn hit_low(t: &Table) -> bool {
    let p = player(t);
    t.phase == Phase::Player && !ace_up(t) && !pair(&p) && !p.contains(&1) && hard_total(&p) <= 8
}

fn ace_up_natural(t: &Table) -> bool {
    t.phase == Phase::Insurance && ace_up(t) && dealer_natural(t)
}

fn ace_up_no_natural(t: &Table) -> bool {
    let p = player(t);
    t.phase == Phase::Insurance && !dealer_natural(t) && !pair(&p) && !p.contains(&1)
}

/// A journey situation: its name, its seed prefix and the native table's test for it.
type Situation = (&'static str, u8, fn(&Table) -> bool);

const SITUATIONS: [Situation; 6] = [
    ("insure_then_split", 0x4a, insure_then_split),
    ("split_aces", 0x4b, split_aces),
    ("double_down", 0x4c, double_down),
    ("hit_low", 0x4d, hit_low),
    ("ace_up_natural", 0x4e, ace_up_natural),
    ("ace_up_no_natural", 0x4f, ace_up_no_natural),
];

/// The pinned seeds the journey uses, in the order of [`SITUATIONS`], as the journey writes
/// them (64 hex digits).
const PINNED: [&str; 6] = [
    "06004a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a",
    "be004b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b",
    "01004c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c",
    "12004d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d",
    "1c004e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e4e",
    "0b004f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f",
];

fn hex(seed: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    seed.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn parse(text: &str) -> [u8; 32] {
    let mut seed = [0_u8; 32];
    for (i, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16)
            .unwrap_or_else(|e| unreachable!("hex seed: {e}"));
    }
    seed
}

/// The opening each pinned seed deals (player's ranks, dealer's up and hole), as the journey's
/// steps assume them.
const OPENINGS: [([u8; 2], [u8; 2]); 6] = [
    ([3, 3], [1, 5]),
    ([1, 1], [3, 11]),
    ([4, 5], [6, 1]),
    ([2, 3], [2, 1]),
    ([10, 3], [1, 11]),
    ([10, 3], [1, 1]),
];

#[test]
fn each_pinned_seed_deals_the_opening_the_journey_assumes() {
    for (pinned, (cards, dealer)) in PINNED.iter().zip(OPENINGS) {
        let table = first_hand(&parse(pinned));
        assert_eq!(player(&table), cards, "{pinned}");
        assert_eq!(
            [table.dealer[0].rank, table.dealer[1].rank],
            dealer,
            "{pinned}"
        );
    }
}

#[test]
fn each_pinned_seed_deals_its_situation() {
    let found: Vec<String> = SITUATIONS
        .iter()
        .map(|(_, prefix, wanted)| hex(&seed_where(*prefix, |seed| wanted(&first_hand(seed)))))
        .collect();
    assert_eq!(PINNED.to_vec(), found, "pin these");
    for ((name, _, wanted), pinned) in SITUATIONS.iter().zip(PINNED) {
        let table = first_hand(&parse(pinned));
        assert!(wanted(&table), "{name} on {pinned}");
    }
}

/// Whether `seed`'s first hand of a `main` Main waits for a decision and, stood (insurance
/// declined), wins and keeps a charge: the compose journey's earning hand (LJ-15's
/// `winning_seed` rule).
fn earns_by_standing(seed: &[u8; 32], main: i64) -> bool {
    let (mut table, mut lightning) = twin(seed);
    twin_deal(&mut table, &mut lightning, main);
    let waits = matches!(table.phase, Phase::Player | Phase::Insurance);
    twin_stand(&mut table);
    waits && twin_earned(&table, &lightning).is_some()
}

/// The compose journey's earning seeds: a 1.00 Main (cover 1.00), and a 5.00 Main (cover 5.00).
const EARNING: [(i64, u8, &str); 2] = [
    (
        100,
        0x15,
        "0200151515151515151515151515151515151515151515151515151515151515",
    ),
    (
        500,
        0x50,
        "0500505050505050505050505050505050505050505050505050505050505050",
    ),
];

#[test]
fn each_earning_seed_earns_by_standing() {
    for (main, prefix, pinned) in EARNING {
        let found = hex(&seed_where(prefix, |seed| earns_by_standing(seed, main)));
        assert_eq!(pinned, found, "Main {main}");
        assert!(earns_by_standing(&parse(pinned), main));
    }
}
