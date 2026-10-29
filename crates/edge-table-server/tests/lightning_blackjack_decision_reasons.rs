//! LJ-04: every unavailable decision says why in EDGE's words, the amount named in the table's
//! unit (spec story 44, brief §4 Decisions, grill Q242); no crate string reaches the stream (Q13).
use craps_terminal::blackjack::rules::{Bet, Decision, Phase, Table};
use edge_table_server::games::lightning_blackjack::{book::configured, offers};

fn deciding(wanted: impl Fn(&Table) -> bool) -> Table {
    for seed in 0..20_000 {
        let (mut table, _) = configured(seed);
        table.balance = 1_000_000;
        table
            .place(0, Bet::Main, 500)
            .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
        table
            .deal()
            .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
        table
            .reveal_opening()
            .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
        if wanted(&table) {
            return table;
        }
    }
    unreachable!("no seed supplied the requested decision");
}

fn reason(table: &mut Table, room: i64, action: &str) -> Option<String> {
    offers::unavailable(table, room)[action]
        .as_str()
        .map(str::to_owned)
}

fn offer_reason(table: &mut Table, room: i64, action: &str) -> Option<String> {
    offers::offers(table, room)
        .into_iter()
        .find(|offer| offer.action == action)
        .and_then(|offer| offer.unavailable)
}

fn pair(table: &Table) -> bool {
    let cards = &table.seats[0].hands[0].cards;
    cards[0].rank.min(10) == cards[1].rank.min(10)
}

#[test]
fn a_split_of_unlike_cards_needs_two_cards_of_the_same_value() {
    let mut table = deciding(|table| table.phase == Phase::Player && !pair(table));
    assert_eq!(
        reason(&mut table, 1_000_000, "split").as_deref(),
        Some("Split needs two cards of the same value")
    );
    assert_eq!(reason(&mut table, 1_000_000, "double"), None);
}

#[test]
fn after_a_split_no_double_and_one_split_per_hand() {
    let mut table = deciding(|table| {
        table.phase == Phase::Player && pair(table) && table.seats[0].hands[0].cards[0].rank != 1
    });
    table
        .decide(Decision::Split)
        .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
    assert_eq!(table.phase, Phase::Player);
    assert_eq!(
        reason(&mut table, 1_000_000, "double").as_deref(),
        Some("No double after a split")
    );
    assert_eq!(
        reason(&mut table, 1_000_000, "split").as_deref(),
        Some("One split per hand")
    );
}

#[test]
fn after_a_hit_double_and_split_take_the_first_two_cards_only() {
    let mut table = deciding(|table| {
        table.phase == Phase::Player
            && table.seats[0].hands[0]
                .cards
                .iter()
                .map(|c| c.rank.min(10))
                .sum::<u8>()
                <= 8
    });
    table
        .decide(Decision::Hit)
        .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
    if table.phase != Phase::Player {
        unreachable!("an eight or less cannot bust on one card");
    }
    assert_eq!(
        reason(&mut table, 1_000_000, "double").as_deref(),
        Some("Double on your first two cards only")
    );
    assert_eq!(
        reason(&mut table, 1_000_000, "split").as_deref(),
        Some("Split on your first two cards only")
    );
}

#[test]
fn an_unfunded_double_names_what_it_needs_and_what_is_available() {
    let mut table = deciding(|table| table.phase == Phase::Player);
    // The book's priced room is the limit.
    assert_eq!(
        offer_reason(&mut table, 350, "double").as_deref(),
        Some("Needs 5.00; available 3.50")
    );
    // The balance is the limit.
    table.balance = 350;
    assert_eq!(
        offer_reason(&mut table, 1_000_000, "double").as_deref(),
        Some("Needs 5.00; available 3.50")
    );
    assert_eq!(offer_reason(&mut table, 1_000_000, "hit"), None);
}

#[test]
fn unaffordable_insurance_names_its_cost_and_the_balance() {
    let mut table = deciding(|table| table.phase == Phase::Insurance);
    table.balance = 100;
    assert_eq!(
        offer_reason(&mut table, 1_000_000, "insurance").as_deref(),
        Some("Insurance needs 2.50; available 1.00")
    );
    assert_eq!(
        reason(&mut table, 1_000_000, "insurance").as_deref(),
        Some("Insurance needs 2.50; available 1.00")
    );
    assert_eq!(offer_reason(&mut table, 1_000_000, "no_insurance"), None);
}

#[test]
fn no_published_reason_is_a_crate_string() {
    for seed in 0..400 {
        let (mut table, _) = configured(seed);
        table.balance = 1_000_000;
        let _ = table.place(0, Bet::Main, 500);
        let _ = table.deal();
        let _ = table.reveal_opening();
        for room in [0, 100, 1_000_000] {
            for value in offers::unavailable(&mut table, room)
                .as_object()
                .into_iter()
                .flat_map(|reasons| reasons.values())
            {
                let text = value.as_str().unwrap_or_default();
                assert!(
                    !text.contains("Decision unavailable")
                        && !text.contains("priced room")
                        && !text.contains("Choose insurance"),
                    "crate or raw wording reached the stream: {text}"
                );
            }
        }
    }
}
