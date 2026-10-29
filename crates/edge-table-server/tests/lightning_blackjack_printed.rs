//! LJ-03: the browser computes no total and no soft value (spec "The browser computes
//! nothing"; brief §8), so the table prints each hand's figure itself: `17`, or `7 / 17`
//! while an ace counts eleven, and `21` for any twenty-one. Worked examples, not the formula.
use craps_terminal::blackjack::rules::Card;
use edge_table_server::games::lightning_blackjack::round::printed;

fn cards(ranks: &[u8]) -> Vec<Card> {
    ranks.iter().map(|&rank| Card { rank, suit: 0 }).collect()
}

#[test]
fn a_hand_prints_its_hard_total() {
    assert_eq!(printed(&cards(&[10, 7])), "17");
    assert_eq!(printed(&cards(&[12, 13])), "20");
    assert_eq!(printed(&cards(&[10, 6, 9])), "25");
}

#[test]
fn a_soft_hand_prints_both_values() {
    assert_eq!(printed(&cards(&[1, 6])), "7 / 17");
    assert_eq!(printed(&cards(&[1, 1])), "2 / 12");
    assert_eq!(printed(&cards(&[1, 2, 3])), "6 / 16");
}

#[test]
fn twenty_one_and_a_hardened_ace_print_one_value() {
    assert_eq!(printed(&cards(&[1, 13])), "21");
    assert_eq!(printed(&cards(&[1, 6, 4])), "21");
    assert_eq!(printed(&cards(&[1, 6, 10])), "17");
    assert_eq!(printed(&cards(&[1])), "1 / 11");
}
