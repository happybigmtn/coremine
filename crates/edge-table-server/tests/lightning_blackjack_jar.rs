//! LJ-15, the jar property (critic F1): the jar the table shows for a hand is computed by the
//! module's one helper ([`jar`], glue around the rule crate's private `economy::category`
//! until CR-LJ2 makes it public). Over 100,000 seeded hands played by the rule crate's own
//! table, the jar shown for every winning hand's final cards equals `winning_category` of
//! the real settlement of that hand alone, so the helper cannot drift from the rule; a split
//! 21 shows the 21 jar, never Natural (`craps_terminal::blackjack::rules`, `hand_result`;
//! guide G12).
use craps_terminal::blackjack::{
    economy::winning_category,
    rules::{score, Bet, Decision, Phase, Settlement, Table},
};
use edge_table_server::games::lightning_blackjack::{
    book,
    round::{dealer_flags, jar},
};

const HANDS: usize = 100_000;
const TABLES: u64 = 10;
/// The jars, by index: 17 or less, 18, 19, 20, 21, Natural (`OFFER_SETS`' columns).
const TWENTY_ONE: usize = 4;
const NATURAL: usize = 5;

fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

/// A seeded choice for the player's decisions (xorshift64*), so the hands cover insurance,
/// doubles and splits, not only the crate's dealt openings.
struct Chooser(u64);

impl Chooser {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % bound
    }

    /// One of the decisions the table allows now: a split whenever offered (they are the
    /// rare case the property guards), otherwise double, hit or stand.
    fn decision(&mut self, table: &Table) -> Decision {
        if table.phase == Phase::Insurance {
            return if self.below(2) == 0 {
                Decision::Insure
            } else {
                Decision::DeclineInsurance
            };
        }
        if table.can_decide(Decision::Split).is_ok() && self.below(4) != 0 {
            return Decision::Split;
        }
        let total = table.turn.map_or(0, |(seat, hand)| {
            score(&table.seats[seat].hands[hand].cards).0
        });
        if table.can_decide(Decision::Double).is_ok() && self.below(5) == 0 {
            return Decision::Double;
        }
        let hit = match total {
            0..=11 => true,
            12..=16 => self.below(2) == 0,
            _ => self.below(8) == 0,
        };
        if hit {
            Decision::Hit
        } else {
            Decision::Stand
        }
    }
}

#[derive(Default, Debug)]
struct Seen {
    winning: usize,
    naturals: usize,
    split_twenty_ones: usize,
    split_wins: usize,
    doubled_wins: usize,
    by_jar: [usize; 6],
}

/// The winning hands' settlements of a finished round with their hand index: those the rule
/// crate gives a jar.
fn winners<'a>(
    results: &'a [Settlement],
    table: &'a Table,
) -> impl Iterator<Item = (usize, &'a Settlement)> {
    results.iter().filter_map(|result| {
        let hand = result.hand?;
        winning_category(std::slice::from_ref(result), table).map(|_| (hand, result))
    })
}

#[test]
fn the_jar_shown_for_every_winning_hand_equals_the_category_of_its_real_settlement() {
    let mut seen = Seen::default();
    let mut chooser = Chooser(0x15f1_ad00_0000_0001);
    for seed in 0..TABLES {
        let (mut table, _) = book::configured(seed);
        for _ in 0..HANDS / usize::try_from(TABLES).unwrap_or(1) {
            table.balance = 1_000_000_000;
            must(table.place(0, Bet::Main, 100));
            must(table.deal());
            must(table.reveal_opening());
            while matches!(table.phase, Phase::Insurance | Phase::Player) {
                let decision = chooser.decision(&table);
                must(table.decide(decision));
            }
            must(table.complete_dealer());
            let results = table
                .projected_settlements()
                .unwrap_or_else(|| unreachable!("a completed hand has its settlements"));
            for (index, result) in winners(&results, &table) {
                let hand = &table.seats[result.seat].hands[index];
                let real = winning_category(std::slice::from_ref(result), &table);
                let shown = jar(&table, index, hand.cards.len());
                assert_eq!(
                    shown, real,
                    "table {seed}, round {}: hand {index} {:?} ({}) shows jar {shown:?}",
                    table.round, hand.cards, result.label
                );
                let category = real.unwrap_or_else(|| unreachable!("a winning hand has a jar"));
                seen.winning += 1;
                seen.by_jar[category] += 1;
                seen.naturals += usize::from(category == NATURAL);
                seen.split_wins += usize::from(hand.from_split);
                seen.doubled_wins += usize::from(result.stake == 200);
                if hand.from_split && hand.cards.len() == 2 && score(&hand.cards).0 == 21 {
                    assert_eq!(shown, Some(TWENTY_ONE), "a split 21 is not Natural");
                    seen.split_twenty_ones += 1;
                }
            }
            must(table.settle());
        }
    }
    // The campaign reaches every jar and the cases the helper's glue exists for.
    assert!(seen.winning > HANDS / 3, "{}", seen.winning);
    assert!(
        seen.by_jar.iter().all(|count| *count > 100),
        "{:?}",
        seen.by_jar
    );
    assert!(seen.naturals > 1_000, "{}", seen.naturals);
    assert!(seen.split_wins > 1_000, "{}", seen.split_wins);
    assert!(seen.split_twenty_ones > 100, "{}", seen.split_twenty_ones);
    assert!(seen.doubled_wins > 1_000, "{}", seen.doubled_wins);
    if let Ok(dir) = std::env::var("EDGE_EVIDENCE_DIR") {
        let path = std::path::Path::new(&dir).join("jar-property.txt");
        must(std::fs::write(path, format!("{HANDS} hands: {seen:?}\n")));
    }
}

/// The dealer's displayed `natural` and `bust` are the crate's settlement's (LJ-02 review
/// leftover): worked examples, one per case the rule distinguishes.
#[test]
fn the_dealer_flags_shown_are_the_rule_crates() {
    use craps_terminal::blackjack::rules::Card;
    let dealer = |ranks: &[u8]| {
        let mut table = Table::new(0);
        table.dealer = ranks.iter().map(|&rank| Card { rank, suit: 0 }).collect();
        dealer_flags(&table)
    };
    // (natural, bust)
    assert_eq!(dealer(&[1, 13]), (true, false), "ace and king");
    assert_eq!(dealer(&[10, 1]), (true, false), "ten and ace");
    assert_eq!(
        dealer(&[7, 7, 7]),
        (false, false),
        "a three-card 21 is not natural"
    );
    assert_eq!(dealer(&[10, 6, 10]), (false, true), "26");
    assert_eq!(dealer(&[10, 2, 10]), (false, true), "22");
    assert_eq!(dealer(&[10, 7]), (false, false), "17");
    assert_eq!(
        dealer(&[10, 5]),
        (false, false),
        "15, stood after every hand bust"
    );
    assert_eq!(dealer(&[1, 1, 9]), (false, false), "soft 21 of three");
}
