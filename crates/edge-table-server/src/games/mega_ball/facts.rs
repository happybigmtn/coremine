//! Gilt Ball's draw facts (ADR 0001, its normative shape; grill Q72–Q81, F32, F46): the
//! consequences of the rules after every step of a drawn round, computed once at commit so the
//! browser marks, rules, sorts and shows the wanted balls without holding a rule.
//!
//! Every amount and line comes from the rule crate's public functions (`Round::uncapped_returns`,
//! `Card::lines`, `Round::returns`, `line_cells`) on hypothetical rounds: the drawn prefix, plus
//! one candidate ball when asking what the next ball would add. A step's round carries only the
//! gilt balls already drawn (`megas: []` during the twenty, the first i at gilt step i), because
//! `uncapped_returns` counts every gilt number as drawn (F46). No line geometry, pay table or cap
//! is written again here.
use craps_terminal::mega_ball::rules::{line_cells, Card, Mega, Round};
use serde::{
    de::{MapAccess, Visitor},
    ser::SerializeMap,
    Deserialize, Deserializer, Serialize, Serializer,
};
use std::{collections::BTreeMap, fmt, marker::PhantomData};

/// The shape's version (ADR 0001).
pub const VERSION: u8 = 1;
/// The most wanted balls a step names.
pub const MAX_WANTED: usize = 6;
/// The balls of the twenty, before the gilt round.
const BALLS: usize = 20;
/// The highest ball number.
const TOP_BALL: u8 = 51;
/// The lines of a card, numbered as `line_cells` numbers them.
const LINES: usize = 12;

/// A step's kind, in the order the draw reveals them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    Start,
    Ball,
    Dial,
    Gilt,
}

/// One ball the next draw would pay for: what the round's uncapped total would gain, and the
/// card gaining most (ties to the earlier card).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
    pub ball: u8,
    pub adds: i64,
    pub card: String,
}

/// The facts after one step (ADR 0001's `Step`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub kind: StepKind,
    pub index: u8,
    /// Lines newly complete at this step, `[card, line]`.
    pub lines: Vec<(String, usize)>,
    /// Cards newly multiplied at this step (gilt steps only), `[card, multiplier]`.
    pub gilded: Vec<(String, u16)>,
    /// The round's uncapped running total after this step.
    pub total: i64,
    /// At most six, adds descending, then ball ascending.
    pub wanted: Vec<Wanted>,
    /// `[min, max]` of `adds` over every ball that would add; `None` when none would.
    pub range: Option<(i64, i64)>,
    /// Each card one ball from a line after this step: the most one ball adds to it.
    pub near: CardMap<i64>,
}

/// The draw facts of one round (ADR 0001's `DrawFacts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawFacts {
    pub version: u8,
    pub steps: Vec<Step>,
    /// Per card, one character `'0'..'5'` per step: the fewest unmarked cells on any line.
    pub need: CardMap<String>,
    /// The shared round cap divided the returns (`Round::returns` differs from the uncapped).
    pub capped: bool,
}

/// A JSON object keyed by card ID that keeps purchase order on the wire.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CardMap<T>(pub Vec<(String, T)>);

impl<T> CardMap<T> {
    /// The value for `card`, if any.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "only tests look up one card's value")
    )]
    pub fn get(&self, card: &str) -> Option<&T> {
        self.0.iter().find(|(id, _)| id == card).map(|(_, v)| v)
    }
}

impl<T: Serialize> Serialize for CardMap<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for CardMap<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
            type Value = CardMap<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object keyed by card ID")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = access.next_entry()? {
                    entries.push(entry);
                }
                Ok(CardMap(entries))
            }
        }
        deserializer.deserialize_map(Entries(PhantomData))
    }
}

/// What the next ball would be, after a step.
#[derive(Clone, Copy)]
enum Next {
    /// A ball whose multiplier is not yet known (during the twenty, and before a dial): its
    /// lines at the gilt balls already drawn, appended to the balls.
    Plain,
    /// The gilt ball whose multiplier the dial has just landed.
    Gilt(u16),
    /// Nothing more is drawn.
    Nothing,
}

/// The drawn state after a step: a hypothetical round of the drawn prefix.
struct State {
    kind: StepKind,
    index: u8,
    balls: Vec<u8>,
    megas: Vec<Mega>,
    next: Next,
}

impl State {
    fn drawn(&self) -> Vec<u8> {
        self.balls
            .iter()
            .copied()
            .chain(self.megas.iter().map(|m| m.number))
            .collect()
    }
}

/// The steps of `round`: start, the twenty, then a dial and a gilt step per gilt ball.
fn states(round: &Round) -> Vec<State> {
    let gilt = round.megas.len();
    let mut out = Vec::with_capacity(1 + BALLS + 2 * gilt);
    out.push(State {
        kind: StepKind::Start,
        index: 0,
        balls: Vec::new(),
        megas: Vec::new(),
        next: Next::Plain,
    });
    for (k, index) in (1..=BALLS).zip(1u8..) {
        out.push(State {
            kind: StepKind::Ball,
            index,
            balls: round.balls[..k].to_vec(),
            megas: Vec::new(),
            next: Next::Plain,
        });
    }
    for (i, index) in (0..gilt).zip(1u8..) {
        out.push(State {
            kind: StepKind::Dial,
            index,
            balls: round.balls.clone(),
            megas: round.megas[..i].to_vec(),
            next: Next::Gilt(round.megas[i].multiplier),
        });
        out.push(State {
            kind: StepKind::Gilt,
            index,
            balls: round.balls.clone(),
            megas: round.megas[..=i].to_vec(),
            next: if i + 1 < gilt {
                Next::Plain
            } else {
                Next::Nothing
            },
        });
    }
    out
}

/// The per-card uncapped returns of `cards` at `balls` and `megas`, through the crate.
fn returns(cards: Vec<Card>, stake_cents: i64, balls: Vec<u8>, megas: Vec<Mega>) -> Vec<i64> {
    Round {
        cards,
        stake_cents,
        balls,
        megas,
    }
    .uncapped_returns()
}

/// The fewest unmarked cells on any of `card`'s lines at `drawn` (the free centre is marked).
fn need(card: &Card, drawn: &[u8]) -> usize {
    (0..LINES)
        .map(|line| {
            line_cells(line)
                .into_iter()
                .filter(|i| card.numbers[*i] != 0 && !drawn.contains(&card.numbers[*i]))
                .count()
        })
        .min()
        .unwrap_or(0)
}

/// Computes the draw facts of a drawn, valid `round` whose cards `ids` name in purchase order.
///
/// # Errors
/// When the round is not one the rules accept, or `ids` does not name each card once.
pub fn facts(ids: &[String], round: &Round) -> Result<DrawFacts, String> {
    let credited = round.returns()?;
    if ids.len() != round.cards.len() {
        return Err(format!(
            "{} card IDs for {} cards",
            ids.len(),
            round.cards.len()
        ));
    }
    let capped = credited != round.uncapped_returns();
    let mut steps = Vec::new();
    let mut need_chars = vec![String::new(); ids.len()];
    let mut before_lines: Vec<Vec<usize>> = vec![Vec::new(); ids.len()];
    let mut boosts = vec![1_i64; ids.len()];
    for state in states(round) {
        let drawn = state.drawn();
        let base = returns(
            round.cards.clone(),
            round.stake_cents,
            state.balls.clone(),
            state.megas.clone(),
        );
        let mut lines = Vec::new();
        for (c, card) in round.cards.iter().enumerate() {
            let now = card.lines(&drawn);
            for line in now.iter().filter(|l| !before_lines[c].contains(l)) {
                lines.push((ids[c].clone(), *line));
            }
            before_lines[c] = now;
            need_chars[c].push(char::from(
                b'0' + u8::try_from(need(card, &drawn)).unwrap_or(5),
            ));
        }
        let gilded = gilded(ids, round, &state, &base, &mut boosts);
        let (wanted, range, near) = wanted(ids, round, &state, &drawn, &base);
        steps.push(Step {
            kind: state.kind,
            index: state.index,
            lines,
            gilded,
            total: base.iter().sum(),
            wanted,
            range,
            near,
        });
    }
    Ok(DrawFacts {
        version: VERSION,
        steps,
        need: CardMap(ids.iter().cloned().zip(need_chars).collect()),
        capped,
    })
}

/// At a gilt step, the cards whose multiplier rose, with the multiplier they now carry. A
/// card's multiplier is its return at the gilt balls drawn so far over its return with those
/// numbers drawn as plain balls (the same lines, unboosted). The rise can come from a gilt ball
/// of a lower multiplier than an earlier one, when it completes the line that earlier gilt
/// number lies on.
fn gilded(
    ids: &[String],
    round: &Round,
    state: &State,
    base: &[i64],
    boosts: &mut [i64],
) -> Vec<(String, u16)> {
    if state.kind != StepKind::Gilt {
        return Vec::new();
    }
    let plain = returns(
        round.cards.clone(),
        round.stake_cents,
        state.drawn(),
        Vec::new(),
    );
    let mut out = Vec::new();
    for (c, (with, plain)) in base.iter().zip(plain).enumerate() {
        let boost = if plain > 0 { with / plain } else { 1 };
        if boost > boosts[c] {
            boosts[c] = boost;
            out.push((ids[c].clone(), u16::try_from(boost).unwrap_or(u16::MAX)));
        }
    }
    out
}

type Wants = (Vec<Wanted>, Option<(i64, i64)>, CardMap<i64>);

/// What each next ball would add after `state`. Only a ball that completes a line can change a
/// card's return (an undrawn number lies on no complete line, so it gilds nothing without
/// completing one), so the candidates are the last unmarked cells of need-1 lines and each is
/// priced on the cards it completes a line on; the brute force over every ball and the whole
/// book is the tests' (Q78).
fn wanted(ids: &[String], round: &Round, state: &State, drawn: &[u8], base: &[i64]) -> Wants {
    let mut on: BTreeMap<u8, Vec<usize>> = BTreeMap::new();
    if !matches!(state.next, Next::Nothing) {
        for (c, card) in round.cards.iter().enumerate() {
            for line in 0..LINES {
                let mut open = line_cells(line)
                    .into_iter()
                    .map(|i| card.numbers[i])
                    .filter(|n| *n != 0 && !drawn.contains(n));
                if let (Some(n), None) = (open.next(), open.next()) {
                    let cards = on.entry(n).or_default();
                    if cards.last() != Some(&c) {
                        cards.push(c);
                    }
                }
            }
        }
    }
    let mut all = Vec::new();
    let mut near: Vec<Option<i64>> = vec![None; ids.len()];
    // `near` names only the cards one ball from a line (need 1), not those already holding one.
    let near_line = round
        .cards
        .iter()
        .map(|card| need(card, drawn) == 1)
        .collect::<Vec<_>>();
    for (ball, cards) in on.into_iter().filter(|(b, _)| (1..=TOP_BALL).contains(b)) {
        let subset = cards.iter().map(|c| round.cards[*c].clone()).collect();
        let (balls, megas) = if let Next::Gilt(multiplier) = state.next {
            let mut megas = state.megas.clone();
            megas.push(Mega {
                number: ball,
                multiplier,
            });
            (state.balls.clone(), megas)
        } else {
            let mut balls = state.balls.clone();
            balls.push(ball);
            (balls, state.megas.clone())
        };
        let after = returns(subset, round.stake_cents, balls, megas);
        let mut adds = 0;
        let mut best: Option<(usize, i64)> = None;
        for (c, value) in cards.iter().zip(after) {
            let gain = value - base[*c];
            adds += gain;
            if best.is_none_or(|(_, b)| gain > b) {
                best = Some((*c, gain));
            }
            if gain > 0 && near_line[*c] {
                near[*c] = Some(near[*c].map_or(gain, |n| n.max(gain)));
            }
        }
        if let (true, Some((card, _))) = (adds > 0, best) {
            all.push(Wanted {
                ball,
                adds,
                card: ids[card].clone(),
            });
        }
    }
    let range = all
        .iter()
        .map(|w| w.adds)
        .min()
        .zip(all.iter().map(|w| w.adds).max());
    all.sort_by(|a, b| b.adds.cmp(&a.adds).then(a.ball.cmp(&b.ball)));
    all.truncate(MAX_WANTED);
    let near = CardMap(
        ids.iter()
            .zip(near)
            .filter_map(|(id, n)| n.map(|n| (id.clone(), n)))
            .collect(),
    );
    (all, range, near)
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;
