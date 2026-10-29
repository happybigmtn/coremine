//! Blackjack's action vocabulary and its offers (S4; BJ ADR 0001), at the seam of
//! [`edge_table_server::games::blackjack::offers`]: the one mapping table from the wire
//! words onto the crate's `blackjack::rules::Decision`, the hand targets `hand-N/M` (M the
//! hand's creation number at its spot), and what a native table on its turn offers. Every
//! eligibility comes from the crate's own `Table::can_decide`; the stake of a contingent
//! decision from `blackjack::economy::contingent`. Tables come from seeds found by search,
//! so each scenario is a real shuffled shoe, never a hand-made one.
use craps_terminal::blackjack::rules::{Bet, Decision, Phase, Table};
use edge_table_server::games::blackjack::offers::{offers, Action, HandIds};
use serde_json::json;

const MAIN: i64 = 1_000;

/// A table of `seed` with Main on spot 1 alone, dealt and opened.
fn opened(seed: u64) -> Table {
    let mut table = Table::new(seed);
    table
        .place(0, Bet::Main, MAIN)
        .unwrap_or_else(|e| unreachable!("{e}"));
    table.deal().unwrap_or_else(|e| unreachable!("{e}"));
    table
        .reveal_opening()
        .unwrap_or_else(|e| unreachable!("{e}"));
    table
}

/// The first seed whose opened table satisfies `wanted`.
fn seed_where(wanted: impl Fn(&Table) -> bool) -> u64 {
    (0..20_000)
        .find(|seed| wanted(&opened(*seed)))
        .unwrap_or_else(|| unreachable!("no seed in range"))
}

fn words(table: &mut Table, ids: &HandIds) -> Vec<String> {
    offers(table, ids)
        .iter()
        .filter(|offer| offer.unavailable.is_none())
        .map(|offer| offer.action.clone())
        .collect()
}

fn pair(table: &Table) -> bool {
    let cards = &table.seats[0].hands[0].cards;
    table.phase == Phase::Player && cards[0].rank.min(10) == cards[1].rank.min(10)
}

#[test]
fn the_vocabulary_maps_one_to_one_onto_the_native_decisions() {
    let table: Vec<_> = Action::ALL
        .iter()
        .map(|action| {
            (
                action.word(),
                action.key(),
                action.label(),
                action.decision(),
            )
        })
        .collect();
    assert_eq!(
        table,
        [
            ("hit", 'h', "HIT", Decision::Hit),
            ("stand", 's', "STAND", Decision::Stand),
            ("double", 'd', "DOUBLE", Decision::Double),
            ("split", 'p', "SPLIT", Decision::Split),
            ("insurance", 'y', "INSURANCE", Decision::Insure),
            (
                "no_insurance",
                'n',
                "NO INSURANCE",
                Decision::DeclineInsurance
            ),
        ]
    );
    for action in Action::ALL {
        assert_eq!(Action::from_word(action.word()), Some(action));
    }
}

#[test]
fn cash_out_and_unknown_words_are_not_in_the_vocabulary() {
    for word in ["cash_out", "surrender", "even_money", "deal", "Hit", ""] {
        assert_eq!(Action::from_word(word), None, "{word}");
    }
}

#[test]
fn the_table_publishes_its_actions_with_keys_labels_and_phases() {
    assert_eq!(
        serde_json::to_value(Action::table_actions()).unwrap_or_default(),
        json!([
            {"id": "hit", "key": "h", "label": "HIT", "phases": ["deciding"]},
            {"id": "stand", "key": "s", "label": "STAND", "phases": ["deciding"]},
            {"id": "double", "key": "d", "label": "DOUBLE", "phases": ["deciding"]},
            {"id": "split", "key": "p", "label": "SPLIT", "phases": ["deciding"]},
            {"id": "insurance", "key": "y", "label": "INSURANCE", "phases": ["deciding"]},
            {"id": "no_insurance", "key": "n", "label": "NO INSURANCE", "phases": ["deciding"]},
        ])
    );
}

#[test]
fn a_two_card_hand_without_a_pair_offers_hit_stand_and_double_on_its_target() {
    let seed = seed_where(|t| t.phase == Phase::Player && t.dealer[0].rank != 1 && !pair(t));
    let mut table = opened(seed);
    let ids = HandIds::dealt(&table);
    let offered = offers(&mut table, &ids);
    let shown: Vec<_> = offered
        .iter()
        .map(|o| (o.action.as_str(), o.target.as_deref(), o.stake))
        .collect();
    assert_eq!(
        shown,
        [
            ("hit", Some("hand-1/1"), None),
            ("stand", Some("hand-1/1"), None),
            ("double", Some("hand-1/1"), Some(MAIN)),
        ],
        "seed {seed}"
    );
}

#[test]
fn a_pair_also_offers_split_for_the_hand_stake() {
    let seed = seed_where(pair);
    let mut table = opened(seed);
    let ids = HandIds::dealt(&table);
    let split = offers(&mut table, &ids)
        .into_iter()
        .find(|o| o.action == "split")
        .unwrap_or_else(|| unreachable!("seed {seed}: no split"));
    assert_eq!(split.target.as_deref(), Some("hand-1/1"));
    assert_eq!(split.stake, Some(MAIN));
    assert_eq!(split.key, 'p');
}

#[test]
fn an_ace_upcard_offers_insurance_and_no_insurance_with_no_target() {
    let seed = seed_where(|t| t.phase == Phase::Insurance);
    let mut table = opened(seed);
    let ids = HandIds::dealt(&table);
    let offered = offers(&mut table, &ids);
    let shown: Vec<_> = offered
        .iter()
        .map(|o| (o.action.as_str(), o.target.as_deref(), o.stake))
        .collect();
    assert_eq!(
        shown,
        [
            ("insurance", None, Some(MAIN / 2)),
            ("no_insurance", None, None)
        ]
    );
}

#[test]
fn no_upcard_but_an_ace_ever_offers_insurance() {
    for seed in 0..300 {
        let mut table = opened(seed);
        let ids = HandIds::dealt(&table);
        let insurance = offers(&mut table, &ids)
            .iter()
            .any(|o| o.action == "insurance");
        assert_eq!(insurance, table.dealer[0].rank == 1, "seed {seed}");
    }
}

#[test]
fn a_decision_the_balance_cannot_fund_is_shown_unavailable_and_the_table_is_untouched() {
    let seed = seed_where(|t| t.phase == Phase::Player && t.dealer[0].rank != 1);
    let mut table = opened(seed);
    table.balance = MAIN - 1;
    let ids = HandIds::dealt(&table);
    let double = offers(&mut table, &ids)
        .into_iter()
        .find(|o| o.action == "double")
        .unwrap_or_else(|| unreachable!("no double"));
    assert!(double.unavailable.is_some(), "{double:?}");
    assert_eq!(
        table.balance,
        MAIN - 1,
        "offers leave the table as they found it"
    );
    assert!(words(&mut table, &ids).contains(&"hit".to_owned()));
}

#[test]
fn a_round_with_no_player_turn_offers_nothing() {
    let seed = seed_where(|t| t.phase == Phase::Dealer);
    let mut table = opened(seed);
    let ids = HandIds::dealt(&table);
    assert!(offers(&mut table, &ids).is_empty());
    let mut betting = Table::new(1);
    assert!(offers(&mut betting, &HandIds::default()).is_empty());
}

#[test]
fn split_hands_keep_their_creation_numbers_in_play_order() {
    let seed = seed_where(pair);
    let mut table = opened(seed);
    let mut ids = HandIds::dealt(&table);
    assert_eq!(ids.target(0, 0).as_deref(), Some("hand-1/1"));
    let (seat, hand) = table.turn.unwrap_or_else(|| unreachable!("turn"));
    table
        .decide(Decision::Split)
        .unwrap_or_else(|e| unreachable!("{e}"));
    ids.split(seat, hand);
    // The crate inserts the new hand after its parent: play order 1, 2.
    assert_eq!(ids.target(0, 0).as_deref(), Some("hand-1/1"));
    assert_eq!(ids.target(0, 1).as_deref(), Some("hand-1/2"));
    assert_eq!(ids.locate("hand-1/2"), Some((0, 1)));
    assert_eq!(ids.locate("hand-1/3"), None);
    assert_eq!(ids.locate("hand-6/1"), None);
    // A split of the first hand again inserts creation 3 between 1 and 2.
    ids.split(0, 0);
    assert_eq!(ids.target(0, 1).as_deref(), Some("hand-1/3"));
    assert_eq!(ids.target(0, 2).as_deref(), Some("hand-1/2"));
}

#[test]
fn the_offer_targets_the_hand_on_its_turn() {
    let seed = seed_where(pair);
    let mut table = opened(seed);
    let mut ids = HandIds::dealt(&table);
    table
        .decide(Decision::Split)
        .unwrap_or_else(|e| unreachable!("{e}"));
    ids.split(0, 0);
    let Some((seat, hand)) = table.turn else {
        return; // split aces stand at once: nothing to offer
    };
    let expected = ids.target(seat, hand);
    for offer in offers(&mut table, &ids) {
        assert_eq!(offer.target, expected, "{offer:?}");
    }
}

// BJ-03: the module's reasons (grill Q103, F11, Q243).

mod reasons {
    use craps_terminal::blackjack::rules::{Card, Decision, Hand, Phase, Settlement, Table};
    use edge_table_server::games::blackjack::offers::{offers, reason, HandIds};

    const STAKE: i64 = 100;

    fn hand(cards: &[(u8, u8)], from_split: bool) -> Hand {
        Hand {
            cards: cards
                .iter()
                .map(|&(rank, suit)| Card { rank, suit })
                .collect(),
            stake: STAKE,
            stood: false,
            from_split,
            cash_out_gross: None,
        }
    }

    /// A table on spot 1's hand `on` of `hands`, with `balance` to spend.
    fn deciding(hands: Vec<Hand>, on: usize, balance: i64) -> Table {
        let mut table = Table::new(0);
        table.dealer = vec![Card { rank: 9, suit: 0 }, Card { rank: 5, suit: 1 }];
        table.seats[0].stakes = [STAKE, 0, 0];
        table.seats[0].hands = hands;
        table.phase = Phase::Player;
        table.turn = Some((0, on));
        table.balance = balance;
        table
    }

    const DECISIONS: [Decision; 6] = [
        Decision::Hit,
        Decision::Stand,
        Decision::Double,
        Decision::Split,
        Decision::Insure,
        Decision::DeclineInsurance,
    ];

    /// F11: all rank combinations at two and three cards, every focused hand up to
    /// four, both split flags, both double-after-split settings and funding boundaries.
    #[test]
    fn the_reason_is_absent_exactly_when_the_crate_allows_the_decision() {
        let mut checked = 0;
        let mut table = deciding(vec![hand(&[(1, 0), (1, 1)], false)], 0, 0);
        for first in 1..=13 {
            for second in 1..=13 {
                for third in std::iter::once(None).chain((1..=13).map(Some)) {
                    let mut cards = vec![(first, 0), (second, 1)];
                    cards.extend(third.map(|rank| (rank, 2)));
                    for count in 1..=4 {
                        for from_split in [false, true] {
                            table.seats[0].hands =
                                (0..count).map(|_| hand(&cards, from_split)).collect();
                            for double_after_split in [false, true] {
                                table.double_after_split = double_after_split;
                                for balance in [0, 50, STAKE - 1, STAKE, STAKE + 1, 100_000] {
                                    table.balance = balance;
                                    for on in 0..count {
                                        table.turn = Some((0, on));
                                        for decision in DECISIONS {
                                            let allowed = table.can_decide(decision).is_ok();
                                            let why = reason(&table, decision, None);
                                            assert_eq!(
                                                why.is_none(),
                                                allowed,
                                                "{decision:?} {cards:?} x{count} on {on} with {balance}, split={from_split}, DAS={double_after_split}: {why:?}"
                                            );
                                            checked += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(checked > 1_000_000);
    }

    /// Insurance is one whole-table offer, including its decline alternative and
    /// the exact balance threshold across every non-empty subset of the five spots.
    #[test]
    fn insurance_reasons_match_the_crate_for_every_spot_subset_and_funding_boundary() {
        let mut table = deciding(vec![hand(&[(8, 0), (8, 1)], false)], 0, 0);
        table.phase = Phase::Insurance;
        table.turn = None;
        table.dealer[0] = Card { rank: 1, suit: 0 };
        for mask in 1..32 {
            for stake in [50, 100, 150] {
                for (spot, seat) in table.seats.iter_mut().enumerate() {
                    seat.stakes = [if mask & (1 << spot) != 0 { stake } else { 0 }, 0, 0];
                }
                let total: i64 = table.seats.iter().map(|seat| seat.stakes[0] / 2).sum();
                for balance in [0, total - 1, total, total + 1] {
                    table.balance = balance;
                    for decision in DECISIONS {
                        assert_eq!(
                            reason(&table, decision, None).is_none(),
                            table.can_decide(decision).is_ok(),
                            "{decision:?}: spots={mask}, stake={stake}, balance={balance}"
                        );
                    }
                    assert_eq!(reason(&table, Decision::DeclineInsurance, None), None);
                }
            }
        }
    }

    #[test]
    fn the_reasons_are_worded_in_q103s_order() {
        let say = |table: &Table, decision| reason(table, decision, None).unwrap_or_default();
        let three = deciding(vec![hand(&[(5, 0), (3, 1), (2, 2)], false)], 0, 0);
        assert_eq!(say(&three, Decision::Double), "Double needs two cards");
        assert_eq!(
            say(&three, Decision::Split),
            "Split needs two cards of the same value"
        );
        let mixed = deciding(vec![hand(&[(5, 0), (3, 1)], false)], 0, 1_000);
        assert_eq!(
            say(&mixed, Decision::Split),
            "Split needs two cards of the same value"
        );
        let tens = deciding(vec![hand(&[(10, 0), (13, 1)], false)], 0, 1_000);
        assert_eq!(
            reason(&tens, Decision::Split, None),
            None,
            "ten-valued cards pair"
        );
        let four = deciding(
            (0..4).map(|_| hand(&[(8, 0), (8, 1)], true)).collect(),
            0,
            1_000,
        );
        assert_eq!(
            say(&four, Decision::Split),
            "A spot holds at most four hands"
        );
        let short = deciding(vec![hand(&[(8, 0), (8, 1)], false)], 0, 50);
        assert_eq!(say(&short, Decision::Split), "Needs 1.00; available 0.50");
        assert_eq!(say(&short, Decision::Double), "Needs 1.00; available 0.50");
        // The economy's room, when the crate allows the decision.
        let rich = deciding(vec![hand(&[(8, 0), (8, 1)], false)], 0, 1_000);
        assert_eq!(
            reason(&rich, Decision::Double, Some(50)).unwrap_or_default(),
            "The economy's priced room is 0.50"
        );
        assert_eq!(reason(&rich, Decision::Double, Some(100)), None);
    }

    #[test]
    fn insurance_names_its_shortfall() {
        let mut table = deciding(vec![hand(&[(8, 0), (8, 1)], false)], 0, 0);
        table.seats[2].stakes = [300, 0, 0];
        table.seats[2].hands = vec![hand(&[(9, 0), (9, 1)], false)];
        table.phase = Phase::Insurance;
        table.turn = None;
        table.dealer[0] = Card { rank: 1, suit: 0 };
        table.balance = 100;
        // ⌊1.00 / 2⌋ + ⌊3.00 / 2⌋ = 2.00.
        assert_eq!(
            reason(&table, Decision::Insure, None).unwrap_or_default(),
            "Insurance needs 2.00; available 1.00"
        );
        table.balance = 200;
        assert_eq!(reason(&table, Decision::Insure, None), None);
    }

    /// Q243: a shortfall a pending side win would have covered says why it did not.
    #[test]
    fn a_shortfall_a_pending_side_win_covers_says_side_wins_pay_at_settlement() {
        let mut table = deciding(vec![hand(&[(8, 0), (8, 0)], false)], 0, 50);
        table.settlements.push(Settlement {
            seat: 0,
            hand: None,
            label: "Perfect Pairs".into(),
            stake: 100,
            gross: 2_600,
            net: 2_500,
        });
        assert_eq!(
            reason(&table, Decision::Split, None).unwrap_or_default(),
            "Needs 1.00; available 0.50 · side-bet wins are paid at settlement"
        );
        table.settlements[0].gross = 0;
        assert_eq!(
            reason(&table, Decision::Split, None).unwrap_or_default(),
            "Needs 1.00; available 0.50"
        );
    }

    #[test]
    fn pending_side_wins_explain_insurance_and_double_only_when_they_cover_the_shortfall() {
        let mut table = deciding(vec![hand(&[(8, 0), (8, 1)], false)], 0, 50);
        let settlement = |label: &str, gross, hand| Settlement {
            seat: 0,
            hand,
            label: label.into(),
            stake: 50,
            gross,
            net: gross - 50,
        };
        // A Main payout and insurance are not pending side-bet winnings.
        table.settlements = vec![
            settlement("Win", 1_000, Some(0)),
            settlement("Insurance", 1_000, None),
            settlement("Perfect Pairs", 0, None),
        ];
        assert_eq!(
            reason(&table, Decision::Double, None).unwrap_or_default(),
            "Needs 1.00; available 0.50"
        );
        table
            .settlements
            .push(settlement("Perfect Pairs", 25, None));
        assert_eq!(
            reason(&table, Decision::Double, None).unwrap_or_default(),
            "Needs 1.00; available 0.50"
        );
        table.settlements.push(settlement("21+3", 25, None));
        assert_eq!(
            reason(&table, Decision::Double, None).unwrap_or_default(),
            "Needs 1.00; available 0.50 · side-bet wins are paid at settlement"
        );
        table.phase = Phase::Insurance;
        table.turn = None;
        table.dealer[0] = Card { rank: 1, suit: 0 };
        table.balance = 0;
        assert_eq!(
            reason(&table, Decision::Insure, None).unwrap_or_default(),
            "Insurance needs 0.50; available 0.00 · side-bet wins are paid at settlement"
        );
        table.balance = 50;
        assert_eq!(reason(&table, Decision::Insure, None), None);
        assert_eq!(reason(&table, Decision::DeclineInsurance, None), None);
    }

    #[test]
    fn published_funding_reasons_and_stakes_match_the_native_decision() {
        use craps_terminal::blackjack::economy::contingent;
        for phase in [Phase::Player, Phase::Insurance] {
            for balance in [0, STAKE / 2 - 1, STAKE / 2, STAKE - 1, STAKE] {
                let mut table = deciding(vec![hand(&[(8, 0), (8, 1)], false)], 0, balance);
                table.phase = phase;
                if phase == Phase::Insurance {
                    table.turn = None;
                    table.dealer[0] = Card { rank: 1, suit: 0 };
                }
                let ids = HandIds::dealt(&table);
                for offer in offers(&mut table, &ids) {
                    let action = super::Action::from_word(&offer.action)
                        .unwrap_or_else(|| unreachable!("a known action"));
                    assert_eq!(offer.unavailable, reason(&table, action.decision(), None));
                    assert_eq!(
                        offer.stake,
                        contingent(&table, action.decision()).map(|(stake, _)| stake)
                    );
                }
                assert_eq!(
                    table.balance, balance,
                    "offers must leave funding unchanged"
                );
            }
        }
    }
}
