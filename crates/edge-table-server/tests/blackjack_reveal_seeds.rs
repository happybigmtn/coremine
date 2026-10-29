//! The seeds of BJ-10's reveal journeys (`web/journeys/blackjack/reveal.journey.ts`): development
//! seeds on which the first Blackjack table's private shoe deals the round each journey needs,
//! to one Main of 2.00 on spot 3 (`hand-3.main`):
//!
//! - `SIDE_WIN_SEED_HEX` (fixture `side-win-then-decisions`): with 0.50 on spot 3's PAIRS, the
//!   opening pays PAIRS (a public side result at the deal), the dealer shows neither an ace nor a
//!   ten, and the hand then takes a hit that leaves it in play and a stand;
//! - `DEALER_NATURAL_SEED_HEX`: an ace up, insurance declined, and the dealer's natural, so the
//!   hole card turns at once after the check.
//!
//! The twin of the table's shoe is rebuilt with the public table-chance derivation and the rule
//! crate's own `Table`, as `blackjack_browser_seed.rs` does. The pinned tests hold the seeds; the
//! ignored scans find others if the shoe's derivation moves. Test-only: no accessor is added to
//! the crate or the module (grill Q146).
use craps_terminal::blackjack::rules::{perfect_pairs, score, Bet, Decision, Phase, Table};
use edge_table_server::{backend::local::DEVELOPMENT, seat::table_seed};

const GAME: &str = "blackjack";
/// Spot 3.
const SEAT: usize = 2;
const STAKE: i64 = 200;
const SIDE: i64 = 50;

const SIDE_WIN_SEED_HEX: &str = "00a25a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";
const DEALER_NATURAL_SEED_HEX: &str =
    "00735a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

fn seed_of(hex: &str) -> [u8; 32] {
    let mut seed = [0_u8; 32];
    for (i, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or_default();
    }
    seed
}

fn hex_of(seed: &[u8; 32]) -> String {
    seed.iter().fold(String::new(), |mut out, b| {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn table(seed: &[u8; 32]) -> Table {
    let mut table = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    table.balance = 1_000_000_000;
    table
}

/// The side win: PAIRS pays at the opening, then a hit that stays in play, then a stand.
fn side_win(seed: &[u8; 32]) -> Result<(), String> {
    let mut table = table(seed);
    table.place(SEAT, Bet::Main, STAKE)?;
    table.place(SEAT, Bet::PerfectPairs, SIDE)?;
    table.deal()?;
    table.reveal_opening()?;
    let up = table
        .dealer
        .first()
        .map(|c| c.rank.min(10))
        .unwrap_or_default();
    if up == 1 || up == 10 || table.phase != Phase::Player {
        return Err(format!("opening: up {up}, phase {:?}", table.phase));
    }
    let cards = table.seats[SEAT].hands[0].cards.clone();
    if perfect_pairs(&cards) == 0 {
        return Err("PAIRS does not pay".into());
    }
    table.can_decide(Decision::Hit)?;
    table.decide(Decision::Hit)?;
    let (total, _) = score(&table.seats[SEAT].hands[0].cards);
    if table.phase != Phase::Player || total >= 21 {
        return Err(format!("after the hit: {total}, phase {:?}", table.phase));
    }
    table.decide(Decision::Stand)?;
    if table.phase != Phase::Dealer {
        return Err(format!("after the stand: phase {:?}", table.phase));
    }
    Ok(())
}

/// The dealer's natural under an ace: insurance asked, declined, the hole card turned at once.
fn dealer_natural(seed: &[u8; 32]) -> Result<(), String> {
    let mut table = table(seed);
    table.place(SEAT, Bet::Main, STAKE)?;
    table.deal()?;
    table.reveal_opening()?;
    if table.phase != Phase::Insurance || table.dealer.first().map(|c| c.rank) != Some(1) {
        return Err(format!("opening: phase {:?}", table.phase));
    }
    if score(&table.dealer).0 != 21 || score(&table.seats[SEAT].hands[0].cards).0 == 21 {
        return Err("no dealer natural against a plain hand".into());
    }
    table.decide(Decision::DeclineInsurance)?;
    if matches!(table.phase, Phase::Player) {
        return Err("play went on after a dealer natural".into());
    }
    Ok(())
}

#[test]
fn the_side_win_seed_pays_pairs_then_hits_and_stands() {
    let seed = seed_of(SIDE_WIN_SEED_HEX);
    assert_eq!(hex_of(&seed), SIDE_WIN_SEED_HEX);
    assert_eq!(side_win(&seed), Ok(()), "run `scan_side_win`");
}

#[test]
fn the_dealer_natural_seed_turns_the_hole_card_after_the_check() {
    let seed = seed_of(DEALER_NATURAL_SEED_HEX);
    assert_eq!(dealer_natural(&seed), Ok(()), "run `scan_dealer_natural`");
}

fn scan(found: impl Fn(&[u8; 32]) -> bool) -> Option<String> {
    (0..=u8::MAX)
        .flat_map(|low| (0..=u8::MAX).map(move |high| (low, high)))
        .map(|(low, high)| {
            let mut seed = [0x5a; 32];
            seed[0] = low;
            seed[1] = high;
            seed
        })
        .find(|seed| found(seed))
        .map(|seed| hex_of(&seed))
}

#[test]
#[ignore = "a search: run it to replace SIDE_WIN_SEED_HEX"]
fn scan_side_win() {
    assert_eq!(
        scan(|s| side_win(s).is_ok()).as_deref(),
        Some(SIDE_WIN_SEED_HEX)
    );
}

#[test]
#[ignore = "a search: run it to replace DEALER_NATURAL_SEED_HEX"]
fn scan_dealer_natural() {
    assert_eq!(
        scan(|s| dealer_natural(s).is_ok()).as_deref(),
        Some(DEALER_NATURAL_SEED_HEX)
    );
}
