//! The table around the book (LJ-01): its configuration against the terminal's (F2), the
//! target quote and quote request the economy prices, the table it describes at `open`, and
//! the marks scan over every string it shows. Expected values are the table's published rules.
use craps_terminal::economy::{
    journal::exposure::OpenCarry,
    quote::{
        policy::{Policy, Profile},
        types::{Carry, TableState, Target},
        QuoteService,
    },
    units::{AccountId, BookId, CarryMultiplier, Cents, Epoch},
};
use craps_terminal::lightning_blackjack::app::App;
use edge_table_server::{
    game::{GameCommand, GameModule, OpenContext},
    games::lightning_blackjack::{
        carry::CarryLedger,
        module::{Configuration, LeydenTable},
        refusals::BookRefusal,
        roster,
    },
    protocol::{PublicBook, Unit},
};
use serde_json::Value;

const MAIN: &str = "hand-1.main";

struct Held;

impl CarryLedger for Held {
    fn open_carry(&self) -> Option<(OpenCarry, u32)> {
        Some((
            OpenCarry {
                book: BookId(3),
                account: AccountId(1),
                carry: Carry {
                    multiplier: CarryMultiplier(6),
                    limit: Cents(500),
                },
                payable: Cents(500),
                exposure: Cents(6_000),
                forfeit_at: Epoch(9),
            },
            5,
        ))
    }
}

fn unit() -> Unit {
    Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit: 100,
    }
}

fn local(spendable: i64) -> OpenContext {
    OpenContext {
        spendable,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    }
}

fn opened(table: &mut LeydenTable, spendable: i64) {
    table.open(local(spendable));
}

fn run(table: &mut LeydenTable, commands: &[GameCommand]) {
    for command in commands {
        table
            .command(command)
            .unwrap_or_else(|refusal| unreachable!("{command:?}: {refusal:?}"));
    }
}

fn chip(value: i64) -> [GameCommand; 2] {
    [
        GameCommand::SelectChip { value },
        GameCommand::Place {
            target: MAIN.into(),
            chips: 1,
        },
    ]
}

#[test]
fn the_table_is_configured_as_the_terminal_configures_it() {
    for seed in [0, 7, 0x4c4a] {
        let terminal = App::new(seed, true);
        let table = LeydenTable::new(seed);
        assert_eq!(
            table.configuration(),
            Configuration {
                max_hands: terminal.cards.table.max_hands,
                double_after_split: terminal.cards.table.double_after_split,
                reshuffle_every_round: terminal.cards.table.reshuffle_every_round,
            }
        );
    }
    let table = LeydenTable::new(0).configuration();
    assert_eq!(table.max_hands, 2, "one split");
    assert!(!table.double_after_split && table.reshuffle_every_round);
}

#[test]
fn open_describes_the_table_its_chips_limits_and_roster() {
    let mut table = LeydenTable::new(1);
    let info = table.open(local(100_000));
    assert_eq!(
        (info.game.as_str(), info.name.as_str()),
        ("lightning-blackjack", "Leyden Twenty-One")
    );
    assert_eq!(info.chips, [100, 200, 500, 2_500, 10_000, 50_000]);
    assert_eq!(
        (info.limits.stake_quantum, info.limits.table_limit),
        (100, 500_000)
    );
    assert_eq!(info.roster.artifact, roster::FILE);
    assert_eq!(info.roster.targets, 1);
    assert_eq!(
        table.game_state()["selected"],
        100,
        "the rail starts on the 1.00 chip"
    );
}

#[test]
fn the_target_quote_names_the_payouts_the_cost_with_its_fee_and_the_cover() {
    let mut table = LeydenTable::with_ledger(1, Box::new(Held));
    opened(&mut table, 100_000);
    run(&mut table, &chip(200));
    run(&mut table, &chip(100));
    run(&mut table, &[GameCommand::SelectChip { value: 500 }]);
    let facts = table
        .target_facts(MAIN)
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(facts.payout_line, "1:1 · natural 3:2 · covered part ×6");
    assert_eq!((facts.stake, facts.chip, facts.limit), (300, 500, 500_000));
    assert_eq!((facts.fee, facts.cost), (300, 600));
    assert_eq!((facts.cover, facts.covered), (500, 300));
    assert_eq!(
        facts.live_maximum, None,
        "the economy's live maximum is not known yet"
    );
    let quote = table
        .target_quote(MAIN)
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!((quote.payout, quote.stake, quote.chip), (1, 300, 500));
    // 994.00 left pays a Main of up to 497.00 more with its fee: below the limit's 4,997.00.
    assert_eq!(
        (quote.room, quote.room_rule),
        (49_700, "insufficient_balance")
    );
    let carry = TableState::LightningCarry {
        carry: Carry {
            multiplier: CarryMultiplier(6),
            limit: Cents(500),
        },
    };
    assert_eq!(quote.alone.legs.len(), 1);
    assert_eq!(quote.alone.legs[0].stake, Cents(500));
    assert_eq!(quote.alone.legs[0].target, Target::number(1));
    assert_eq!(quote.alone.table, carry);
    let added = quote
        .added
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(added.legs[0].stake, Cents(800));
    let refusal = table
        .target_quote("hand-1.insurance")
        .err()
        .unwrap_or_else(|| unreachable!("insurance is not a target"));
    assert_eq!(refusal.rule, "not_at_this_table");
}

#[test]
fn the_economy_prices_the_book_with_a_fee_equal_to_the_main() {
    let service = QuoteService::embedded(Policy::edge1(Profile::Testnet))
        .unwrap_or_else(|e| unreachable!("{e}"));
    for ledger in [None, Some(Held)] {
        let mut table = match ledger {
            Some(held) => LeydenTable::with_ledger(2, Box::new(held)),
            None => LeydenTable::new(2),
        };
        opened(&mut table, 100_000);
        run(&mut table, &chip(2_500));
        run(&mut table, &chip(500));
        let request = table
            .quote_request()
            .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        table
            .rules()
            .validate_book(&request)
            .unwrap_or_else(|invalid| unreachable!("{invalid:?}"));
        let quote = service
            .quote(&request)
            .unwrap_or_else(|error| unreachable!("{error:?}"));
        assert_eq!(quote.terms.stake, Cents(3_000));
        assert_eq!(
            quote.terms.fees,
            Cents(3_000),
            "the economy's fee is the book's"
        );
        assert_eq!(table.game_state()["betting"]["fee"], 3_000);
    }
    let empty = LeydenTable::new(2).quote_request();
    assert_eq!(empty.err().map(|r| r.rule), Some("empty_book".into()));
}

/// Every string in `value`, recursively.
fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| strings(item, out)),
        Value::Object(fields) => fields.values().for_each(|item| strings(item, out)),
        _ => {}
    }
}

#[test]
fn no_string_the_table_shows_carries_the_references_marks() {
    let mut shown: Vec<String> = [
        BookRefusal::InsufficientBalance {
            added: 500,
            needed: 1_000,
            available: 700,
        },
        BookRefusal::TargetLimit { limit: 500_000 },
        BookRefusal::BelowMinimum { minimum: 100 },
        BookRefusal::NothingOnTarget,
        BookRefusal::NothingToUndo,
        BookRefusal::EmptyBook,
        BookRefusal::BookNotEmpty,
        BookRefusal::NoPreviousBook,
        BookRefusal::BetsClosed,
        BookRefusal::ChipUnavailable { value: 300 },
        BookRefusal::NotAtThisTable,
        BookRefusal::Unnamed,
    ]
    .iter()
    .map(|refusal| refusal.text())
    .collect();
    let mut table = LeydenTable::with_ledger(3, Box::new(Held));
    let info = table.open(local(1_000));
    shown.push(info.name);
    run(&mut table, &chip(500)); // lowers the selection: its reason is shown
    strings(&table.game_state(), &mut shown);
    let facts = table
        .target_facts(MAIN)
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    shown.extend([facts.name, facts.payout_line]);
    let outcome = table.outcome(&craps_terminal::economy::run_draw::NativeRound::American(
        craps_terminal::american_roulette::rules::Round {
            number: craps_terminal::american_roulette::rules::Pocket::Number(1),
        },
    ));
    shown.extend(outcome.err().map(|refusal| refusal.reason));
    let artifact = roster::artifact();
    for target in &artifact.targets {
        shown.push(target.label.clone());
        shown.extend(target.payouts.iter().map(|p| p.label.clone()));
    }
    shown.extend(
        artifact
            .costs
            .iter()
            .flat_map(|c| [c.label.clone(), c.note.clone()]),
    );
    let refused = table.command(&GameCommand::PlaceFavourite {
        book: PublicBook::from([(MAIN.to_owned(), 50)]),
    });
    shown.extend(refused.err().map(|refusal| refusal.reason));
    assert!(shown.len() > 20, "the scan reads {} strings", shown.len());
    for text in &shown {
        let lower = text.to_lowercase();
        for mark in ["lightning", "first person", "evolution", "tombstone"] {
            assert!(!lower.contains(mark), "{text:?} carries {mark:?}");
        }
    }
}
