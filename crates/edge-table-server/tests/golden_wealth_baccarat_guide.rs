//! The guide's worked example (GW-12; grill Q156, Q17) priced by the rule crate the server
//! settles with. `web/src/games/golden-wealth-baccarat/guide/worked.json` is the one source
//! of the guide's numbers: this test deals its coup, settles its book through the crate's
//! `settle_book` on Touchstone's `RULES`, and asserts the crate returns exactly what the guide
//! prints (Banker 1 with a ×3 hallmark returns 3.95, net +2.75; a ×2 hallmark on the losing
//! Player returns 0, net −1.20). The vitest side asserts the guide's copy carries these numbers.
use craps_terminal::baccarat::rules::{deal, score, Card, Winner};
use craps_terminal::golden_wealth_baccarat::rules::{settle_book, Bet, GoldenCard, Round, RULES};
use serde_json::Value;
use std::collections::BTreeMap;

fn worked() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/src/games/golden-wealth-baccarat/guide/worked.json"
    );
    let text = std::fs::read_to_string(path).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

fn int(value: &Value, path: &str) -> i64 {
    value
        .pointer(path)
        .and_then(Value::as_i64)
        .unwrap_or(i64::MIN)
}

fn card(value: &Value) -> Card {
    let field = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_u64)
            .and_then(|n| u8::try_from(n).ok())
            .unwrap_or(u8::MAX)
    };
    Card {
        rank: field("rank"),
        suit: field("suit"),
    }
}

fn cards(value: &Value, path: &str) -> Vec<Card> {
    value
        .pointer(path)
        .and_then(Value::as_array)
        .map(|list| list.iter().map(card).collect())
        .unwrap_or_default()
}

/// The guide's coup: its cards dealt in shoe order under the third-card rules, and its five
/// assay cards.
fn round(worked: &Value) -> Result<Round, String> {
    let shoe = cards(worked, "/coup/shoe_order");
    let hand = deal(&mut shoe.into_iter())?;
    let lightning = worked
        .pointer("/coup/assay")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|entry| GoldenCard {
                    card: card(entry),
                    multiplier: u16::try_from(int(entry, "/mark")).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Round { hand, lightning })
}

#[test]
fn the_guides_coup_is_a_real_coup_banker_over_player() {
    let worked = worked();
    assert!(!worked.is_null(), "worked.json is missing or not JSON");
    let dealt = round(&worked);
    assert_eq!(dealt.as_ref().err(), None, "the guide's coup must deal");
    let Ok(round) = dealt else { return };
    assert_eq!(RULES.validate_round(&round), Ok(()));
    assert_eq!(round.hand.winner, Winner::Banker);
    assert_eq!(round.hand.player, cards(&worked, "/coup/player"));
    assert_eq!(round.hand.banker, cards(&worked, "/coup/banker"));
    assert_eq!(round.lightning.len(), 5);
    assert_eq!(round.multiplier(Bet::Banker), int(&worked, "/banker/mark"));
    assert_eq!(round.multiplier(Bet::Player), int(&worked, "/player/mark"));
}

#[test]
fn the_crate_settles_the_guides_book_to_the_guides_numbers() {
    let worked = worked();
    let dealt = round(&worked);
    assert_eq!(dealt.as_ref().err(), None, "the guide's coup must deal");
    let Ok(round) = dealt else { return };
    let stake = int(&worked, "/stake");
    let book = BTreeMap::from([(Bet::Banker, stake), (Bet::Player, stake)]);
    let settled = settle_book(&book, &round);
    assert_eq!(
        settled.as_ref().err(),
        None,
        "the crate must settle the guide's book"
    );
    let settled = settled.unwrap_or_default();
    let row = |bet: Bet| {
        settled
            .iter()
            .find(|s| s.bet == bet)
            .map(|s| (s.stake, s.fee, s.multiplier, s.gross, s.net))
    };
    let fee = int(&worked, "/fee");
    assert_eq!(fee, RULES.fee(stake));
    assert_eq!(
        row(Bet::Banker),
        Some((
            stake,
            fee,
            int(&worked, "/banker/mark"),
            int(&worked, "/banker/returned"),
            int(&worked, "/banker/net"),
        ))
    );
    assert_eq!(
        row(Bet::Player),
        Some((
            stake,
            fee,
            int(&worked, "/player/mark"),
            int(&worked, "/player/returned"),
            int(&worked, "/player/net"),
        ))
    );
    // The Banker return splits as the guide says: mark × stake of profit, plus 95% of principal.
    assert_eq!(
        int(&worked, "/banker/profit") + int(&worked, "/banker/principal"),
        int(&worked, "/banker/returned")
    );
    assert_eq!(
        int(&worked, "/banker/principal"),
        stake * RULES.banker_principal_percent / 100
    );
}

/// The guide's numbers, as literals independent of the JSON: a crate change that moves them
/// fails here, not only on the JSON round trip (grill Q156).
#[test]
fn the_guides_numbers_are_the_observed_coups() {
    let worked = worked();
    // The crate counts in hundredths of a unit (its 1-unit chip is 100).
    assert_eq!(int(&worked, "/per_unit"), 100);
    assert_eq!(RULES.chips.first(), Some(&100));
    assert_eq!(int(&worked, "/stake"), 100);
    assert_eq!(int(&worked, "/fee"), 20);
    assert_eq!(int(&worked, "/banker/returned"), 395);
    assert_eq!(int(&worked, "/banker/net"), 275);
    assert_eq!(int(&worked, "/player/returned"), 0);
    assert_eq!(int(&worked, "/player/net"), -120);
}

/// The guide's second coup (Codex review of 4953221c; grill Q-H6): a Pair wins whichever hand
/// wins, and a hallmark on that hand's first two cards boosts it. Player 4♠ 4♥ (8) loses to
/// Banker 4♦ 5♣ (9) with 4♠ marked ×2: the Player stake returns 0, but the Player Pair wins at
/// ×2. `worked.json`'s `pair_coup` carries the numbers the guide and notes print.
#[test]
fn a_hallmark_on_the_losing_hand_pays_its_winning_pair() {
    let worked = worked();
    let pair = worked.get("pair_coup").cloned().unwrap_or(Value::Null);
    assert!(!pair.is_null(), "worked.json has no pair_coup");
    let dealt = round(&pair);
    assert_eq!(dealt.as_ref().err(), None, "the pair coup must deal");
    let Ok(round) = dealt else { return };
    assert_eq!(RULES.validate_round(&round), Ok(()));
    assert_eq!(round.hand.winner, Winner::Banker);
    assert_eq!(round.hand.player, cards(&pair, "/coup/player"));
    assert_eq!(round.hand.banker, cards(&pair, "/coup/banker"));
    assert_eq!(
        (score(&round.hand.player), score(&round.hand.banker)),
        (8, 9)
    );
    assert_eq!(
        (
            int(&pair, "/coup/totals/player"),
            int(&pair, "/coup/totals/banker")
        ),
        (8, 9)
    );
    assert_eq!(round.multiplier(Bet::Player), int(&pair, "/player/mark"));
    assert_eq!(
        round.multiplier(Bet::PlayerPair),
        int(&pair, "/player_pair/mark")
    );

    let stake = int(&worked, "/stake");
    let book = BTreeMap::from([(Bet::Player, stake), (Bet::PlayerPair, stake)]);
    let settled = settle_book(&book, &round).unwrap_or_default();
    let row = |bet: Bet| {
        settled
            .iter()
            .find(|s| s.bet == bet)
            .map(|s| (s.multiplier, s.gross, s.net))
    };
    let expect = |name: &str| {
        Some((
            int(&pair, &format!("/{name}/mark")),
            int(&pair, &format!("/{name}/returned")),
            int(&pair, &format!("/{name}/net")),
        ))
    };
    assert_eq!(row(Bet::Player), expect("player"));
    assert_eq!(row(Bet::PlayerPair), expect("player_pair"));
    // The Pair's return: mark × 9 × stake of profit, plus its stake back.
    assert_eq!(
        int(&pair, "/player_pair/profit") + stake,
        int(&pair, "/player_pair/returned")
    );
    // Independent literals (grill Q156): ×2 on a lost Player returns 0, net −1.20; ×2 on the
    // winning Player Pair returns 19.00, net +17.80.
    assert_eq!(expect("player"), Some((2, 0, -120)));
    assert_eq!(expect("player_pair"), Some((2, 1900, 1780)));
    assert_eq!(int(&pair, "/player_pair/profit"), 1800);
}
