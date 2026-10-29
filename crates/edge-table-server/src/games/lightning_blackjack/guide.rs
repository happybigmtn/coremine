//! The first-play guide's checks (LJ-12; grill Q197, Q200, G11, G12): the browser package's
//! `guide.json` is static copy, and every line names the claim that proves it. [`verify`]
//! recomputes each claim's worked amounts and charges through the rule crate (the configured
//! table dealing a fixed card order, [`Lightning::settle`] and its fee row, [`Boost::addition`],
//! [`Variant::gross`], [`Variant::reserved`]) and the slot's own book, plays out every rule a
//! line states on a dealt hand, and compares the copy's figures in order. A line whose
//! amounts, charges or stated rule differ from the table's fails; so does any claim about
//! another table. The browser holds no rule: it only shows this checked copy.
use super::{
    book::{configured, MINIMUM},
    carry::CarryLedger,
    module::LeydenTable,
    refusals::amount,
};
use crate::{
    game::{GameCommand, GameModule, OpenContext},
    protocol::Unit,
};
use craps_terminal::blackjack::{
    economy::{contingent, winning_category, Boost, Variant, LIGHTNING_MAXIMUM},
    rules::{Bet, Card, Decision, Phase, Settlement, Table},
};
use craps_terminal::economy::{
    journal::exposure::OpenCarry,
    quote::{
        policy::{Policy, Profile},
        types::{Carry, DecisionPolicy},
        QuoteService,
    },
    quote_ui::QuoteRows,
    run_pricing::UnavailableReason,
    units::{AccountId, BookId, CarryMultiplier, Cents, Epoch},
};
use craps_terminal::lightning_blackjack::rules::{Lightning, OFFER_SETS};
use serde_json::Value;
use std::sync::OnceLock;

/// Words that would claim something about another table or a witnessed result (G11, Q201).
const FORBIDDEN: [&str; 6] = [
    "observed",
    "lightning",
    "evolution",
    "reference",
    "as seen",
    "recorded",
];

/// How copy spells a charge in words: `6 times` is the charge `×6`.
const SPELLED_CHARGE: &str = " times";

/// The worked amounts (`5.00`, `5,000.00`) and charges (`×6`, or `6 times` in words) of `text`,
/// in order.
#[must_use]
pub fn tokens(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '×' {
            let digits: String = chars[i + 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits.is_empty() {
                i += 1 + digits.len();
                out.push(format!("×{digits}"));
                continue;
            }
        }
        if chars[i].is_ascii_digit() && (i == 0 || !chars[i - 1].is_ascii_digit()) {
            let mut j = i;
            while j < chars.len()
                && (chars[j].is_ascii_digit()
                    || (chars[j] == ',' && chars.get(j + 1).is_some_and(char::is_ascii_digit)))
            {
                j += 1;
            }
            if chars.get(j) == Some(&'.')
                && chars.get(j + 1).is_some_and(char::is_ascii_digit)
                && chars.get(j + 2).is_some_and(char::is_ascii_digit)
            {
                out.push(chars[i..j + 3].iter().collect());
                i = j + 3;
                continue;
            }
            // A charge spelled in words, as a figure's label (its aria-label) reads it.
            let spelled: Vec<char> = SPELLED_CHARGE.chars().collect();
            if chars[i..j].iter().all(char::is_ascii_digit)
                && chars.get(j..j + spelled.len()) == Some(&spelled[..])
                && !chars
                    .get(j + spelled.len())
                    .is_some_and(|c| c.is_alphanumeric())
            {
                out.push(format!("×{}", chars[i..j].iter().collect::<String>()));
                i = j + spelled.len();
                continue;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

fn charge(multiplier: u8) -> String {
    format!("×{multiplier}")
}

/// A ledger holding one carry, as the economy reports it before an edit.
struct Held {
    multiplier: u8,
    limit: i64,
}

impl CarryLedger for Held {
    fn open_carry(&self) -> Option<(OpenCarry, u32)> {
        Some((
            OpenCarry {
                book: BookId(1),
                account: AccountId(1),
                carry: Carry {
                    multiplier: CarryMultiplier(self.multiplier),
                    limit: Cents(self.limit),
                },
                payable: Cents(self.limit),
                exposure: Cents(2 * self.limit * i64::from(self.multiplier)),
                forfeit_at: Epoch(7),
            },
            7,
        ))
    }
}

/// The slot's book after placing `main` in whole chips under `held`: its betting state.
fn book(main: i64, held: Option<(u8, i64)>) -> Result<Value, String> {
    let mut table = match held {
        Some((multiplier, limit)) => {
            LeydenTable::with_ledger(1, Box::new(Held { multiplier, limit }))
        }
        None => LeydenTable::new(1),
    };
    table.open(OpenContext {
        spendable: 1_000_000,
        backend: "local".into(),
        unit: Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 100,
        },
        seat: None,
    });
    let mut left = main;
    for chip in craps_terminal::lightning_blackjack::rules::CHIPS
        .iter()
        .rev()
    {
        while left >= *chip {
            for command in [
                GameCommand::SelectChip { value: *chip },
                GameCommand::Place {
                    target: super::module::MAIN.into(),
                    chips: 1,
                },
            ] {
                table
                    .command(&command)
                    .map_err(|r| format!("{command:?}: {r:?}"))?;
            }
            left -= chip;
        }
    }
    Ok(table.game_state()["betting"].clone())
}

fn field(state: &Value, name: &str) -> i64 {
    state[name].as_i64().unwrap_or(i64::MIN)
}

/// One Main dealt on the configured table from `cards` (deal order: your card, the dealer's up
/// card, your card, the hole card, then each draw), played by `decisions` and settled under
/// `boost`, its fee row included.
struct Hand {
    table: Table,
    lightning: Lightning,
    /// What the Main, its fee and any decision stakes cost.
    paid: i64,
    /// The rules' settlement rows before the charge's boost and the fee row.
    base: Vec<Settlement>,
}

fn deal(
    main: i64,
    cards: &[u8],
    boost: Option<(u8, i64)>,
    offer: usize,
) -> Result<(Table, Lightning), String> {
    let (mut table, mut lightning) = configured(1);
    table.place(0, Bet::Main, main)?;
    table.replay_cards(
        cards
            .iter()
            .map(|rank| Card {
                rank: *rank,
                suit: 0,
            })
            .collect(),
    )?;
    lightning.pending_fee = main;
    if let Some((multiplier, limit)) = boost {
        lightning.carried_multiplier = multiplier;
        lightning.eligible_limit = limit;
        lightning.allocated_lightning = main.min(limit);
    }
    table.deal()?;
    lightning.freeze(&table, OFFER_SETS[offer]);
    table.reveal_opening()?;
    Ok((table, lightning))
}

fn play(
    main: i64,
    cards: &[u8],
    decisions: &[Decision],
    boost: Option<(u8, i64)>,
    offer: usize,
) -> Result<Hand, String> {
    let (mut table, mut lightning) = deal(main, cards, boost, offer)?;
    let mut paid = main + Variant::Lightning(lightning.boost()).reserved(&table) - table.active();
    for decision in decisions {
        if let Some((stake, _)) = contingent(&table, *decision) {
            paid += stake;
        }
        table.decide(*decision)?;
    }
    if table.phase == Phase::Dealer {
        table.complete_dealer()?;
        table.settle()?;
    }
    let base = table.settlements.clone();
    if !lightning.settle(&mut table) {
        return Err(format!("the hand did not settle (phase {:?})", table.phase));
    }
    Ok(Hand {
        table,
        lightning,
        paid,
        base,
    })
}

impl Hand {
    fn hands(&self) -> Vec<&Settlement> {
        self.table
            .settlements
            .iter()
            .filter(|s| s.hand.is_some())
            .collect()
    }
    fn gross(&self) -> i64 {
        self.table.settlements.iter().map(|s| s.gross).sum()
    }
    /// Whether the settled gross is `Variant::gross` of the rules' rows under the hand's boost.
    fn is_variant_gross(&self) -> bool {
        Variant::Lightning(self.lightning.boost()).gross(&self.base) == self.gross()
    }
    /// The fee row the settlement writes.
    fn fee_row(&self) -> Option<&Settlement> {
        self.table
            .settlements
            .iter()
            .find(|s| s.hand.is_none() && s.label.contains("Fee"))
    }
    /// The charge the hand keeps for the next one: (multiplier, cover), or none.
    fn kept(&self) -> Option<(u8, i64)> {
        (self.lightning.eligible_limit > 0).then_some((
            self.lightning.carried_multiplier,
            self.lightning.eligible_limit,
        ))
    }
}

fn int(check: &Value, name: &str) -> Result<i64, String> {
    check[name]
        .as_i64()
        .ok_or_else(|| format!("check needs `{name}`"))
}

fn want(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(what.to_owned())
    }
}

/// The phrases a claim's line must state: the rule it plays out, in the line's own words.
fn says(text: &str, phrases: &[&str]) -> Result<(), String> {
    for phrase in phrases {
        if !text.contains(phrase) {
            return Err(format!("the line does not state '{phrase}'"));
        }
    }
    Ok(())
}

/// The daily close a kept charge ends at, in words.
const ORDINALS: [&str; 11] = [
    "", "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
    "tenth",
];

const TEN: u8 = 10;
const ACE: u8 = 1;

/// The worked figures `check` proves for `text`, in the order the line gives them, after
/// playing out the rule it states. `Err` names what the table does differently.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per claim, each a short dealt hand"
)]
fn claim(check: &Value, text: &str) -> Result<Vec<String>, String> {
    let name = check["claim"].as_str().ok_or("a line without a check")?;
    let m = |name: &str| int(check, name);
    match name {
        "prose" => Ok(vec![]),
        "cost" => {
            let main = m("main")?;
            let state = book(main, None)?;
            // The fee row of a played hand is the book's fee.
            let hand = play(main, &[TEN, 9, TEN, 8], &[Decision::Stand], None, 0)?;
            want(
                hand.fee_row().map(|r| r.stake) == Some(field(&state, "fee")),
                "the fee row is not the book's fee",
            )?;
            Ok(vec![
                amount(field(&state, "main")),
                amount(field(&state, "fee")),
                amount(field(&state, "cost")),
            ])
        }
        "no_fee_on_double_or_split" => {
            says(text, &["double", "split", "no fee"])?;
            let main = m("main")?;
            // Doubled 6+5 draws a 10; split 8s draw 3 and 2 then stand.
            let doubled = play(main, &[6, 9, 5, 8, TEN], &[Decision::Double], None, 0)?;
            let split = play(
                main,
                &[8, 9, 8, 7, 3, 2, TEN, TEN],
                &[Decision::Split, Decision::Stand, Decision::Stand],
                None,
                0,
            )?;
            for (what, hand, stakes) in
                [("double", &doubled, 2 * main), ("split", &split, 2 * main)]
            {
                want(
                    hand.fee_row().map(|r| r.stake) == Some(main),
                    &format!("a {what} changes the fee"),
                )?;
                want(
                    hand.paid == stakes + main,
                    &format!(
                        "a {what} costs other than its stake and the Main's fee: {}",
                        hand.paid
                    ),
                )?;
            }
            Ok(vec![])
        }
        "insurance_cost" => {
            says(text, &["half the Main", "has no fee"])?;
            let main = m("main")?;
            let (table, lightning) = deal(main, &[TEN, ACE, 9, 7], None, 0)?;
            want(
                table.phase == Phase::Insurance,
                "the dealer's ace does not offer insurance",
            )?;
            let (stake, _) =
                contingent(&table, Decision::Insure).ok_or("insurance has no stake")?;
            let _ = lightning;
            let insured = play(
                main,
                &[TEN, ACE, 9, 7],
                &[Decision::Insure, Decision::Stand],
                None,
                0,
            )?;
            want(
                insured.fee_row().map(|r| r.stake) == Some(main),
                "insurance changes the fee row",
            )?;
            want(
                insured.paid == 2 * main + stake,
                "insurance costs other than half the Main",
            )?;
            Ok(vec![amount(stake), amount(main)])
        }
        "insurance_keeps_jars" => {
            says(
                text,
                &["insurance does not change the jars or your kept charge"],
            )?;
            let main = m("main")?;
            // A 20 beats an ace-up 17, insured and not, under a kept ×6: the same jar and charge kept, the same boost.
            let cards = [TEN, ACE, TEN, 6];
            let plain = play(
                main,
                &cards,
                &[Decision::DeclineInsurance, Decision::Stand],
                Some((6, main)),
                3,
            )?;
            let insured = play(
                main,
                &cards,
                &[Decision::Insure, Decision::Stand],
                Some((6, main)),
                3,
            )?;
            want(
                plain.kept() == insured.kept() && plain.kept().is_some(),
                "insurance changes the kept charge",
            )?;
            let boost = insured.lightning.boost();
            let additions: i64 = insured
                .table
                .settlements
                .iter()
                .filter(|s| s.hand.is_none())
                .map(|s| boost.addition(s))
                .sum();
            want(additions == 0, "the charge pays on insurance")?;
            let lost_insurance = insured.gross() - plain.gross();
            want(lost_insurance == 0, "insurance changes the covered win")?;
            Ok(vec![])
        }
        "jars" => {
            says(
                text,
                &["six jars", "17 or under, 18, 19, 20, 21 and Natural"],
            )?;
            // A winning 17, 18, 19, 20, 21 and natural fall in jars 0..5, in that order.
            let wins: [(&[u8], &[Decision]); 6] = [
                (&[TEN, TEN, 7, 6, 9], &[Decision::Stand]),
                (&[TEN, TEN, 8, 7], &[Decision::Stand]),
                (&[TEN, TEN, 9, 8], &[Decision::Stand]),
                (&[TEN, 9, TEN, 8], &[Decision::Stand]),
                (&[TEN, 9, 5, 8, 6], &[Decision::Hit]),
                (&[ACE, 9, TEN, 8], &[]),
            ];
            for (jar, (cards, decisions)) in wins.iter().enumerate() {
                let hand = play(MINIMUM, cards, decisions, None, 0)?;
                let category = winning_category(&hand.table.settlements, &hand.table);
                want(
                    category == Some(jar),
                    &format!("hand {cards:?} keeps jar {category:?}, not {jar}"),
                )?;
            }
            want(
                OFFER_SETS.iter().all(|set| set.len() == 6),
                "an offer is not six jars",
            )?;
            Ok(vec![])
        }
        "best_winning_jar" => {
            says(
                text,
                &[
                    "jar of its total is kept for your next hand",
                    "the better winning hand’s jar",
                ],
            )?;
            // Split 9s: the first draws a 10 (19), the second an ace (20) against 17: jar 3 (20).
            let hand = play(
                MINIMUM,
                &[9, TEN, 9, 7, TEN, ACE],
                &[Decision::Split, Decision::Stand, Decision::Stand],
                None,
                3,
            )?;
            want(
                hand.hands().iter().all(|h| h.label == "WIN"),
                "the split hands do not both win",
            )?;
            want(
                winning_category(&hand.table.settlements, &hand.table) == Some(3),
                "the better hand's jar is not kept",
            )?;
            want(
                hand.kept() == Some((OFFER_SETS[3][3], MINIMUM)),
                "the kept charge is not the 20 jar's",
            )?;
            Ok(vec![])
        }
        "nothing_kept" => {
            says(text, &["A loss, a bust or a push keeps nothing"])?;
            let loss = play(MINIMUM, &[TEN, TEN, 7, 9], &[Decision::Stand], None, 5)?;
            let bust = play(MINIMUM, &[TEN, TEN, 6, 7, TEN], &[Decision::Hit], None, 5)?;
            let push = play(MINIMUM, &[TEN, TEN, 8, 8], &[Decision::Stand], None, 5)?;
            for (what, hand) in [("loss", loss), ("bust", bust), ("push", push)] {
                want(hand.kept().is_none(), &format!("a {what} keeps a charge"))?;
            }
            Ok(vec![])
        }
        "split_21_is_21" => {
            says(text, &["A 21 after a split counts as 21, not Natural"])?;
            // Split aces each draw a ten against 17: two 21s, paid as wins, in the 21 jar.
            let hand = play(
                MINIMUM,
                &[ACE, TEN, ACE, 7, TEN, TEN],
                &[Decision::Split],
                None,
                0,
            )?;
            want(
                hand.hands().iter().all(|h| h.label == "WIN"),
                "a split 21 is paid as a natural",
            )?;
            want(
                winning_category(&hand.table.settlements, &hand.table) == Some(4),
                "a split 21 keeps the Natural jar",
            )?;
            Ok(vec![])
        }
        "earn" => {
            let main = m("main")?;
            let offer = usize::try_from(m("offer")?).map_err(|e| e.to_string())?;
            let hand = play(main, &[TEN, 9, 12, 8], &[Decision::Stand], None, offer)?;
            let jar = winning_category(&hand.table.settlements, &hand.table)
                .ok_or("the 20 does not win")?;
            let (kept, cover) = hand.kept().ok_or("the win keeps nothing")?;
            Ok(vec![
                charge(OFFER_SETS[offer][jar]),
                charge(kept),
                amount(cover),
            ])
        }
        "cover_is_the_fee" => {
            says(text, &["up to the fee of the hand that kept it"])?;
            let main = m("main")?;
            for stake in [MINIMUM, main, 3 * main] {
                let hand = play(stake, &[TEN, 9, TEN, 8], &[Decision::Stand], None, 0)?;
                let fee = hand.fee_row().map_or(0, |r| r.stake);
                want(
                    hand.kept().map(|k| k.1) == Some(fee),
                    "the cover is not the fee",
                )?;
            }
            Ok(vec![])
        }
        "cover_split" => {
            let (multiplier, limit, main) = (
                u8::try_from(m("multiplier")?).map_err(|e| e.to_string())?,
                m("limit")?,
                m("main")?,
            );
            let state = book(main, Some((multiplier, limit)))?;
            Ok(vec![
                charge(multiplier),
                amount(field(&state, "cover")),
                amount(field(&state, "main")),
                amount(field(&state, "qualified")),
                amount(field(&state, "ordinary")),
            ])
        }
        "mixed_win" => {
            says(text, &["at 1:1"])?;
            let (multiplier, limit, main) = (
                u8::try_from(m("multiplier")?).map_err(|e| e.to_string())?,
                m("limit")?,
                m("main")?,
            );
            let state = book(main, Some((multiplier, limit)))?;
            let covered = field(&state, "qualified");
            let hand = play(
                main,
                &[TEN, 9, TEN, 8],
                &[Decision::Stand],
                Some((multiplier, limit)),
                0,
            )?;
            let win = hand.hands()[0];
            want(
                hand.is_variant_gross(),
                "the settled gross is not Variant::gross",
            )?;
            let plain_profit = win.stake - covered;
            want(
                hand.gross() == main + covered * i64::from(multiplier) + plain_profit,
                "the mixed win is not covered at the charge and plain at 1:1",
            )?;
            Ok(vec![
                amount(hand.gross()),
                amount(main),
                amount(covered * i64::from(multiplier)),
                amount(covered),
                charge(multiplier),
                amount(plain_profit),
            ])
        }
        "cover_unused" => {
            says(
                text,
                &["The whole Main pays its fee", "the rest is not kept"],
            )?;
            let (multiplier, limit, main) = (
                u8::try_from(m("multiplier")?).map_err(|e| e.to_string())?,
                m("limit")?,
                m("main")?,
            );
            let state = book(main, Some((multiplier, limit)))?;
            want(
                field(&state, "fee") == main,
                "a covered Main does not pay its whole fee",
            )?;
            let covered = book(limit + 300, Some((multiplier, limit)))?;
            want(
                field(&covered, "fee") == limit + 300,
                "a partly covered Main does not pay its whole fee",
            )?;
            // The hand spends the whole cover: a loss keeps nothing, a win keeps only its own fee.
            let lost = play(
                main,
                &[TEN, TEN, 7, 9],
                &[Decision::Stand],
                Some((multiplier, limit)),
                0,
            )?;
            want(lost.kept().is_none(), "the unused cover is kept")?;
            let won = play(
                main,
                &[TEN, 9, TEN, 8],
                &[Decision::Stand],
                Some((multiplier, limit)),
                0,
            )?;
            want(
                won.kept().map(|k| k.1) == Some(main),
                "the unused cover is kept",
            )?;
            Ok(vec![
                amount(main),
                amount(field(&state, "qualified")),
                amount(field(&state, "cover")),
            ])
        }
        "double_cover" => {
            says(text, &["A double covers twice, each split hand once"])?;
            let (multiplier, main) = (
                u8::try_from(m("multiplier")?).map_err(|e| e.to_string())?,
                m("main")?,
            );
            let doubled = play(
                main,
                &[6, 9, 5, 8, TEN],
                &[Decision::Double],
                Some((multiplier, main)),
                0,
            )?;
            let win = doubled.hands()[0];
            want(
                win.label == "WIN" && win.stake == 2 * main,
                "the doubled hand does not win twice the Main",
            )?;
            let profit = doubled.gross() - win.stake;
            want(
                profit == 2 * main * i64::from(multiplier),
                "a double does not cover twice",
            )?;
            // Split 8s, each drawing to 18 against 17: each hand covered once.
            let split = play(
                main,
                &[8, 9, 8, 8, TEN, TEN],
                &[Decision::Split, Decision::Stand, Decision::Stand],
                Some((multiplier, main)),
                0,
            )?;
            let boost = split.lightning.boost();
            for hand in split.hands() {
                want(
                    hand.label == "WIN"
                        && boost.addition(hand) == main * i64::from(multiplier) - main,
                    "a split hand is not covered once",
                )?;
            }
            Ok(vec![
                charge(multiplier),
                amount(main),
                amount(win.stake),
                amount(profit),
            ])
        }
        "covered_win" => {
            let (multiplier, main) = (
                u8::try_from(m("multiplier")?).map_err(|e| e.to_string())?,
                m("main")?,
            );
            let hand = play(
                main,
                &[TEN, 9, TEN, 8],
                &[Decision::Stand],
                Some((multiplier, main)),
                0,
            )?;
            let win = hand.hands()[0];
            want(
                hand.is_variant_gross(),
                "the settled gross is not Variant::gross",
            )?;
            Ok(vec![
                charge(multiplier),
                amount(main),
                amount(win.stake),
                amount(hand.gross() - win.stake),
                amount(hand.gross()),
                amount(hand.gross() - hand.paid),
                amount(hand.paid),
            ])
        }
        "covered_natural" => {
            says(
                text,
                &["covered natural pays its covered part at the charge instead of 3:2"],
            )?;
            let (multiplier, main) = (
                u8::try_from(m("multiplier")?).map_err(|e| e.to_string())?,
                m("main")?,
            );
            let hand = play(main, &[ACE, 9, TEN, 8], &[], Some((multiplier, main)), 0)?;
            // The rules paid the hand as a natural (its stake and 3:2) before the charge.
            let base: i64 = hand
                .base
                .iter()
                .filter(|s| s.hand.is_some())
                .map(|s| s.gross)
                .sum();
            want(base == main + main * 3 / 2, "the hand is not a natural")?;
            want(
                winning_category(&hand.table.settlements, &hand.table) == Some(5),
                "the natural is not in the Natural jar",
            )?;
            want(
                hand.gross() - main == main * i64::from(multiplier),
                "a covered natural does not pay at the charge",
            )?;
            Ok(vec![])
        }
        "spent_by_next_hand" => {
            says(text, &["spends the charge, whatever its result"])?;
            let (multiplier, main) = (
                u8::try_from(m("multiplier")?).map_err(|e| e.to_string())?,
                m("main")?,
            );
            for (cards, decisions) in [
                (&[TEN, TEN, 7, 9][..], &[Decision::Stand][..]),
                (&[TEN, TEN, 8, 8], &[Decision::Stand]),
                (&[TEN, 9, TEN, 8], &[Decision::Stand]),
            ] {
                let hand = play(main, cards, decisions, Some((multiplier, main * 2)), 0)?;
                want(
                    hand.kept().is_none_or(|(_, cover)| cover == main),
                    "the charge outlives the next hand",
                )?;
            }
            Ok(vec![])
        }
        "carry_life" => {
            let ordinal = check["ordinal"].as_str().ok_or("check needs `ordinal`")?;
            let epochs = Policy::edge1(Profile::Testnet).lightning_carry_life_epochs;
            let expected = ORDINALS.get(epochs as usize).copied().unwrap_or("");
            want(
                ordinal == expected,
                &format!("the charge lives {epochs} closes, not to the {ordinal}"),
            )?;
            says(text, &[&format!("{ordinal} daily close"), "your account"])?;
            Ok(vec![])
        }
        "hint_policy" => {
            says(text, &["t ", "price assumes"])?;
            let policy = quote_policy()?;
            want(
                policy == DecisionPolicy::LightningBlackjackHint,
                &format!("the price assumes {policy:?}"),
            )?;
            Ok(vec![])
        }
        "limits" => Ok(vec![amount(MINIMUM), amount(LIGHTNING_MAXIMUM)]),
        "charge_range" => {
            let all = OFFER_SETS.iter().flatten();
            let (low, high) = (
                all.clone().min().copied().unwrap_or(0),
                all.max().copied().unwrap_or(0),
            );
            Ok(vec![charge(low), charge(high)])
        }
        "insurance_even_money" => {
            says(text, &["Insurance pays 2:1 when the dealer has a natural"])?;
            says(
                text,
                &[
                    "With a natural and no kept charge, insurance pays the same as taking even money",
                    "never boosts insurance",
                ],
            )?;
            let main = m("main")?;
            let multiplier = u8::try_from(m("multiplier")?).map_err(|e| e.to_string())?;
            let partial = m("partial")?;
            want(
                partial > 0 && partial < main,
                "the partial cover is not part of the Main",
            )?;
            // Your natural against an ace, insured, the dealer's natural or not: what the hand
            // returns, under no cover, part of the Main covered and all of it.
            let returns = |boost: Option<(u8, i64)>| -> Result<(i64, i64), String> {
                let mut out = [0; 2];
                for (slot, cards) in [&[ACE, ACE, TEN, TEN][..], &[ACE, ACE, TEN, 7]]
                    .into_iter()
                    .enumerate()
                {
                    let hand = play(main, cards, &[Decision::Insure], boost, 0)?;
                    want(hand.is_variant_gross(), "the boost is not the crate's")?;
                    want(
                        hand.paid == main + main + main / 2,
                        "insured, the Main costs other than Main, fee and half the Main",
                    )?;
                    out[slot] = hand.gross();
                }
                Ok((out[0], out[1]))
            };
            let (plain_natural, plain_other) = returns(None)?;
            // Your natural pushes on the dealer's; the insurance returns its stake and twice it.
            want(
                plain_natural - main == 3 * (main / 2),
                "insurance does not pay 2:1",
            )?;
            // Even money returns twice the Main for the Main and its fee, netting nothing:
            // insured, the hand nets the same, whatever the dealer holds.
            let paid = main + main + main / 2;
            let even_money_net = 2 * main - (main + main);
            want(
                plain_natural == plain_other && plain_natural - paid == even_money_net,
                "insurance with a natural and no kept charge does not pay as even money",
            )?;
            for (what, limit) in [("part of", partial), ("all of", main)] {
                let (natural, other) = returns(Some((multiplier, limit)))?;
                want(
                    natural == plain_natural,
                    &format!("a charge covering {what} the Main boosts insurance"),
                )?;
                want(
                    other != natural,
                    &format!("a charge covering {what} the Main leaves insurance as even money"),
                )?;
            }
            let (covered_natural, covered_other) = returns(Some((multiplier, main)))?;
            Ok(vec![
                amount(main),
                amount(plain_natural),
                charge(multiplier),
                amount(covered_natural),
                amount(covered_other),
            ])
        }
        "no_edge" => {
            let reason = check["reason"].as_str().ok_or("check needs `reason`")?;
            says(text, &[reason])?;
            let disclosed = quote_disclosure()?;
            want(
                disclosed.contains(reason),
                &format!("the economy discloses '{disclosed}'"),
            )?;
            Ok(vec![])
        }
        "runs" => {
            says(text, &[UnavailableReason::DecisionOrContract.message()])?;
            want(
                craps_terminal::economy::run_pricing::availability(
                    craps_terminal::economy::quote::types::GameId::LightningBlackjack,
                ) == Err(UnavailableReason::DecisionOrContract),
                "the economy offers Runs",
            )?;
            Ok(vec![])
        }
        other => Err(format!("unknown claim '{other}'")),
    }
}

/// A 5.00 Main's quote at this table.
fn quote() -> Result<craps_terminal::economy::quote::types::Quote, String> {
    let service =
        QuoteService::embedded(Policy::edge1(Profile::Testnet)).map_err(|e| e.to_string())?;
    let mut table = LeydenTable::new(1);
    table.open(OpenContext {
        spendable: 100_000,
        backend: "local".into(),
        unit: Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 100,
        },
        seat: None,
    });
    for command in [
        GameCommand::SelectChip { value: 500 },
        GameCommand::Place {
            target: super::module::MAIN.into(),
            chips: 1,
        },
    ] {
        table.command(&command).map_err(|r| format!("{r:?}"))?;
    }
    let request = table.quote_request().map_err(|r| format!("{r:?}"))?;
    service.quote(&request).map_err(|e| format!("{e:?}"))
}

/// The quote's decision policy and the economy's own quote rows for the book, as text: priced
/// once per process (the embedded registry is parsed for it).
fn quoted() -> Result<(DecisionPolicy, String), String> {
    static QUOTED: OnceLock<Result<(DecisionPolicy, String), String>> = OnceLock::new();
    QUOTED
        .get_or_init(|| {
            let quote = quote()?;
            let policy = quote.terms.decision_policy;
            let rows = QuoteRows::new(&Ok(quote), None);
            let text = rows
                .lines(400)
                .iter()
                .flat_map(|line| line.spans.iter().map(|span| span.content.to_string()))
                .collect::<String>();
            Ok((policy, text))
        })
        .clone()
}

fn quote_policy() -> Result<DecisionPolicy, String> {
    Ok(quoted()?.0)
}

fn quote_disclosure() -> Result<String, String> {
    Ok(quoted()?.1)
}

/// Checks one line of copy: its stated rule and its worked figures.
fn line(
    at: &str,
    text: &str,
    check: &Value,
    problems: &mut Vec<String>,
    page_tokens: &mut Vec<String>,
) {
    match claim(check, text) {
        Ok(expected) => {
            let found = tokens(text);
            if found != expected {
                problems.push(format!(
                    "{at}: the copy gives {found:?}, the table {expected:?}"
                ));
            }
            page_tokens.extend(expected);
        }
        Err(problem) => problems.push(format!("{at}: {problem}")),
    }
}

/// Every string of a figure (its label, captions, chip amounts, marks, tiles) with its JSON
/// pointer inside the figure.
fn figure_strings(value: &Value, at: &str, out: &mut Vec<(String, String)>) {
    match value {
        Value::String(text) => out.push((at.to_owned(), text.clone())),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .for_each(|(i, item)| figure_strings(item, &format!("{at}/{i}"), out)),
        Value::Object(fields) => fields
            .iter()
            .filter(|(k, _)| k.as_str() != "kind" && k.as_str() != "suit")
            .for_each(|(k, v)| figure_strings(v, &format!("{at}/{k}"), out)),
        _ => {}
    }
}

/// The roles an illustration's amounts and charges may play (LJ-26, Codex eda4d14d B2).
const ROLES: [&str; 14] = [
    "main",
    "fee",
    "paid",
    "charge",
    "cover",
    "covered",
    "plain",
    "boost",
    "winnings",
    "return",
    "net",
    "jar_charge",
    "kept_charge",
    "kept_cover",
];

/// The value each role takes for an illustration's `check` (`main`, and either a held
/// `multiplier` and `limit` or the dealt `offer`), computed through the rule crate and the
/// slot's book: the Main placed in whole chips, and that Main winning a 20 against the
/// dealer's 17 (a ten and a queen, as the figures draw it). A role that the check does not
/// work (a held charge's cover without one held) is absent.
fn role_values(check: &Value) -> Result<Vec<(&'static str, String)>, String> {
    let main = int(check, "main")?;
    let held = match (check.get("multiplier"), check.get("limit")) {
        (None, None) => None,
        _ => Some((
            u8::try_from(int(check, "multiplier")?).map_err(|e| e.to_string())?,
            int(check, "limit")?,
        )),
    };
    let offer = match check.get("offer") {
        None => 0,
        Some(_) => usize::try_from(int(check, "offer")?).map_err(|e| e.to_string())?,
    };
    if offer >= OFFER_SETS.len() {
        return Err(format!("there is no offer {offer}"));
    }
    let state = book(main, held)?;
    let hand = play(main, &[TEN, 9, 12, 8], &[Decision::Stand], held, offer)?;
    let win = *hand.hands().first().ok_or("the 20 settles no hand")?;
    want(win.label == "WIN", "the 20 does not win")?;
    want(
        hand.is_variant_gross(),
        "the settled gross is not Variant::gross",
    )?;
    let boost = hand.lightning.boost();
    let mut out = vec![
        ("main", amount(field(&state, "main"))),
        ("fee", amount(field(&state, "fee"))),
        ("paid", amount(field(&state, "cost"))),
        (
            "boost",
            amount(hand.hands().iter().map(|s| boost.addition(s)).sum()),
        ),
        ("winnings", amount(hand.gross() - win.stake)),
        ("return", amount(hand.gross())),
        ("net", amount(hand.gross() - hand.paid)),
    ];
    if let Some((multiplier, _)) = held {
        out.extend([
            ("charge", charge(multiplier)),
            ("cover", amount(field(&state, "cover"))),
            ("covered", amount(field(&state, "qualified"))),
            ("plain", amount(field(&state, "ordinary"))),
        ]);
    }
    let jar =
        winning_category(&hand.table.settlements, &hand.table).ok_or("the 20 keeps no jar")?;
    out.push(("jar_charge", charge(OFFER_SETS[offer][jar])));
    if let Some((kept, cover)) = hand.kept() {
        out.extend([("kept_charge", charge(kept)), ("kept_cover", amount(cover))]);
    }
    Ok(out)
}

/// Checks a page's illustration: every figure string that carries a worked amount or charge
/// names, in `illustration.roles` under its pointer, the role of each in order, and each is
/// the value the rule crate computes for that role under `illustration.check`.
fn illustration(at: &str, page: &Value, problems: &mut Vec<String>) {
    let mut strings = vec![];
    figure_strings(&page["figure"], "", &mut strings);
    let roles = page["illustration"]["roles"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let values = role_values(&page["illustration"]["check"]);
    if let Err(problem) = &values {
        if strings.iter().any(|(_, text)| !tokens(text).is_empty()) {
            problems.push(format!("{at} illustration: {problem}"));
        }
    }
    for pointer in roles.keys() {
        if !strings.iter().any(|(p, _)| p == pointer) {
            problems.push(format!("{at} illustration: no figure string at {pointer}"));
        }
    }
    for (pointer, text) in &strings {
        let found = tokens(text);
        let named: Vec<&str> = match roles.get(pointer) {
            None if found.is_empty() => continue,
            None => {
                problems.push(format!("{at} figure {pointer}: {found:?} carries no roles"));
                continue;
            }
            Some(list) => list
                .as_array()
                .map(|l| l.iter().map(|r| r.as_str().unwrap_or("")).collect())
                .unwrap_or_default(),
        };
        if named.len() != found.len() {
            problems.push(format!(
                "{at} figure {pointer}: {} roles for {found:?}",
                named.len()
            ));
            continue;
        }
        let Ok(values) = &values else { continue };
        for (role, token) in named.iter().zip(&found) {
            if !ROLES.contains(role) {
                problems.push(format!("{at} figure {pointer}: unknown role '{role}'"));
                continue;
            }
            match values.iter().find(|(r, _)| r == role) {
                Some((_, value)) if value == token => {}
                Some((_, value)) => problems.push(format!(
                    "{at} figure {pointer}: the {role} is {value}, not {token}"
                )),
                None => problems.push(format!(
                    "{at} figure {pointer}: the illustration does not work a {role}"
                )),
            }
        }
    }
}

fn forbidden(at: &str, text: &str, problems: &mut Vec<String>) {
    let lower = text.to_lowercase();
    for word in FORBIDDEN {
        if lower.contains(word) {
            problems.push(format!(
                "{at}: '{word}' claims something of another table or a witnessed result"
            ));
        }
    }
}

/// Every problem with `guide` (the package's `guide.json`): an empty list when every worked
/// amount, charge and stated rule is the table's.
#[must_use]
pub fn verify(guide: &Value) -> Vec<String> {
    let mut problems = vec![];
    if let Some(note) = guide["note"].as_str() {
        forbidden("note", note, &mut problems);
    }
    let pages = guide["pages"].as_array().cloned().unwrap_or_default();
    if pages.is_empty() {
        problems.push("the guide has no pages".into());
    }
    for (p, page) in pages.iter().enumerate() {
        let mut page_tokens = vec![];
        for field in ["title", "pointer"] {
            forbidden(
                &format!("page {}", p + 1),
                page[field].as_str().unwrap_or(""),
                &mut problems,
            );
        }
        for (l, entry) in page["lines"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            let at = format!("page {} line {}", p + 1, l + 1);
            let text = entry["text"].as_str().unwrap_or("");
            forbidden(&at, text, &mut problems);
            line(&at, text, &entry["check"], &mut problems, &mut page_tokens);
        }
        // A figure shows only figures its page's lines prove.
        illustration(&format!("page {}", p + 1), page, &mut problems);
        let mut strings = vec![];
        figure_strings(&page["figure"], "", &mut strings);
        for (_, text) in strings {
            forbidden(&format!("page {} figure", p + 1), &text, &mut problems);
            for token in tokens(&text) {
                if !page_tokens.contains(&token) {
                    problems.push(format!(
                        "page {} figure: {token} is not worked on its page",
                        p + 1
                    ));
                }
            }
        }
    }
    for (r, row) in guide["about"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let at = format!("about row {}", r + 1);
        let text = row["text"].as_str().unwrap_or("");
        forbidden(&at, text, &mut problems);
        forbidden(&at, row["term"].as_str().unwrap_or(""), &mut problems);
        line(&at, text, &row["check"], &mut problems, &mut vec![]);
    }
    problems
}
