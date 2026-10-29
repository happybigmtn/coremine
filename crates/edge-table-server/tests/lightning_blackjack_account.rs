//! Leyden Twenty-One's balance through the server right after an account movement (LJ-16,
//! Codex eccc181c B1). The movement's own response must fold the book's balance, Main and its
//! fee both reserved (spendable − Main − fee), while `total_bet` stays the Main (Q95). The
//! module reports that balance at the head of its next reply (tested in
//! `lightning_blackjack_book.rs`); the movement's own response needs seam request R9
//! (`GameModule::credited` returns its events and the server emits them after the movement's
//! event, or the fold and withdrawal admission read a module-reported reserved cost). Until R9
//! merges, and until the table opens through the server (LJ-02), these tests are ignored. A claim
//! needs a closed EDGE day's distribution; until Leyden Twenty-One settles hands (LJ-02) the
//! claim test earns it at American Roulette on the same account and then sits at this table
//! (LJ-19, Codex 333dcad2 non-blocking 1).
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, Reply, TableServer},
};

const GENESIS: i64 = 1_792_108_800 + 10 * 3_600;
const DAY: i64 = 86_400;
const SEED: [u8; 32] = [3; 32];
const MAIN: &str = "hand-1.main";

fn server() -> (TableServer, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger =
        LocalLedger::development(clock.clone(), SEED).unwrap_or_else(|e| unreachable!("{e}"));
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    (server, clock)
}

fn run(server: &mut TableServer, clock: &ScriptedClock, command: Command) -> Reply {
    clock.advance(2);
    let reply = server.execute("agent", command);
    assert!(reply.outcome.is_ok(), "{:?}", reply.outcome);
    reply
}

#[test]
fn the_snapshot_right_after_a_movement_shows_the_book_balance_with_its_fee() {
    let (mut server, clock) = server();
    let opened = run(
        &mut server,
        &clock,
        Command::OpenTable {
            game: "lightning-blackjack".into(),
        },
    );
    let spendable = opened.state.balance;
    run(&mut server, &clock, Command::SelectChip { value: 500 });
    let placed = run(
        &mut server,
        &clock,
        Command::Place {
            target: MAIN.into(),
            chips: 1,
        },
    );
    assert_eq!(
        placed.state.balance,
        spendable - 1_000,
        "Main 5.00 + fee 5.00"
    );
    assert_eq!(placed.state.total_bet, 500);

    let deposited = run(&mut server, &clock, Command::Deposit { amount: 1_000 });
    assert_eq!(
        (deposited.state.balance, deposited.state.total_bet),
        (spendable + 1_000 - 1_000, 500),
        "deposit: the snapshot right after it"
    );

    // Withdrawal admission reads the same reserved cost: what the book leaves, fee included.
    let free = spendable + 1_000 - 1_000;
    let over = server.execute("agent", Command::Withdraw { amount: free + 1 });
    assert_eq!(
        over.refusal().map(|r| (r.rule.clone(), r.live_limit)),
        Some(("book_on_felt".into(), Some(free)))
    );
    let withdrawn = run(&mut server, &clock, Command::Withdraw { amount: 2_000 });
    assert_eq!(
        (withdrawn.state.balance, withdrawn.state.total_bet),
        (free - 2_000, 500),
        "withdrawal: the snapshot right after it"
    );
}

/// Moves the clock to noon of EDGE day `day` after genesis's.
fn noon_of(clock: &ScriptedClock, day: i64) {
    let midnight = GENESIS - GENESIS.rem_euclid(DAY);
    clock.set(UnixTime(midnight + day * DAY + 12 * 3_600));
}

/// One committed book of 500.00 on red at American Roulette (this seed loses it).
fn red_500(server: &mut TableServer, clock: &ScriptedClock) {
    run(server, clock, Command::SelectChip { value: 50_000 });
    run(
        server,
        clock,
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    );
    run(server, clock, Command::Commit { quote_id: None });
}

#[test]
fn the_snapshot_right_after_a_claim_shows_the_book_balance_with_its_fee() {
    let (mut server, clock) = server();
    // The claimable distribution: two losing days at American Roulette, then close 1 (as
    // `account.rs`'s claim journey does).
    run(
        &mut server,
        &clock,
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    run(&mut server, &clock, Command::Deposit { amount: 50_000 });
    red_500(&mut server, &clock);
    noon_of(&clock, 1);
    red_500(&mut server, &clock);
    noon_of(&clock, 2);
    let account = run(&mut server, &clock, Command::Account)
        .outcome
        .unwrap_or_else(|refusal| unreachable!("account refused: {refusal:?}"))["account"]
        .clone();
    let claimable = account["claimable"].as_i64().unwrap_or_default();
    assert!(claimable > 0, "close 1 paid holders: {account}");

    let opened = run(
        &mut server,
        &clock,
        Command::OpenTable {
            game: "lightning-blackjack".into(),
        },
    );
    let spendable = opened.state.balance;
    run(&mut server, &clock, Command::SelectChip { value: 500 });
    run(
        &mut server,
        &clock,
        Command::Place {
            target: MAIN.into(),
            chips: 1,
        },
    );
    let claimed = run(&mut server, &clock, Command::Claim);
    assert_eq!(
        (claimed.state.balance, claimed.state.total_bet),
        (spendable + claimable - 1_000, 500),
        "claim: the snapshot right after it, Main 5.00 + fee 5.00 reserved"
    );
}
