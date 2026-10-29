//! The seed of S8's browser journeys (seam ticket S8, `web/journeys/blackjack/`): a development
//! seed on which the first Blackjack table's private shoe deals, to one Main of 2.00 on spot 3
//! (`hand-3.main`), three hands that between them offer every decision kind the parity journey
//! types: an ace up and insurance taken, then a hit that goes on and a stand; a pair split and
//! both hands stood; a two-card hand doubled.
//!
//! The twin of the table's shoe is rebuilt with the public table-chance derivation and the rule
//! crate's own `Table`, as `blackjack_decisions.rs` does. `the_journey_seed_deals_the_scripted_hands`
//! pins the seed the journeys use; `scan` (ignored) finds another if the shoe's derivation moves.
use craps_terminal::blackjack::rules::{Bet, Card, Decision, Phase, Table};
use edge_table_server::{backend::local::DEVELOPMENT, seat::table_seed};

const GAME: &str = "blackjack";
/// spot 3 (the centre spot the betting camera looks at).
const SEAT: usize = 2;
const STAKE: i64 = 200;

/// The journeys' seed: `SEED_HEX` in `web/journeys/blackjack/decisions.journey.ts`.
const SEED_HEX: &str = "020d5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";
/// BJ-02's second opening: the same dealer up card, a different hidden rank.
const HOLE_SEED_HEX: &str = "00005a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

/// The scripted decisions of each hand, in the order the journey takes them.
const SCRIPT: [&[Decision]; 3] = [
    &[Decision::Insure, Decision::Hit, Decision::Stand],
    &[Decision::Split, Decision::Stand, Decision::Stand],
    &[Decision::Double],
];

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

/// Plays the script on the twin of `seed`'s first table: `Ok` with each hand's last phase when
/// every scripted decision was offered and the hand ended with its last one.
fn play(seed: &[u8; 32]) -> Result<(), String> {
    let mut table = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    table.balance = 1_000_000_000;
    for (round, decisions) in SCRIPT.iter().enumerate() {
        table.place(SEAT, Bet::Main, STAKE)?;
        table.deal()?;
        table.reveal_opening()?;
        // The first hand needs the ace up (insurance); the others must not offer it.
        let ace = table.dealer.first().is_some_and(|card| card.rank == 1);
        if ace != (round == 0) {
            return Err(format!("hand {round}: ace up {ace}"));
        }
        for (k, decision) in decisions.iter().enumerate() {
            if !matches!(table.phase, Phase::Insurance | Phase::Player) {
                return Err(format!("hand {round}: no decision left at {k}"));
            }
            table.can_decide(*decision)?;
            table.decide(*decision)?;
        }
        if table.phase != Phase::Dealer {
            return Err(format!("hand {round}: still deciding after the script"));
        }
        table.complete_dealer()?;
        table.settle()?;
    }
    Ok(())
}

#[test]
fn the_journey_seed_deals_the_scripted_hands() {
    let seed = seed_of(SEED_HEX);
    assert_eq!(hex_of(&seed), SEED_HEX);
    assert_eq!(
        play(&seed),
        Ok(()),
        "the journey seed no longer deals the script; run `scan`"
    );
}

fn opening(seed: &[u8; 32]) -> Result<Table, String> {
    let mut table = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    table.balance = 1_000_000_000;
    table.place(SEAT, Bet::Main, STAKE)?;
    table.deal()?;
    table.reveal_opening()?;
    Ok(table)
}

#[test]
fn the_hole_comparison_seeds_share_the_up_card_but_hide_different_ranks() {
    let mut first = opening(&seed_of(SEED_HEX))
        .unwrap_or_else(|e| unreachable!("the first pinned opening: {e:?}"));
    let mut second = opening(&seed_of(HOLE_SEED_HEX))
        .unwrap_or_else(|e| unreachable!("the second pinned opening: {e:?}"));
    assert_eq!(first.phase, Phase::Insurance);
    assert_eq!(second.phase, Phase::Insurance);
    assert_eq!(first.dealer[0], second.dealer[0]);
    assert_ne!(first.dealer[1].rank, second.dealer[1].rank);
    assert_eq!(
        first.dealer,
        [Card { rank: 1, suit: 0 }, Card { rank: 2, suit: 1 }]
    );
    assert_eq!(
        second.dealer,
        [Card { rank: 1, suit: 0 }, Card { rank: 5, suit: 2 }]
    );
    for table in [&mut first, &mut second] {
        table
            .decide(Decision::DeclineInsurance)
            .unwrap_or_else(|e| unreachable!("insurance can be declined: {e:?}"));
        assert_eq!(table.phase, Phase::Player);
    }
}

#[test]
#[ignore = "a search: run it to replace the second hole-card comparison seed"]
fn scan_hole_comparison() {
    let first = opening(&seed_of(SEED_HEX))
        .unwrap_or_else(|e| unreachable!("the first pinned opening: {e:?}"));
    let found = (0..=u8::MAX)
        .flat_map(|low| (0..=u8::MAX).map(move |high| (low, high)))
        .find_map(|(low, high)| {
            let mut seed = [0x5a; 32];
            seed[0] = low;
            seed[1] = high;
            let mut table = opening(&seed).ok()?;
            if table.phase != Phase::Insurance
                || table.dealer[0] != first.dealer[0]
                || table.dealer[1].rank == first.dealer[1].rank
            {
                return None;
            }
            table.decide(Decision::DeclineInsurance).ok()?;
            (table.phase == Phase::Player).then_some((hex_of(&seed), table))
        })
        .unwrap_or_else(|| unreachable!("a matching opening in 65536 seeds"));
    assert_eq!(
        found.0,
        HOLE_SEED_HEX,
        "first dealer {:?}, player {:?}; second dealer {:?}, player {:?}",
        first.dealer,
        first.seats[SEAT].hands[0].cards,
        found.1.dealer,
        found.1.seats[SEAT].hands[0].cards
    );
}

#[test]
#[ignore = "a search: run it to find a seed when the twin's derivation changes"]
fn scan() {
    // The first seed (bytes 0 and 1 varied) that deals the script; a mismatch names it.
    let found = (0..=u8::MAX)
        .flat_map(|low| (0..=u8::MAX).map(move |high| (low, high)))
        .map(|(low, high)| {
            let mut seed = [0x5a; 32];
            seed[0] = low;
            seed[1] = high;
            seed
        })
        .find(|seed| play(seed).is_ok())
        .map(|seed| hex_of(&seed));
    assert_eq!(found.as_deref(), Some(SEED_HEX));
}
