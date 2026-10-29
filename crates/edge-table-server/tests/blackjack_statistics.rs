//! BJ-18: Blackjack's statistics reducer, the hole-safe rule and the favourite's description.
//! Worked examples first, then fixture histories built by playing the crate (the six terminal
//! fixtures, seeded sessions and edge histories), each checked against an independent per-round
//! tally read from the crate's own settlements, and the golden artifact the browser reads.
use edge_table_server::games::blackjack::statistics::{statistics, PublicRound};
use serde_json::{json, Value};
use std::fmt::Write as _;

/// One settled round, written by hand: spot 1 stands on 19 against the dealer's 17 (a win),
/// spot 2 busts; PAIRS on spot 1 misses.
fn worked_round() -> Value {
    json!({
        "dealer": {"cards": ["10S", "7H"], "total": 17, "bust": false, "natural": false},
        "hands": [
            {"id": "hand-1/1", "result": "WIN", "total": 19, "stake": 100, "doubled": false, "from_split": false},
            {"id": "hand-2/1", "result": "BUST", "total": 24, "stake": 100, "doubled": false, "from_split": false}
        ],
        "sides": [{"target": "hand-1.perfect-pairs", "stake": 50, "category": null, "gross": 0}],
        "insurance": [],
        "gross": 200,
        "net": -50,
        "extra": "the module's outcome carries more fields"
    })
}

fn read(value: Value) -> Result<PublicRound, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

#[test]
fn a_settled_round_reads_with_extra_fields_ignored() {
    assert!(read(worked_round()).is_ok());
}

#[test]
fn an_unturned_hole_card_does_not_read() {
    let mut round = worked_round();
    round["dealer"]["cards"] = json!(["10S", null]);
    assert!(
        read(round).is_err(),
        "a null dealer card is a round in progress"
    );
}

#[test]
fn a_single_dealer_card_does_not_read() {
    let mut round = worked_round();
    round["dealer"]["cards"] = json!(["10S"]);
    assert!(
        read(round).is_err(),
        "a dealer with one card has not turned the hole card"
    );
}

#[test]
fn the_worked_round_counts_by_hand() {
    let round = read(worked_round()).unwrap_or_else(|e| unreachable!("{e}"));
    let stats = serde_json::to_value(statistics(&[round])).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(stats["rounds"], 1);
    assert_eq!(stats["hands"], 2);
    assert_eq!(
        stats["results"],
        json!({"natural": 0, "won": 1, "pushed": 0, "bust": 1, "lost": 0})
    );
    assert_eq!(stats["dealer"]["totals"]["17"], 1);
    assert_eq!(stats["dealer"]["up_cards"]["10"], 1);
    assert_eq!(stats["pairs"]["placed"], 1);
    assert_eq!(stats["pairs"]["hit"], 0);
    assert_eq!(
        stats["money"],
        json!({"staked": 250, "gross": 200, "net": -50})
    );
}

// ---------------------------------------------------------------------------------------------
// Fixture histories: rounds played on the crate, projected to their public outcome.
// ---------------------------------------------------------------------------------------------

mod play {
    use craps_terminal::blackjack::{
        capture::CaptureFixture,
        rules::{perfect_pairs, score, twenty_one_three, Bet, Card, Decision, Phase, Table, SEATS},
    };
    use edge_table_server::games::blackjack::statistics::{category, Family};
    use serde_json::{json, Value};

    /// A card's label as the outcome writes it: rank (`A`, `2`…`10`, `J`, `Q`, `K`) and suit
    /// letter.
    pub fn label(card: Card) -> String {
        let rank = match card.rank {
            1 => "A".to_owned(),
            11 => "J".to_owned(),
            12 => "Q".to_owned(),
            13 => "K".to_owned(),
            n => n.to_string(),
        };
        format!("{rank}{}", ["C", "D", "H", "S"][usize::from(card.suit)])
    }

    /// What one round counts, read from the crate's own settlements, scoring and the decisions
    /// taken, never from the projected outcome: the independent fold the reducer must equal.
    #[derive(Clone, Debug, Default)]
    pub struct Tally {
        pub hands: u32,
        pub natural: u32,
        pub won: u32,
        pub pushed: u32,
        pub bust: u32,
        pub lost: u32,
        pub dealer_total: &'static str,
        pub up_card: &'static str,
        pub doubles: [u32; 4],
        pub splits: [u32; 5],
        pub pairs: (u32, u32, Vec<&'static str>),
        pub trio: (u32, u32, Vec<&'static str>),
        pub insurance: (u32, u32, i64, i64),
        pub money: (i64, i64, i64),
    }

    /// The crate-scored dealer bucket: natural, bust, 17…21, or no draw needed below 17.
    fn dealer_bucket(cards: &[Card]) -> &'static str {
        let total = score(cards).0;
        if cards.len() == 2 && total == 21 {
            return "natural";
        }
        match total {
            22.. => "bust",
            17 => "17",
            18 => "18",
            19 => "19",
            20 => "20",
            21 => "21",
            _ => "under-17",
        }
    }

    const UP: [&str; 10] = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
    /// The test's own reading of the crate's side multipliers (rules.rs `perfect_pairs`,
    /// `twenty_one_three`).
    fn pairs_word(m: i64) -> Option<&'static str> {
        match m {
            6 => Some("mixed"),
            12 => Some("coloured"),
            25 => Some("perfect"),
            _ => None,
        }
    }
    fn trio_word(m: i64) -> Option<&'static str> {
        match m {
            5 => Some("flush"),
            10 => Some("straight"),
            30 => Some("three-of-a-kind"),
            40 => Some("straight-flush"),
            100 => Some("suited-three-of-a-kind"),
            _ => None,
        }
    }

    /// A table being played, with each spot's hands' creation numbers and doubles (ADR 0001).
    pub struct Session {
        pub table: Table,
        ids: [Vec<(u8, bool)>; SEATS],
        next: [u8; SEATS],
        insurance_offers: u32,
        decisions: Vec<(usize, Decision)>,
        openings: [Option<[Card; 2]>; SEATS],
    }

    pub type Book = Vec<(usize, Bet, i64)>;

    impl Session {
        pub fn new(table: Table) -> Self {
            Self {
                table,
                ids: Default::default(),
                next: [2; SEATS],
                insurance_offers: 0,
                decisions: vec![],
                openings: [None; SEATS],
            }
        }

        /// The fixed policy, chosen only from what `can_decide` allows: split 8s and aces,
        /// double 10 and 11, hit under 17, stand otherwise; insurance on every third offer.
        pub fn policy(&mut self) -> Decision {
            let t = &self.table;
            if t.phase == Phase::Insurance {
                self.insurance_offers += 1;
                return if self.insurance_offers.is_multiple_of(3)
                    && t.can_decide(Decision::Insure).is_ok()
                {
                    Decision::Insure
                } else {
                    Decision::DeclineInsurance
                };
            }
            let Some((s, h)) = t.turn else {
                return Decision::Stand;
            };
            let hand = &t.seats[s].hands[h];
            let total = score(&hand.cards).0;
            let pair = hand.cards.len() == 2 && hand.cards[0].rank == hand.cards[1].rank;
            if pair && matches!(hand.cards[0].rank, 1 | 8) && t.can_decide(Decision::Split).is_ok()
            {
                Decision::Split
            } else if matches!(total, 10 | 11) && t.can_decide(Decision::Double).is_ok() {
                Decision::Double
            } else if total < 17 {
                Decision::Hit
            } else {
                Decision::Stand
            }
        }

        /// Plays one round of `book`, deciding with `decide`, and returns its public outcome
        /// and the independent tally.
        pub fn round(
            &mut self,
            book: &Book,
            decide: &mut dyn FnMut(&mut Self) -> Option<Decision>,
        ) -> Result<(Value, Tally), String> {
            for (seat, bet, amount) in book {
                self.table.place(*seat, *bet, *amount)?;
            }
            self.deal()?;
            loop {
                match self.table.phase {
                    Phase::Insurance | Phase::Player => {
                        let d = decide(self).ok_or("no recorded decision left")?;
                        self.decide(d)?;
                    }
                    Phase::Dealer => {
                        self.table.complete_dealer()?;
                        self.table.settle()?;
                        return Ok((self.outcome(), self.tally()));
                    }
                    phase => return Err(format!("unexpected phase {phase:?}")),
                }
            }
        }

        pub fn deal(&mut self) -> Result<(), String> {
            self.table.deal()?;
            self.decisions.clear();
            for s in 0..SEATS {
                let hands = &self.table.seats[s].hands;
                self.ids[s] = if hands.is_empty() {
                    vec![]
                } else {
                    vec![(1, false)]
                };
                self.next[s] = 2;
                self.openings[s] = hands.first().map(|h| [h.cards[0], h.cards[1]]);
            }
            self.table.reveal_opening()
        }

        pub fn decide(&mut self, d: Decision) -> Result<(), String> {
            let turn = self.table.turn;
            let player = self.table.phase == Phase::Player;
            self.table.decide(d)?;
            if let (true, Some((s, h))) = (player, turn) {
                self.decisions.push((s, d));
                match d {
                    Decision::Split => {
                        self.ids[s].insert(h + 1, (self.next[s], false));
                        self.next[s] += 1;
                    }
                    Decision::Double => self.ids[s][h].1 = true,
                    _ => {}
                }
            }
            Ok(())
        }

        /// The settled round's public outcome, projected from the crate's settlements (test
        /// code BJ-13 replaces with the module's outcome; it reads results, decides none).
        pub fn outcome(&self) -> Value {
            let t = &self.table;
            let total = score(&t.dealer).0;
            let mut hands = vec![];
            let mut sides = vec![];
            let mut insurance = vec![];
            for st in &t.settlements {
                let spot = st.seat + 1;
                match (st.hand, st.label.as_str()) {
                    (Some(h), result) => {
                        let hand = &t.seats[st.seat].hands[h];
                        let (creation, doubled) = self.ids[st.seat][h];
                        hands.push(json!({
                            "id": format!("hand-{spot}/{creation}"),
                            "result": result,
                            "total": score(&hand.cards).0,
                            "stake": st.stake,
                            "doubled": doubled,
                            "from_split": hand.from_split,
                        }));
                    }
                    (None, "Insurance") => insurance.push(json!({
                        "spot": format!("hand-{spot}"), "stake": st.stake, "gross": st.gross,
                    })),
                    (None, side) => {
                        let (family, suffix) = if side == Bet::PerfectPairs.name() {
                            (Family::Pairs, "perfect-pairs")
                        } else {
                            (Family::Trio, "21-plus-3")
                        };
                        let multiplier = if st.gross > 0 {
                            st.gross / st.stake - 1
                        } else {
                            0
                        };
                        sides.push(json!({
                            "target": format!("hand-{spot}.{suffix}"),
                            "stake": st.stake,
                            "category": category(family, multiplier),
                            "gross": st.gross,
                        }));
                    }
                }
            }
            json!({
                "dealer": {
                    "cards": t.dealer.iter().map(|c| label(*c)).collect::<Vec<_>>(),
                    "total": total,
                    "bust": total > 21,
                    "natural": t.dealer.len() == 2 && total == 21,
                },
                "hands": hands,
                "sides": sides,
                "insurance": insurance,
                "gross": t.last_gross,
                "net": t.last_net,
            })
        }

        pub fn tally(&self) -> Tally {
            let t = &self.table;
            let mut y = Tally {
                dealer_total: dealer_bucket(&t.dealer),
                up_card: UP[usize::from(t.dealer[0].rank.min(10) - 1)],
                ..Tally::default()
            };
            let class = |label: &str| match label {
                "WIN" | "BLACKJACK" => 0,
                "PUSH" => 1,
                _ => 2,
            };
            for st in &t.settlements {
                y.money.0 += st.stake;
                y.money.1 += st.gross;
                y.money.2 += st.net;
                match (st.hand, st.label.as_str()) {
                    (Some(h), label) => {
                        y.hands += 1;
                        match label {
                            "BLACKJACK" => y.natural += 1,
                            "WIN" => y.won += 1,
                            "PUSH" => y.pushed += 1,
                            "BUST" => y.bust += 1,
                            _ => y.lost += 1,
                        }
                        if self.ids[st.seat][h].1 {
                            y.doubles[0] += 1;
                            y.doubles[1 + class(label)] += 1;
                        }
                        if t.seats[st.seat].hands[h].from_split {
                            y.splits[1] += 1;
                            y.splits[2 + class(label)] += 1;
                        }
                    }
                    (None, "Insurance") => {
                        y.insurance.0 += 1;
                        y.insurance.1 += u32::from(st.gross > 0);
                        y.insurance.2 += st.stake;
                        y.insurance.3 += st.gross;
                    }
                    (None, side) => {
                        let opening = self.openings[st.seat].unwrap_or_else(|| unreachable!());
                        if side == Bet::PerfectPairs.name() {
                            y.pairs.0 += 1;
                            if let Some(w) = pairs_word(perfect_pairs(&opening)) {
                                y.pairs.1 += 1;
                                y.pairs.2.push(w);
                            }
                        } else {
                            y.trio.0 += 1;
                            if let Some(w) =
                                trio_word(twenty_one_three([opening[0], opening[1], t.dealer[0]]))
                            {
                                y.trio.1 += 1;
                                y.trio.2.push(w);
                            }
                        }
                    }
                }
            }
            y.splits[0] = u32::try_from(
                self.decisions
                    .iter()
                    .filter(|(_, d)| *d == Decision::Split)
                    .count(),
            )
            .unwrap_or(u32::MAX);
            y
        }
    }

    /// The expected figures for a window: the per-round tallies summed, count by count.
    pub fn expected(tallies: &[Tally]) -> Value {
        let mut totals: serde_json::Map<String, Value> = super::DEALER_KEYS
            .iter()
            .map(|k| ((*k).to_owned(), json!(0)))
            .collect();
        let mut ups: serde_json::Map<String, Value> =
            UP.iter().map(|k| ((*k).to_owned(), json!(0))).collect();
        let pairs_cats = ["mixed", "coloured", "perfect"];
        let trio_cats = [
            "flush",
            "straight",
            "three-of-a-kind",
            "straight-flush",
            "suited-three-of-a-kind",
        ];
        let count = |words: &[&str], all: &[&'static str]| -> Value {
            all.iter()
                .map(|c| {
                    (
                        (*c).to_owned(),
                        json!(words.iter().filter(|w| *w == c).count()),
                    )
                })
                .collect::<serde_json::Map<_, _>>()
                .into()
        };
        let sum = |f: &dyn Fn(&Tally) -> i64| tallies.iter().map(f).sum::<i64>();
        for y in tallies {
            let bump = |m: &mut serde_json::Map<String, Value>, k: &str| {
                let v = m[k].as_i64().unwrap_or(0);
                m[k] = json!(v + 1);
            };
            bump(&mut totals, y.dealer_total);
            bump(&mut ups, y.up_card);
        }
        let pairs_words: Vec<&str> = tallies.iter().flat_map(|y| y.pairs.2.clone()).collect();
        let trio_words: Vec<&str> = tallies.iter().flat_map(|y| y.trio.2.clone()).collect();
        json!({
            "rounds": tallies.len(),
            "hands": sum(&|y| y.hands.into()),
            "results": {
                "natural": sum(&|y| y.natural.into()), "won": sum(&|y| y.won.into()),
                "pushed": sum(&|y| y.pushed.into()), "bust": sum(&|y| y.bust.into()),
                "lost": sum(&|y| y.lost.into()),
            },
            "dealer": {"totals": totals, "up_cards": ups},
            "doubles": {
                "taken": sum(&|y| y.doubles[0].into()), "won": sum(&|y| y.doubles[1].into()),
                "pushed": sum(&|y| y.doubles[2].into()), "lost": sum(&|y| y.doubles[3].into()),
            },
            "splits": {
                "taken": sum(&|y| y.splits[0].into()), "hands": sum(&|y| y.splits[1].into()),
                "won": sum(&|y| y.splits[2].into()), "pushed": sum(&|y| y.splits[3].into()),
                "lost": sum(&|y| y.splits[4].into()),
            },
            "pairs": {"placed": sum(&|y| y.pairs.0.into()), "hit": sum(&|y| y.pairs.1.into()), "by_category": count(&pairs_words, &pairs_cats)},
            "trio": {"placed": sum(&|y| y.trio.0.into()), "hit": sum(&|y| y.trio.1.into()), "by_category": count(&trio_words, &trio_cats)},
            "insurance": {
                "taken": sum(&|y| y.insurance.0.into()), "won": sum(&|y| y.insurance.1.into()),
                "staked": sum(&|y| y.insurance.2), "gross": sum(&|y| y.insurance.3),
            },
            "money": {"staked": sum(&|y| y.money.0), "gross": sum(&|y| y.money.1), "net": sum(&|y| y.money.2)},
            "note": super::NOTE_TEXT,
        })
    }

    /// The seeded session's book for round `r`: Mains on 1–5 spots, PAIRS on spot 1 every
    /// other round, TRIO on spot 2 every third.
    pub fn seeded_book(r: usize) -> Book {
        let spots = 1 + r % 5;
        let mut book: Book = (0..spots).map(|s| (s, Bet::Main, 100)).collect();
        if r.is_multiple_of(2) {
            book.push((0, Bet::PerfectPairs, 50));
        }
        if r.is_multiple_of(3) && spots >= 2 {
            book.push((1, Bet::TwentyOneThree, 50));
        }
        book
    }

    /// One seeded session of `rounds` rounds, oldest first.
    pub fn seeded(seed: u64, rounds: usize) -> Result<Vec<(Value, Tally)>, String> {
        let mut table = Table::new(seed);
        table.balance = 1_000_000_000;
        let mut session = Session::new(table);
        (0..rounds)
            .map(|r| session.round(&seeded_book(r), &mut |s| Some(s.policy())))
            .collect()
    }

    /// A round dealt from `cards` in order, deciding with the policy.
    pub fn scripted(cards: &[&str], book: &Book) -> Result<(Value, Tally), String> {
        let mut table = Table::new(0);
        table.balance = 1_000_000;
        table.replay_cards(
            cards
                .iter()
                .map(|c| Card::parse(c))
                .collect::<Result<_, _>>()?,
        )?;
        Session::new(table).round(book, &mut |s| Some(s.policy()))
    }

    /// A terminal fixture replayed with its recorded draws and decisions, and the fixture.
    pub fn terminal(path: &str) -> Result<((Value, Tally), CaptureFixture), String> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let f = CaptureFixture::load(&root.join(path))?;
        let mut table = Table::new(0);
        table.balance = f.initial_balance_cents;
        table.replay_cards(f.card_sequence()?)?;
        let book: Book = match &f.journey {
            Some(j) => j
                .seats
                .iter()
                .map(|s| (s.seat, Bet::Main, s.stake_cents))
                .collect(),
            None => vec![(f.seat, Bet::Main, f.stake_cents)],
        };
        let mut i = 0;
        let played = Session::new(table).round(&book, &mut |_| {
            i += 1;
            f.recorded_decision(i - 1)
        })?;
        Ok((played, f))
    }
}

const DEALER_KEYS: [&str; 8] = ["under-17", "17", "18", "19", "20", "21", "natural", "bust"];
const NOTE_TEXT: &str =
    "Rounds share a shoe: the cards already dealt do change what is left. See Cards left.";

use craps_terminal::blackjack::rules::Bet;
use play::{expected, Tally};

/// Reads every played round's outcome; the history is newest first.
fn history(played: &[(Value, Tally)]) -> (Vec<PublicRound>, Vec<Tally>) {
    played
        .iter()
        .rev()
        .map(|(v, t)| {
            (
                read(v.clone()).unwrap_or_else(|e| unreachable!("{e}: {v}")),
                t.clone(),
            )
        })
        .unzip()
}

fn figures(rounds: &[PublicRound]) -> Value {
    serde_json::to_value(statistics(rounds)).unwrap_or_else(|e| unreachable!("{e}"))
}

/// The figures over `played` at a window equal the summed tallies of the newest rounds.
fn check_window(played: &[(Value, Tally)], window: usize) {
    let (rounds, tallies) = history(played);
    let n = window.min(rounds.len());
    let got = figures(&rounds[..n]);
    assert_eq!(got, expected(&tallies[..n]), "window {window}");
    let sum = |v: &Value| {
        v.as_object()
            .map_or(0, |m| m.values().filter_map(Value::as_i64).sum::<i64>())
    };
    assert_eq!(
        sum(&got["results"]),
        got["hands"].as_i64().unwrap_or(-1),
        "results sum to hands"
    );
    assert_eq!(
        sum(&got["dealer"]["totals"]),
        i64::try_from(n).unwrap_or(-1),
        "totals sum to rounds"
    );
    assert_eq!(
        sum(&got["dealer"]["up_cards"]),
        i64::try_from(n).unwrap_or(-1),
        "up cards sum to rounds"
    );
}

const TERMINAL: [&str; 5] = [
    "games/blackjack/fixtures/ordinary-stand-loss-001.json",
    "games/blackjack/fixtures/ordinary-double-win-001.json",
    "games/blackjack/fixtures/ordinary-hit-bust-16070952.json",
    "games/blackjack/fixtures/ordinary-five-seat-natural-push-16070952.json",
    "games/blackjack/fixtures/ordinary-five-seat-split-safe-hit-16070952.json",
];
/// Skipped, with its reason: the fixture ends in Cash Out, which this table does not offer
/// (grill Q29).
const SKIPPED_TERMINAL: &str = "games/blackjack/fixtures/ordinary-cashout-acceptance-001.json";

fn terminal_rounds() -> Vec<(Value, Tally)> {
    TERMINAL
        .iter()
        .map(|p| {
            play::terminal(p)
                .unwrap_or_else(|e| unreachable!("{p}: {e}"))
                .0
        })
        .collect()
}

#[test]
fn the_terminal_fixtures_cross_check_their_gross_and_net() {
    assert!(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(SKIPPED_TERMINAL)
        .exists());
    for path in TERMINAL {
        let ((outcome, _), f) =
            play::terminal(path).unwrap_or_else(|e| unreachable!("{path}: {e}"));
        let round = read(outcome.clone()).unwrap_or_else(|e| unreachable!("{path}: {e}"));
        assert_eq!(round.gross, f.gross_cents, "{path} gross");
        assert_eq!(round.net, f.net_cents, "{path} net");
        if !f.settlement_rows.is_empty() {
            let stake: i64 = f.settlement_rows.iter().map(|r| r.stake_cents).sum();
            let gross: i64 = f.settlement_rows.iter().map(|r| r.gross_cents).sum();
            assert_eq!(round.staked(), stake, "{path} rows' stakes");
            assert_eq!(round.gross, gross, "{path} rows' gross");
        }
    }
    check_window(&terminal_rounds(), 50);
}

#[test]
fn seeded_sessions_equal_the_independent_fold_at_every_window() {
    for seed in [11, 22, 33] {
        let played = play::seeded(seed, 600).unwrap_or_else(|e| unreachable!("seed {seed}: {e}"));
        for window in [50, 100, 500] {
            check_window(&played, window);
        }
        let (rounds, _) = history(&played);
        let all = figures(&rounds[..500]);
        for key in ["doubles", "splits", "insurance"] {
            assert!(
                all[key]["taken"].as_i64().unwrap_or(0) > 0,
                "seed {seed}: the policy takes {key}"
            );
        }
        assert!(
            all["pairs"]["hit"].as_i64().unwrap_or(0) > 0
                && all["trio"]["hit"].as_i64().unwrap_or(0) > 0
        );
    }
}

/// Spot 1 and spot 2 both hit their 16 and bust; the dealer's 14 draws nothing.
const ALL_BUST: [&str; 8] = ["10H", "10D", "5S", "6H", "6D", "9C", "KS", "QS"];
/// Spot 1's eights split to four hands (13, 17, 10, 11): the first hits and busts, the third
/// and fourth double to 19 and 18, and the dealer's 16 draws to 22.
const FOUR_WAY: [&str; 14] = [
    "8H", "6S", "8D", "10C", "8C", "3S", "8S", "2D", "5C", "9H", "KD", "9C", "7H", "6D",
];
/// An ace up, insurance taken, the dealer's natural; PAIRS and TRIO on spot 1.
const INSURED_NATURAL: [&str; 4] = ["10H", "AS", "10S", "KC"];

fn edge(name: &str) -> Vec<(Value, Tally)> {
    let main = |s| (s, Bet::Main, 100);
    let played = match name {
        "empty" => return vec![],
        "one-round" => return terminal_rounds()[1..2].to_vec(),
        "all-bust" => play::scripted(&ALL_BUST, &vec![main(0), main(1)]),
        "four-way-split" => play::scripted(&FOUR_WAY, &vec![main(0)]),
        "insured-natural" => {
            let mut table = craps_terminal::blackjack::rules::Table::new(0);
            table.balance = 1_000_000;
            table
                .replay_cards(
                    INSURED_NATURAL
                        .iter()
                        .map(|c| craps_terminal::blackjack::rules::Card::parse(c))
                        .collect::<Result<_, _>>()
                        .unwrap_or_default(),
                )
                .unwrap_or_else(|e| unreachable!("{e}"));
            play::Session::new(table).round(
                &vec![
                    main(0),
                    (0, Bet::PerfectPairs, 50),
                    (0, Bet::TwentyOneThree, 50),
                ],
                &mut |_| Some(craps_terminal::blackjack::rules::Decision::Insure),
            )
        }
        _ => unreachable!("{name}"),
    };
    vec![played.unwrap_or_else(|e| unreachable!("{name}: {e}"))]
}

#[test]
fn edge_histories_count_their_one_round() {
    let one = |name| {
        let played = edge(name);
        check_window(&played, 50);
        figures(&history(&played).0)
    };
    let empty = figures(&[]);
    assert_eq!(empty["rounds"], 0);
    assert_eq!(empty["note"], NOTE_TEXT);
    let bust = one("all-bust");
    assert_eq!(bust["results"]["bust"], 2);
    assert_eq!(
        bust["dealer"]["totals"]["under-17"], 1,
        "every hand busted: no draw needed"
    );
    let split = one("four-way-split");
    assert_eq!(
        split["splits"],
        json!({"taken": 3, "hands": 4, "won": 3, "pushed": 0, "lost": 1})
    );
    assert_eq!(
        split["doubles"],
        json!({"taken": 2, "won": 2, "pushed": 0, "lost": 0})
    );
    assert_eq!(split["dealer"]["totals"]["bust"], 1);
    let insured = one("insured-natural");
    assert_eq!(
        insured["insurance"],
        json!({"taken": 1, "won": 1, "staked": 50, "gross": 150})
    );
    assert_eq!(insured["dealer"]["totals"]["natural"], 1);
    assert_eq!(insured["dealer"]["up_cards"]["A"], 1);
    assert_eq!(
        insured["pairs"]["by_category"]["mixed"], 1,
        "10H 10S is a mixed pair (red and black)"
    );
    assert_eq!(one("one-round")["doubles"]["taken"], 1);
}

// ---------------------------------------------------------------------------------------------
// The hole-safe rule.
// ---------------------------------------------------------------------------------------------

/// The reducer's file imports nothing from the rules crate but `Card`: it never sees a table,
/// the shoe, `unseen`, a seed or an RNG.
#[test]
fn the_reducer_imports_only_card_from_the_rules_crate() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/games/blackjack/statistics.rs");
    let source = std::fs::read_to_string(&path).unwrap_or_else(|e| unreachable!("{e}"));
    // Each `use` statement, joined across lines up to its `;`.
    let uses: Vec<String> = source
        .split(';')
        .filter_map(|chunk| {
            chunk
                .lines()
                .skip_while(|l| !l.trim_start().starts_with("use "))
                .collect::<Vec<_>>()
                .join(" ")
                .split_once("use ")
                .map(|(_, u)| u.split_whitespace().collect::<String>())
        })
        .collect();
    assert!(!uses.is_empty());
    for u in &uses {
        let allowed = u == "craps_terminal::blackjack::rules::Card"
            || u.starts_with("serde::")
            || u.starts_with("std::collections::");
        assert!(allowed, "statistics.rs may not import {u}");
    }
    for banned in ["Table", "ShoeState", "unseen", "rand", "Rng"] {
        assert!(
            !source
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .any(|l| l.contains(banned)),
            "statistics.rs names {banned} outside a comment"
        );
    }
}

/// Two sessions that share their first `k` settled rounds and differ afterwards, the next
/// round's hole card included, give byte-equal figures over those `k` rounds.
#[test]
fn figures_over_a_shared_prefix_do_not_depend_on_the_shoe_after_it() {
    use craps_terminal::blackjack::rules::{Card, Phase, Table};
    use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
    const K: usize = 12;
    for (seed, rotate) in [(5_u64, 1_usize), (6, 2), (7, 3)] {
        let mut deck: Vec<Card> = (0..16)
            .flat_map(|_| (1..=13).flat_map(|rank| (0..4).map(move |suit| Card { rank, suit })))
            .collect();
        deck.shuffle(&mut StdRng::seed_from_u64(seed));
        let session = |cards: Vec<Card>| {
            let mut table = Table::new(0);
            table.balance = 1_000_000_000;
            table
                .replay_cards(cards)
                .unwrap_or_else(|e| unreachable!("{e}"));
            play::Session::new(table)
        };
        let mut a = session(deck.clone());
        let played: Vec<(Value, Tally)> = (0..K)
            .map(|r| {
                a.round(&play::seeded_book(r), &mut |s| Some(s.policy()))
                    .unwrap_or_else(|e| unreachable!("{e}"))
            })
            .collect();
        let left: usize = a
            .table
            .unseen()
            .counts
            .iter()
            .flatten()
            .map(|n| usize::from(*n))
            .sum();
        let cut = deck.len() - left;
        let mut other = deck[..cut].to_vec();
        let mut tail = deck[cut..].to_vec();
        tail.rotate_left(rotate);
        other.extend(tail);
        let mut b = session(other);
        let replayed: Vec<(Value, Tally)> = (0..K)
            .map(|r| {
                b.round(&play::seeded_book(r), &mut |s| Some(s.policy()))
                    .unwrap_or_else(|e| unreachable!("{e}"))
            })
            .collect();
        // The next round is dealt at both tables and is in progress: its hole card differs.
        for s in [&mut a, &mut b] {
            for (seat, bet, amount) in play::seeded_book(K) {
                s.table
                    .place(seat, bet, amount)
                    .unwrap_or_else(|e| unreachable!("{e}"));
            }
            s.table.deal().unwrap_or_else(|e| unreachable!("{e}"));
            assert_ne!(s.table.phase, Phase::Settled);
        }
        assert_ne!(
            a.table.dealer[1], b.table.dealer[1],
            "seed {seed}: the next hole cards differ"
        );
        let bytes = |p: &[(Value, Tally)]| {
            serde_json::to_string(&statistics(&history(p).0)).unwrap_or_default()
        };
        assert_eq!(bytes(&played), bytes(&replayed), "seed {seed}");
    }
}

// ---------------------------------------------------------------------------------------------
// The golden artifact: every named history and its figures at 50, 100 and 500. The browser's
// fixture is a copy of the views (`web/src/games/blackjack/fixtures/statistics.json`, checked
// equal by `statistics.test.ts`). `BLESS=1` regenerates both.
// ---------------------------------------------------------------------------------------------

const ARTIFACT: &str = "artifacts/blackjack-statistics-fixtures.json";
const WEB_FIXTURE: &str = "../../web/src/games/blackjack/fixtures/statistics.json";
const WINDOWS: [usize; 3] = [50, 100, 500];

fn named_histories() -> Vec<(String, Vec<(Value, Tally)>)> {
    let mut named = vec![("terminal-fixtures".to_owned(), terminal_rounds())];
    for seed in [11, 22, 33] {
        named.push((
            format!("seed-{seed}"),
            play::seeded(seed, 600).unwrap_or_else(|e| unreachable!("{e}")),
        ));
    }
    for name in [
        "empty",
        "one-round",
        "all-bust",
        "four-way-split",
        "insured-natural",
    ] {
        named.push((name.to_owned(), edge(name)));
    }
    named
}

/// A view as the server's `statistics` reply carries it, without the history.
fn view(rounds: &[PublicRound], window: usize) -> Value {
    let mut v = figures(&rounds[..window.min(rounds.len())]);
    v["game"] = json!("blackjack");
    v["window"] = json!(window);
    v
}

/// The artifact's text: pretty JSON, but each history round on one line so it stays small.
fn artifact() -> (String, String) {
    let mut text = String::from("{\n  \"schema_version\": 1,\n  \"source\": \"crates/edge-table-server/tests/blackjack_statistics.rs (BJ-18): rounds played on the crate, newest first, at most 500 kept\",\n  \"histories\": {");
    let mut web = serde_json::Map::new();
    let named = named_histories();
    for (i, (name, played)) in named.iter().enumerate() {
        let (rounds, _) = history(played);
        let views: serde_json::Map<String, Value> = WINDOWS
            .iter()
            .map(|w| (w.to_string(), view(&rounds, *w)))
            .collect();
        let kept: Vec<String> = played
            .iter()
            .rev()
            .take(500)
            .map(|(v, _)| format!("        {}", serde_json::to_string(v).unwrap_or_default()))
            .collect();
        let views_text = serde_json::to_string_pretty(&Value::Object(views.clone()))
            .unwrap_or_default()
            .replace('\n', "\n      ");
        let _ = write!(
            text,
            "{}\n    {}: {{\n      \"played\": {},\n      \"history\": [{}{}{}],\n      \"views\": {}\n    }}",
            if i == 0 { "" } else { "," },
            serde_json::to_string(name).unwrap_or_default(),
            played.len(),
            if kept.is_empty() { "" } else { "\n" },
            kept.join(",\n"),
            if kept.is_empty() { "" } else { "\n      " },
            views_text,
        );
        web.insert(name.clone(), Value::Object(views));
    }
    text.push_str("\n  }\n}\n");
    let web = serde_json::to_string_pretty(&Value::Object(web)).unwrap_or_default() + "\n";
    (text, web)
}

#[test]
fn the_golden_artifact_is_byte_equal() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let (text, web) = artifact();
    let parsed: Value =
        serde_json::from_str(&text).unwrap_or_else(|e| unreachable!("artifact is JSON: {e}"));
    for (name, h) in parsed["histories"].as_object().into_iter().flatten() {
        for round in h["history"].as_array().into_iter().flatten() {
            assert!(
                read(round.clone()).is_ok(),
                "{name}: every kept round reads"
            );
        }
    }
    if std::env::var_os("BLESS").is_some() {
        std::fs::write(root.join(ARTIFACT), &text).unwrap_or_else(|e| unreachable!("{e}"));
        std::fs::write(root.join(WEB_FIXTURE), &web).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let on_disk = std::fs::read_to_string(root.join(ARTIFACT)).unwrap_or_default();
    assert!(
        on_disk == text,
        "{ARTIFACT} differs from the generator; rerun with BLESS=1"
    );
    let on_disk = std::fs::read_to_string(root.join(WEB_FIXTURE)).unwrap_or_default();
    assert!(
        on_disk == web,
        "{WEB_FIXTURE} differs from the generator; rerun with BLESS=1"
    );
}

// ---------------------------------------------------------------------------------------------
// The favourite's description.
// ---------------------------------------------------------------------------------------------

mod favourite {
    use edge_table_server::{games::blackjack::favourite::facts, protocol::PublicBook};

    fn book(entries: &[(&str, i64)]) -> PublicBook {
        entries.iter().map(|(t, a)| ((*t).to_owned(), *a)).collect()
    }

    #[test]
    fn an_empty_book_has_no_chips_and_covers_nothing() {
        let f = facts(&book(&[])).unwrap_or_else(|e| unreachable!("{e:?}"));
        assert_eq!((f.chips, f.numbers.len()), (0, 0));
    }

    #[test]
    fn a_single_main_is_the_fewest_chips_largest_first() {
        // 132.50 = 100 + 25 + 5 + 2 + 0.50: five chips.
        let f = facts(&book(&[("hand-3.main", 13_250)])).unwrap_or_else(|e| unreachable!("{e:?}"));
        assert_eq!(f.chips, 5);
        assert_eq!(f.numbers, ["Spot 3"]);
    }

    #[test]
    fn every_target_is_named_in_roster_order() {
        let mut entries = vec![];
        for spot in (1..=5).rev() {
            for family in ["21-plus-3", "perfect-pairs", "main"] {
                entries.push((format!("hand-{spot}.{family}"), 100_i64));
            }
        }
        let b: PublicBook = entries.into_iter().collect();
        let f = facts(&b).unwrap_or_else(|e| unreachable!("{e:?}"));
        assert_eq!(f.chips, 15);
        let expected: Vec<String> = (1..=5)
            .flat_map(|n| {
                [
                    format!("Spot {n}"),
                    format!("Spot {n} PAIRS"),
                    format!("Spot {n} TRIO"),
                ]
            })
            .collect();
        assert_eq!(f.numbers, expected);
    }

    #[test]
    fn a_remainder_under_the_smallest_chip_counts_one_more() {
        // 2.70 = 2 + 0.50 and 0.20 left over: three chips.
        let f = facts(&book(&[("hand-1.perfect-pairs", 270)]))
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        assert_eq!(f.chips, 3);
        assert_eq!(f.numbers, ["Spot 1 PAIRS"]);
    }

    #[test]
    fn an_unknown_target_is_refused_by_name() {
        let refusal = facts(&book(&[("hand-1.main", 100), ("hand-6.main", 100)])).err();
        let refusal = refusal.unwrap_or_else(|| unreachable!("hand-6 is off the roster"));
        assert_eq!(refusal.rule, "unknown_target");
        assert!(refusal.reason.contains("hand-6.main"), "{}", refusal.reason);
    }
}

// ---------------------------------------------------------------------------------------------
// BJ-13: the module's `statistics` and favourites through the Table Server, in process on the
// seated local ledger (the harness of `blackjack_decisions.rs`): every served outcome reads as
// `PublicRound`; the server's figures are the reducer's over the journal's outcomes; a round in
// progress is never counted and its hole card changes no byte of the reply; a favourite is one
// edit, refused whole.
// ---------------------------------------------------------------------------------------------

mod server {
    use super::{figures, read};
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
    use edge_table_server::{
        backend::local::{LocalLedger, DEVELOPMENT},
        decide::{DecideArgs, RequestId},
        game::GameRegistry,
        games::blackjack::statistics::PublicRound,
        protocol::Phase,
        server::{Command, Identity, TableServer},
        transcript::canonical_journal,
    };
    use serde_json::Value;

    const GAME: &str = "blackjack";
    const GENESIS: i64 = 1_792_000_000;
    /// S8's journey seed (`blackjack_browser_seed.rs`) and BJ-02's second opening: the same
    /// dealer up card on the first deal, a different hole card.
    const SEED_HEX: &str = "020d5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";
    const HOLE_SEED_HEX: &str = "00005a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

    fn seed_of(hex: &str) -> [u8; 32] {
        let mut seed = [0_u8; 32];
        for (i, byte) in seed.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or_default();
        }
        seed
    }

    pub struct Session {
        pub server: TableServer,
        requests: u32,
        /// Every `outcome_determined.outcome`, oldest first, as the stream carried it.
        pub outcomes: Vec<Value>,
    }

    impl Session {
        pub fn open(seed: [u8; 32]) -> Self {
            let clock = ScriptedClock::at(UnixTime(GENESIS));
            let mut ledger = LocalLedger::development(clock.clone(), seed)
                .unwrap_or_else(|e| unreachable!("ledger: {e}"));
            let seated = ledger
                .seat_for(DEVELOPMENT)
                .unwrap_or_else(|e| unreachable!("seat: {e}"));
            let server = TableServer::new(
                Box::new(seated),
                GameRegistry::standard(),
                Identity {
                    id: DEVELOPMENT,
                    name: "dev".into(),
                    label: "agent".into(),
                },
                Box::new(clock),
            );
            let mut session = Self {
                server,
                requests: 0,
                outcomes: Vec::new(),
            };
            let opened = session.run(Command::OpenTable { game: GAME.into() });
            assert!(opened["ok"].is_object(), "{opened}");
            session
        }

        pub fn run(&mut self, command: Command) -> Value {
            let reply = self.server.execute("test", command).to_json();
            for event in reply["events"].as_array().into_iter().flatten() {
                if event["kind"] == "outcome_determined" {
                    self.outcomes.push(event["outcome"].clone());
                }
            }
            reply
        }

        pub fn ok(&mut self, command: Command) -> Value {
            let what = format!("{command:?}");
            let reply = self.run(command);
            assert!(reply["ok"].is_object(), "{what}: {reply}");
            reply
        }

        fn offer(&self, action: &str) -> Option<Value> {
            self.server
                .snapshot()
                .offers
                .iter()
                .find(|offer| offer.action == action)
                .map(|offer| serde_json::to_value(offer).unwrap_or_default())
        }

        fn decide(&mut self, action: &str) -> Value {
            let target = self
                .offer(action)
                .and_then(|offer| offer["target"].as_str().map(str::to_owned));
            self.requests += 1;
            let request = RequestId::parse(&format!("req-{}", self.requests))
                .unwrap_or_else(|e| unreachable!("{e}"));
            let revision = self.server.snapshot().offers_revision.unwrap_or_default();
            let intent = self.server.snapshot().intent.unwrap_or_default();
            self.ok(Command::Decide(DecideArgs {
                action: action.into(),
                target,
                intent,
                revision,
                request,
            }))
        }

        /// The book of round `r`: a 2.00 Main on spot 1, every other round a 1.00 Main on
        /// spot 3, every third a 0.50 PAIRS and every fourth a 0.50 TRIO on spot 1.
        pub fn place_book(&mut self, r: usize) {
            self.ok(Command::SelectChip { value: 100 });
            self.ok(Command::Place {
                target: "hand-1.main".into(),
                chips: 2,
            });
            if r % 2 == 1 {
                self.ok(Command::Place {
                    target: "hand-3.main".into(),
                    chips: 1,
                });
            }
            if r.is_multiple_of(3) || r.is_multiple_of(4) {
                self.ok(Command::SelectChip { value: 50 });
            }
            if r.is_multiple_of(3) {
                self.ok(Command::Place {
                    target: "hand-1.perfect-pairs".into(),
                    chips: 1,
                });
            }
            if r.is_multiple_of(4) {
                self.ok(Command::Place {
                    target: "hand-1.21-plus-3".into(),
                    chips: 1,
                });
            }
        }

        /// Decides round `r` from the offers only: insurance on every third offer, else
        /// declined; then split, double or hit when offered, in turn by the round, at most
        /// one stake-adding move per hand and one hit, then stand.
        pub fn decide_out(&mut self, r: usize) {
            let mut moved = 0;
            for _ in 0..40 {
                if self.server.snapshot().phase != Phase::Deciding {
                    return;
                }
                let action = if self.offer("no_insurance").is_some() {
                    if r.is_multiple_of(3) {
                        "insurance"
                    } else {
                        "no_insurance"
                    }
                } else if moved < 2 && r % 5 == 1 && self.offer("split").is_some() {
                    "split"
                } else if moved < 1 && r % 5 == 2 && self.offer("double").is_some() {
                    "double"
                } else if moved < 1 && r % 5 == 3 && self.offer("hit").is_some() {
                    "hit"
                } else {
                    "stand"
                };
                if action != "stand" && !action.contains("insurance") {
                    moved += 1;
                } else if action == "stand" {
                    moved = 0;
                }
                self.decide(action);
            }
            unreachable!("round {r} settles within forty decisions");
        }

        /// Places, deals and decides round `r` to its settlement.
        pub fn play(&mut self, r: usize) {
            self.place_book(r);
            let dealt = self.run(Command::Commit { quote_id: None });
            assert!(dealt["ok"].is_object(), "round {r}: {dealt}");
            self.decide_out(r);
            assert_eq!(self.server.snapshot().phase, Phase::Open, "round {r}");
        }

        pub fn statistics(&mut self, window: usize) -> Value {
            self.ok(Command::Statistics { window })["ok"]["statistics"].clone()
        }
    }

    fn rounds_of(outcomes: &[Value]) -> Vec<PublicRound> {
        outcomes
            .iter()
            .rev()
            .map(|o| read(o.clone()).unwrap_or_else(|e| unreachable!("{e}: {o}")))
            .collect()
    }

    /// The reply's figures without the server's decoration.
    fn undecorated(reply: &Value) -> Value {
        let mut figures = reply.clone();
        if let Some(map) = figures.as_object_mut() {
            for key in ["game", "window", "history", "spins"] {
                map.remove(key);
            }
        }
        figures
    }

    #[test]
    fn served_figures_are_the_reducers_over_the_journals_outcomes_at_every_window() {
        const ROUNDS: usize = 520;
        let mut session = Session::open(seed_of(SEED_HEX));
        let empty = session.statistics(50);
        assert_eq!(empty["rounds"], 0, "{empty}");
        assert_eq!(empty["spins"], 0, "the shell's count");
        for r in 0..ROUNDS {
            session.play(r);
        }
        assert_eq!(session.outcomes.len(), ROUNDS, "one outcome per round");
        // Every served outcome reads as BJ-18's `PublicRound`.
        let rounds = rounds_of(&session.outcomes);
        let mut kinds = std::collections::BTreeSet::new();
        for round in &rounds {
            for hand in &round.hands {
                kinds.insert(if hand.doubled {
                    "doubled"
                } else if hand.from_split {
                    "split"
                } else {
                    "plain"
                });
            }
            if !round.insurance.is_empty() {
                kinds.insert("insured");
            }
            if round.sides.iter().any(|s| s.category.is_some()) {
                kinds.insert("side hit");
            }
        }
        for kind in ["doubled", "split", "plain", "insured"] {
            assert!(
                kinds.contains(kind),
                "the policy reached a {kind} hand: {kinds:?}"
            );
        }
        for window in [50, 100, 500] {
            let reply = session.statistics(window);
            let n = window.min(ROUNDS);
            assert_eq!(reply["game"], GAME);
            assert_eq!(reply["window"], window);
            assert_eq!(reply["rounds"], n, "window {window}");
            assert_eq!(
                reply["spins"], reply["rounds"],
                "window {window}: spins = rounds"
            );
            assert_eq!(
                undecorated(&reply),
                figures(&rounds[..n]),
                "window {window}"
            );
            let history: Vec<Value> = session.outcomes.iter().rev().take(n).cloned().collect();
            assert_eq!(
                reply["history"],
                Value::Array(history),
                "window {window}: newest first"
            );
        }
    }

    #[test]
    fn a_foreign_outcome_is_refused_not_counted() {
        // The module's `statistics` reads the server's history: an outcome whose hole card is
        // unturned is refused whole as `foreign_outcome`.
        use edge_table_server::game::GameModule;
        use edge_table_server::games::blackjack::{Blackjack, Lineage};
        let module = Blackjack::new(Lineage::default());
        let mut unturned = super::worked_round();
        unturned["dealer"]["cards"] = serde_json::json!(["10S", null]);
        let Err(refused) = module.statistics(&[super::worked_round(), unturned]) else {
            unreachable!("an unturned hole card is no figure")
        };
        assert_eq!(refused.rule, "foreign_outcome", "{refused:?}");
        let counted = module
            .statistics(&[super::worked_round()])
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        assert_eq!(counted["rounds"], 1);
        assert_eq!(counted["spins"], 1);
    }

    /// Mid-round, the reply is byte-equal to the reply before the deal: the round in progress
    /// is not counted, and nothing about its hole card or the shoe after it reaches a figure.
    /// Two sessions on seeds whose first deals show the same up card over different hole cards
    /// give byte-equal replies mid-round.
    #[test]
    fn mid_round_replies_do_not_change_with_the_hole_card() {
        let mut a = Session::open(seed_of(SEED_HEX));
        let mut b = Session::open(seed_of(HOLE_SEED_HEX));
        let bytes =
            |s: &mut Session, w| serde_json::to_string(&s.statistics(w)).unwrap_or_default();
        for s in [&mut a, &mut b] {
            s.place_book(1);
            s.ok(Command::Commit { quote_id: None });
            assert_eq!(s.server.snapshot().phase, Phase::Deciding);
        }
        let hole =
            |s: &Session| serde_json::to_value(&s.server.snapshot().cards).unwrap_or_default();
        assert_eq!(hole(&a)["dealer"][1], Value::Null, "the hole card is down");
        for w in [50, 100, 500] {
            assert_eq!(
                bytes(&mut a, w),
                bytes(&mut b, w),
                "window {w}: across the hole card"
            );
        }
        // The same session over many rounds: before each deal and while it decides, one reply.
        let mut session = Session::open(seed_of(SEED_HEX));
        for r in 0..30 {
            let before: Vec<String> = [50, 100, 500]
                .iter()
                .map(|w| bytes(&mut session, *w))
                .collect();
            session.place_book(r);
            session.ok(Command::Commit { quote_id: None });
            let mut decisions = 0;
            while session.server.snapshot().phase == Phase::Deciding {
                let during: Vec<String> = [50, 100, 500]
                    .iter()
                    .map(|w| bytes(&mut session, *w))
                    .collect();
                assert_eq!(before, during, "round {r}, after {decisions} decisions");
                session.decide(if session.offer("no_insurance").is_some() {
                    "no_insurance"
                } else {
                    "stand"
                });
                decisions += 1;
            }
            let after = session.statistics(500);
            assert_eq!(after["rounds"], r + 1, "round {r} counts once it settles");
        }
    }

    #[test]
    fn a_favourite_is_one_edit_and_refused_whole_with_the_reason() {
        let mut session = Session::open(seed_of(SEED_HEX));
        session.place_book(0); // Main 2.00, PAIRS 0.50, TRIO 0.50 on spot 1
        let saved = session.ok(Command::SaveFavourite {
            name: Some("Spot one".into()),
        });
        let favourite = saved["ok"]["favourite"].clone();
        assert_eq!(favourite["chips"], 3, "{favourite}");
        assert_eq!(
            favourite["numbers"],
            serde_json::json!(["Spot 1", "Spot 1 PAIRS", "Spot 1 TRIO"])
        );
        let id = favourite["id"].as_str().unwrap_or_default().to_owned();
        let book = session.server.snapshot().book.clone();
        session.ok(Command::Clear);
        let journal = session.server.transcript().len();
        let placed = session.ok(Command::PlaceFavourite { id: id.clone() });
        assert_eq!(session.server.snapshot().book, book, "placed whole");
        assert_eq!(session.server.transcript().len(), journal + 1, "one edit");
        let changed: Vec<&Value> = placed["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["kind"] == "book_changed")
            .collect();
        assert_eq!(changed.len(), 1, "{placed}");

        // A favourite at PAIRS' table limit (500.00) placed over a felt that already holds it
        // would take PAIRS past its limit: refused whole, the felt unchanged, with the reason.
        session.ok(Command::Clear);
        session.ok(Command::SelectChip { value: 200 });
        session.ok(Command::Place {
            target: "hand-1.main".into(),
            chips: 1,
        });
        session.ok(Command::SelectChip { value: 10_000 });
        session.ok(Command::Place {
            target: "hand-1.perfect-pairs".into(),
            chips: 5,
        });
        let full = session.ok(Command::SaveFavourite {
            name: Some("PAIRS at its limit".into()),
        });
        let full = full["ok"]["favourite"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let before = session.server.snapshot().book.clone();
        let journal = session.server.transcript().len();
        let refused = session.run(Command::PlaceFavourite { id: full });
        let reason = refused["refused"]["reason"].as_str().unwrap_or_default();
        assert!(!reason.is_empty(), "refused with its reason: {refused}");
        assert_eq!(
            session.server.snapshot().book,
            before,
            "refused whole: nothing placed"
        );
        assert!(
            refused["events"]
                .as_array()
                .is_none_or(|e| e.iter().all(|e| e["kind"] != "book_changed")),
            "no book change: {refused}"
        );
        assert!(session.server.transcript().len() <= journal + 1);

        // Over the balance (1,000.00 on the development ledger): 100.00 on every spot's Main
        // saved, then placed beside a 600.00 Main, refused whole with its reason.
        session.ok(Command::Clear);
        for spot in 1..=5 {
            session.ok(Command::Place {
                target: format!("hand-{spot}.main"),
                chips: 1,
            });
        }
        let mains = session.ok(Command::SaveFavourite {
            name: Some("Every Main".into()),
        });
        let mains = mains["ok"]["favourite"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        session.ok(Command::Clear);
        session.ok(Command::Place {
            target: "hand-1.main".into(),
            chips: 6,
        });
        let before = session.server.snapshot().book.clone();
        assert!(
            session.server.snapshot().balance < 50_000,
            "less than 500.00 left"
        );
        let refused = session.run(Command::PlaceFavourite { id: mains });
        let reason = refused["refused"]["reason"].as_str().unwrap_or_default();
        assert!(!reason.is_empty(), "refused with its reason: {refused}");
        assert_eq!(
            session.server.snapshot().book,
            before,
            "refused whole: nothing placed"
        );
    }

    /// The same favourite placed and dealt by two sessions on one seed gives one canonical
    /// journal (the browser's half of the parity is the Playwright journey).
    #[test]
    fn two_sessions_placing_one_favourite_journal_the_same() {
        let run = || {
            let mut s = Session::open(seed_of(SEED_HEX));
            s.ok(Command::SelectChip { value: 200 });
            s.ok(Command::Place {
                target: "hand-3.main".into(),
                chips: 1,
            });
            let saved = s.ok(Command::SaveFavourite {
                name: Some("Centre".into()),
            });
            let id = saved["ok"]["favourite"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            s.ok(Command::Clear);
            s.ok(Command::PlaceFavourite { id });
            s.ok(Command::Commit { quote_id: None });
            s.decide_out(0);
            canonical_journal(s.server.transcript())
        };
        let one = run();
        assert!(!one.is_empty());
        assert_eq!(one, run());
    }
}
