//! LJ-15: the Mains the local development ledger admits at this table (grill log Q241,
//! second critic G4; CR-LJ3 asks the economics lane about local capacity). Measured through
//! the table's own `quote`, whose admissibility is the economy's admission preflight (nothing is
//! written), and confirmed by committing: the largest admitted Main is accepted and one chip
//! more is refused with the quote's rule. With a held charge a Main up to its limit L is
//! pre-admitted (`journal/carries.rs:26-35`) and a larger Main goes through admission whole.
//!
//! The figures depend on the economy's capacity, which is the economics lane's: the test
//! asserts how admission behaves, and writes the figures to `$EDGE_EVIDENCE_DIR/admission.json`
//! when that variable names a directory (LJ-15's evidence).
mod lightning_blackjack_support;

use craps_terminal::economy::{
    adapter::Wallet,
    clock::{ScriptedClock, UnixTime},
    journal::events::TransferSource,
    units::Cents,
};
use craps_terminal::lightning_blackjack::rules::CHIPS;
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    games::lightning_blackjack::book,
    server::{Command, TableServer},
};
use lightning_blackjack_support::{
    deal, game, ledger_carry, must, noon_of, ok, seed_where, session, stand_out, twin, twin_deal,
    twin_earned, twin_stand, DONATION, GAME, GENESIS, MAIN,
};
use serde_json::{json, Value};
use std::fmt::Write;

/// The smallest chip, 1.00: the measurement's step.
const CHIP: i64 = book::MINIMUM;
/// The Main's own limit, 5,000.00 (`LIGHTNING_MAXIMUM`).
const TOP: i64 = book::MAXIMUM;
/// What the player is funded with for the measurement (a test fixture, not the economy's):
/// enough for the largest Main and its fee.
const FUNDS: i64 = 2 * TOP + 100_000;

/// A seed whose first hand wins by standing, whatever its Main.
fn winning_seed() -> [u8; 32] {
    seed_where(0x41, |seed| {
        let (mut table, mut lightning) = twin(seed);
        twin_deal(&mut table, &mut lightning, CHIP);
        twin_stand(&mut table);
        twin_earned(&table, &lightning).is_some()
    })
}

/// A development session at this table, its player funded with [`FUNDS`] by an external
/// deposit, `donation` given to the house at genesis and the healthy close that anchors it.
fn table(seed: [u8; 32], donation: Option<i64>) -> (TableServer, Wallet) {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let mut ledger = must(LocalLedger::development(clock.clone(), seed));
    if let Some(amount) = donation {
        ledger = must(ledger.with_house_donation(Cents(amount)));
    }
    let wallet = ledger
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("the development seat"))
        .wallet()
        .clone();
    let account = wallet.account();
    must(
        wallet
            .economy_mut()
            .deposit(account, Cents(FUNDS), TransferSource::External),
    );
    let mut server = session(ledger, "agent", &clock);
    noon_of(&clock, 1);
    ok(&mut server, Command::Account);
    ok(&mut server, Command::OpenTable { game: GAME.into() });
    (server, wallet)
}

/// A felt holding exactly `main`, in the fewest chips.
fn felt(server: &mut TableServer, main: i64) {
    if !server.snapshot().book.is_empty() {
        ok(server, Command::Clear);
    }
    let mut left = main;
    for chip in CHIPS.into_iter().rev() {
        let count = left / chip;
        if count > 0 {
            ok(server, Command::SelectChip { value: chip });
            ok(
                server,
                Command::Place {
                    target: MAIN.into(),
                    chips: u32::try_from(count).unwrap_or(u32::MAX),
                },
            );
            left %= chip;
        }
    }
    assert_eq!(server.snapshot().total_bet, main);
}

/// The quote's admissibility of a Main of `main`: `{"ok": true}` or `{"refused": {...}}`.
fn verdict(server: &mut TableServer, main: i64) -> Value {
    felt(server, main);
    let quoted = ok(server, Command::Quote);
    quoted["ok"]["quote"]["admissibility"].clone()
}

fn admitted(verdict: &Value) -> bool {
    verdict["ok"] == true
}

/// The largest Main in whole chips in `low..=high` the quote admits, admission being monotone
/// in the stake there; `None` when it admits none.
fn largest(server: &mut TableServer, low: i64, high: i64) -> Option<i64> {
    if !admitted(&verdict(server, low)) {
        return None;
    }
    if admitted(&verdict(server, high)) {
        return Some(high);
    }
    let (mut admits, mut refuses) = (low / CHIP, high / CHIP);
    while refuses - admits > 1 {
        let mid = admits + (refuses - admits) / 2;
        if admitted(&verdict(server, mid * CHIP)) {
            admits = mid;
        } else {
            refuses = mid;
        }
    }
    Some(admits * CHIP)
}

/// DEAL of a Main of `main`: its reply.
fn commit(server: &mut TableServer, main: i64) -> Value {
    felt(server, main);
    deal(server)
}

#[test]
fn the_local_ledger_admits_mains_and_redeeming_mains_as_its_capacity_allows() {
    let seed = winning_seed();
    let mut evidence = json!({
        "ticket": "LJ-15",
        "seed": seed.iter().fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        }),
        "genesis": GENESIS,
        "measured_at": "noon of EDGE day 1, after one healthy daily close",
        "player_funds_fixture": FUNDS,
        "method": "quote admissibility (the economy's preflight) bisected in whole 1.00 chips, then commits",
    });

    // Stock genesis: no donation.
    let (mut stock, _) = table(seed, None);
    let first = verdict(&mut stock, CHIP);
    let fresh = largest(&mut stock, CHIP, TOP);
    evidence["stock"] = json!({
        "main_1_00": first,
        "largest_fresh_main": fresh,
    });
    if fresh.is_none() {
        let refused = commit(&mut stock, CHIP);
        assert_eq!(
            refused["refused"]["rule"], first["refused"]["rule"],
            "{refused}"
        );
        evidence["stock"]["commit_1_00"] = refused["refused"].clone();
    }

    // The journeys' development donation.
    let (mut server, wallet) = table(seed, Some(DONATION));
    let fresh = largest(&mut server, CHIP, TOP)
        .unwrap_or_else(|| unreachable!("the donated ledger admits a 1.00 Main"));
    let past = (fresh < TOP).then(|| verdict(&mut server, fresh + CHIP));
    if let Some(past) = &past {
        assert!(!admitted(past), "{past}");
        let refused = commit(&mut server, fresh + CHIP);
        assert_eq!(
            refused["refused"]["rule"], past["refused"]["rule"],
            "{refused}"
        );
    }
    // The largest fresh Main is accepted; this seed's hand wins and keeps a charge of L = Main.
    let dealt = commit(&mut server, fresh);
    assert!(dealt["ok"].is_object(), "{dealt}");
    let won = stand_out(&mut server, dealt, "fresh");
    let held = game(&won)["carry"].clone();
    assert_eq!(held["limit"], fresh, "{won}");
    let limit = fresh;

    let at_limit = verdict(&mut server, limit);
    assert!(
        admitted(&at_limit),
        "a Main up to the cover is pre-admitted: {at_limit}"
    );
    let above = (limit < TOP).then(|| verdict(&mut server, limit + CHIP));
    let redeeming =
        largest(&mut server, limit, TOP).unwrap_or_else(|| unreachable!("the cover is admitted"));
    evidence["donated"] = json!({
        "house_donation": DONATION,
        "largest_fresh_main": fresh,
        "one_chip_more": past,
        "held_charge": held,
        "main_equal_to_l": at_limit,
        "main_l_plus_one_chip": above,
        "largest_redeeming_main": redeeming,
    });

    // A refused redeeming Main names the charge and leaves it open; the largest is accepted.
    if redeeming < TOP {
        let carry = ledger_carry(&wallet);
        let refused = commit(&mut server, redeeming + CHIP);
        assert!(refused["refused"].is_object(), "{refused}");
        assert_eq!(ledger_carry(&wallet), carry, "the charge stays open");
        assert_eq!(game(&refused)["carry"], carry, "{refused}");
        evidence["donated"]["commit_one_chip_past_redeeming"] = refused["refused"].clone();
    }
    let redeemed = commit(&mut server, redeeming);
    assert!(redeemed["ok"].is_object(), "{redeemed}");

    if let Ok(dir) = std::env::var("EDGE_EVIDENCE_DIR") {
        let path = std::path::Path::new(&dir).join("admission.json");
        let text = serde_json::to_string_pretty(&evidence).unwrap_or_default();
        must(std::fs::write(&path, text + "\n"));
    }
}
