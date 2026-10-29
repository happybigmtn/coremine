//! A hand's public projection. Rules, draws and money remain in the Rust rule crate.
//! Every offset is the hand's cadence's (LJ-07 Normal, LJ-09 Turbo; `cadence.rs`), from the
//! stage's anchor: the rate the hand was committed at, kept through all its stages.
use super::{
    book,
    cadence::{Cadence, Clock, Slot},
    carry::HeldCarry,
    module::{LeydenTable, MAIN},
    offers::{self, Action},
    refusals::RoundRefusal,
};
use crate::{
    backend::BackendRefusal,
    cards::{CardFamily, PublicCard, ShoeView},
    decide::{added_stake, DecideRefusal, Offer},
    game::GameModule,
    protocol::{EventBody, PublicBook, Refusal},
    seat::{journal_mark, journaled_live_limit, Step, TableSeat},
};
use craps_terminal::blackjack::economy::{contingent, winning_category, Boost, Variant};
use craps_terminal::blackjack::rules::{
    score, Bet, Card, Decision, Hand, Phase, Settlement, Table,
};
use craps_terminal::economy::{
    journal::events::StakeKind,
    quote::shoe::ShoeState,
    units::{BookId, CarryMultiplier, Cents},
};
use craps_terminal::lightning_blackjack::{rules::Lightning, strategy};
use serde_json::{json, Value};

pub(super) struct Round {
    pub book: BookId,
    pub main: i64,
    pub fee: i64,
    pub boost: Boost,
    pub revision: u32,
    /// The rate's cadence the hand was committed at; every stage of the hand plays it.
    pub cadence: Cadence,
    /// The accepted insurance answer's peek found no dealer natural, whatever phase follows;
    /// never inferred by clients. Published from the check line's start for the rest of the hand.
    pub peek_no_natural: bool,
    /// The accepted insurance answer's peek found the dealer's natural (LJ-33): published from
    /// the start of the check line, for the rest of the hand.
    pub peek_natural: bool,
}

const FAMILY: CardFamily = CardFamily::CLUBS_DIAMONDS_HEARTS_SPADES;

pub(super) fn public(card: Card) -> PublicCard {
    FAMILY
        .card(card.rank, card.suit)
        .unwrap_or_else(|| unreachable!("the rule crate deals valid cards"))
}

/// A hand's figure as the table prints it (LJ-03): the crate's `score`, both values while an
/// ace counts eleven (`7 / 17`), one for any twenty-one. The browser prints this verbatim and
/// never subtracts a soft ace itself (spec "The browser computes nothing").
#[must_use]
pub fn printed(cards: &[Card]) -> String {
    let (total, soft) = score(cards);
    if soft && total < 21 {
        format!("{} / {total}", total - 10)
    } else {
        total.to_string()
    }
}

pub(super) fn id(hand: usize) -> String {
    format!("hand-1/{}", hand + 1)
}

/// The jar a hand's first `cards` cards would win (Q75, F1): the crate's own settlement of
/// that prefix against a busted dealer, read through `winning_category` (the public face
/// of the private `economy::category`, CR-LJ2). `None` once the prefix is bust.
#[must_use]
pub fn jar(table: &Table, hand: usize, cards: usize) -> Option<usize> {
    let model = table.seats.first()?.hands.get(hand)?;
    if cards == 0 || cards > model.cards.len() {
        return None;
    }
    let mut probe = Table::new(0);
    probe.seats[0].hands = vec![Hand {
        cards: model.cards[..cards].to_vec(),
        stake: 1,
        stood: true,
        from_split: model.from_split,
        cash_out_gross: None,
    }];
    // Ten, six, ten: 26, a bust that is not a natural and draws no more.
    probe.dealer = [10, 6, 10].map(|rank| Card { rank, suit: 0 }).to_vec();
    probe.phase = Phase::Dealer;
    winning_category(&probe.projected_settlements()?, &probe)
}

/// The dealer's `natural` and `bust` as the rule crate settles them (it has no public
/// predicate): an insured natural against the dealer's cards is paid its insurance only
/// against a dealer natural, and a stood 4 (beneath every finished dealer hand) wins only
/// against a dealer bust. A dealer that would still draw for the 4 is under 17, not bust.
#[must_use]
pub fn dealer_flags(table: &Table) -> (bool, bool) {
    let probe = |ranks: [u8; 2], insurance: i64| {
        let mut probe = Table::new(0);
        probe.seats[0].hands = vec![Hand {
            cards: ranks.map(|rank| Card { rank, suit: 0 }).to_vec(),
            stake: 1,
            stood: true,
            from_split: false,
            cash_out_gross: None,
        }];
        probe.seats[0].insurance = insurance;
        probe.dealer.clone_from(&table.dealer);
        probe.phase = Phase::Dealer;
        probe.projected_settlements().unwrap_or_default()
    };
    let natural = probe([1, 13], 1)
        .iter()
        .any(|result| result.hand.is_none() && result.gross > 0);
    let bust = probe([2, 2], 0)
        .iter()
        .any(|result| result.hand.is_some() && result.gross > result.stake);
    (natural, bust)
}

/// Cards in a fresh shoe of the rule crate's table (it has no public constant; LJ-02 review).
fn shoe_size() -> u32 {
    static SIZE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *SIZE.get_or_init(|| Table::new(0).unseen().total())
}

/// Decks in that shoe.
fn decks() -> u16 {
    u16::try_from(shoe_size() / 52).unwrap_or(u16::MAX)
}

/// The offer category the rules give a natural: the battery's sixth jar.
pub const NATURAL: usize = 5;

/// No Boost is serialized: its private offer must never ride in the consumed charge.
pub(super) fn consumed(boost: Boost) -> Value {
    if boost.carry().is_held() {
        json!({
            "multiplier": boost.multiplier,
            "limit": boost.limit,
            "qualified": boost.eligible,
            "ordinary": boost.stake - boost.eligible,
        })
    } else {
        Value::Null
    }
}

/// The charge the hand earns: `Variant::earned`'s multiplier at the best winning hand's
/// jar, kept up to this hand's fee (ADR 0004).
pub(super) fn earned(
    table: &Table,
    round: &Round,
    results: &[Settlement],
    carry: Option<CarryMultiplier>,
) -> Value {
    match (winning_category(results, table), carry) {
        (Some(category), Some(multiplier)) => json!({
            "category": category,
            "multiplier": multiplier.0,
            "limit": round.fee,
        }),
        _ => Value::Null,
    }
}

fn status(table: &Table, index: usize, cards: &[Card], stood: bool) -> &'static str {
    let total = score(cards).0;
    if total > 21 {
        "bust"
    } else if jar(table, index, cards.len()) == Some(5) {
        "natural"
    } else if total == 21 {
        "21"
    } else if stood {
        "stood"
    } else {
        "playing"
    }
}

fn walk(table: &Table, index: usize, cards: &[Card]) -> Vec<Value> {
    (1..=cards.len())
        .map(|count| {
            let total = score(&cards[..count]).0;
            json!({
                "cards": count,
                "total": total,
                "printed": printed(&cards[..count]),
                "bust": total > 21,
                "jar": jar(table, index, count),
            })
        })
        .collect()
}

pub(super) fn game_state(
    table: &Table,
    lightning: &Lightning,
    round: &Round,
    hole_down: bool,
    unavailable: Value,
) -> Value {
    let hands: Vec<Value> = table.seats[0]
        .hands
        .iter()
        .enumerate()
        .map(|(index, hand)| {
            let (total, soft) = score(&hand.cards);
            json!({
                "id": id(index),
                "total": total,
                "soft": soft,
                "printed": printed(&hand.cards),
                "status": status(table, index, &hand.cards, hand.stood),
                "stake": hand.stake,
                "doubled": hand.stake == round.main * 2,
                "from_split": hand.from_split,
                "jar": jar(table, index, hand.cards.len()),
                "walk": walk(table, index, &hand.cards),
            })
        })
        .collect();
    let dealer = if hole_down {
        &table.dealer[..table.dealer.len().min(1)]
    } else {
        &table.dealer
    };
    let stage = match table.phase {
        Phase::Insurance => "insurance",
        Phase::Player => "player",
        Phase::Dealer => "dealer",
        Phase::Settled => "settled",
        _ => "deal",
    };
    let mut state = json!({
        "offer": lightning.quotes,
        "consumed": consumed(round.boost),
        "hands": hands,
        "turn": table.turn.map(|(_, hand)| id(hand)),
        "stage": stage,
        "peek_no_natural": round.peek_no_natural,
        "peek_natural": round.peek_natural,
        "dealer_total": score(dealer).0,
        // The hand's fee, charged with the Main at the deal: the spot prints it while the hand
        // plays (LJ-03).
        "fee": round.fee,
        // The rate the hand was committed at (LJ-36): every stage of the hand plays it, and a
        // page that reloads mid-hand plans the rest at it. Never `Snapshot.rate`, the next
        // hand's, which may already have changed.
        "rate": round.cadence.rate.name(),
    });
    state["unavailable"] = unavailable;
    if matches!(table.phase, Phase::Insurance | Phase::Player) {
        state["adds"] = offers::adds(table);
        assert_eq!(
            lightning.quotes, lightning.round_offer,
            "advice uses the published offer"
        );
        let advice = strategy::advise(table, lightning, true).and_then(Action::from_decision);
        state["advice"] = json!(advice.map(Action::word));
    }
    state
}

/// A card stamped at its landing: `at` is when it lands, from the stage's anchor.
fn dealt(spot: String, index: usize, card: Option<Card>, at: u64) -> Step {
    Step::Dealt {
        spot,
        index: u32::try_from(index).unwrap_or(u32::MAX),
        card: card.map(public),
        offset_ms: at,
    }
}

/// A player card's slot: its hand's fan, the split fans once the hand is split.
fn hand_slot(table: &Table, hand: usize, index: usize) -> Slot {
    Slot::Hand {
        hand,
        index,
        split: table.seats[0].hands.len() > 1,
    }
}

/// The opening, strictly serial (P1, dealer up, P2, the hole face down), each card flying after
/// the one before has landed (grill log Q159).
pub(super) fn deal(table: &Table, clock: &mut Clock) -> Vec<Step> {
    let cards = &table.seats[0].hands[0].cards;
    vec![
        dealt(
            id(0),
            0,
            cards.first().copied(),
            clock.land(hand_slot(table, 0, 0)),
        ),
        dealt(
            "dealer".into(),
            0,
            table.dealer.first().copied(),
            clock.land(Slot::Dealer { index: 0 }),
        ),
        dealt(
            id(0),
            1,
            cards.get(1).copied(),
            clock.land(hand_slot(table, 0, 1)),
        ),
        dealt(
            "dealer".into(),
            1,
            None,
            clock.land(Slot::Dealer { index: 1 }),
        ),
    ]
}

pub(super) fn drawn(table: &Table, hand: usize, clock: &mut Clock) -> Vec<Step> {
    let model = &table.seats[0].hands[hand];
    let index = model.cards.len() - 1;
    vec![dealt(
        id(hand),
        index,
        model.cards.last().copied(),
        clock.land(hand_slot(table, hand, index)),
    )]
}

/// The split: the second card lifts to the new hand (190 ms), then each hand's second card.
pub(super) fn split(table: &Table, clock: &mut Clock) -> Vec<Step> {
    let hands = &table.seats[0].hands;
    let lift = clock.cadence().split_lift_and_place;
    vec![
        dealt(id(1), 0, hands[1].cards.first().copied(), clock.hold(lift)),
        dealt(
            id(0),
            1,
            hands[0].cards.get(1).copied(),
            clock.land(hand_slot(table, 0, 1)),
        ),
        dealt(
            id(1),
            1,
            hands[1].cards.get(1).copied(),
            clock.land(hand_slot(table, 1, 1)),
        ),
    ]
}

/// The dealer's turn after the last decision: the 1000 ms hold (an insurance answer's check
/// line stands for it, `peeked`), the camera to the dealer, the hole card's 350 ms turn (its
/// stamp the turn's start), the 500 ms hold before any draw and each draw serially.
pub(super) fn dealer(table: &Table, clock: &mut Clock, peeked: bool) -> Vec<Step> {
    let c = *clock.cadence();
    let turn = clock.hold(
        if peeked {
            0
        } else {
            c.wait_after_last_decision
        } + c.camera_seat_to_dealer,
    );
    let mut steps = vec![Step::Turned {
        spot: "dealer".into(),
        index: 1,
        card: public(table.dealer[1]),
        offset_ms: turn,
    }];
    clock.hold(c.hole_card_reveal);
    if table.dealer.len() > 2 {
        clock.hold(c.wait_after_hole_before_draws);
    }
    for (index, card) in table.dealer.iter().enumerate().skip(2) {
        let at = clock.land(Slot::Dealer { index });
        steps.push(dealt("dealer".into(), index, Some(*card), at));
    }
    steps
}

/// Fresh composition minus public cards only: the hidden hole is still unseen (Q143-144).
pub(super) fn shoe(table: &Table, hole_down: bool) -> ShoeView {
    let mut composition = ShoeState::fresh(decks());
    let players = table.seats[0].hands.iter().flat_map(|hand| &hand.cards);
    let dealer = table
        .dealer
        .iter()
        .take(if hole_down { 1 } else { table.dealer.len() });
    let mut dealt = 0;
    for card in players.chain(dealer) {
        composition.counts[usize::from(card.rank - 1)][usize::from(card.suit)] -= 1;
        dealt += 1;
    }
    ShoeView {
        decks: decks(),
        remaining: shoe_size() - dealt,
        dealt,
        burned: 0,
        burn_card: None,
        cut_reached: false,
        shoe: u32::try_from(table.round).unwrap_or(u32::MAX),
        unseen: FAMILY.unseen(&composition),
    }
}

/// CR-LJ2 §4 fallback, exactly the allocation of `craps_terminal::blackjack::economy::Boost::addition`.
#[must_use]
pub fn covered(boost: Boost, result: &Settlement) -> i64 {
    if boost.stake > 0 {
        result.stake * boost.eligible / boost.stake
    } else {
        0
    }
}

pub(super) fn outcome(
    table: &Table,
    round: &Round,
    results: &[Settlement],
    carry: Option<CarryMultiplier>,
) -> (Value, PublicBook) {
    let hands: Vec<Value> = results
        .iter()
        .filter_map(|result| {
            let index = result.hand?;
            let hand = table.seats[result.seat].hands.get(index)?;
            let covered = covered(round.boost, result);
            let boost = round.boost.addition(result);
            Some(json!({
                "id": id(index),
                "cards": hand.cards.iter().copied().map(public).collect::<Vec<_>>(),
                "total": score(&hand.cards).0,
                "result": result.label,
                "stake": result.stake,
                "doubled": result.stake == round.main * 2,
                "from_split": hand.from_split,
                "base_gross": result.gross,
                "covered": covered,
                "plain": result.stake - covered,
                "boost": boost,
                // What the hand won over its stake (0 on a push or a loss), for the
                // browser's money-first result line (LJ-03).
                "won": (result.gross + boost - result.stake).max(0),
                // The hand's final gross return (base plus boost), so the Last round receipt
                // prints a Rust figure and adds nothing (LJ-22, codex-e03e9533 B2).
                "returns": result.gross + boost,
                "jar": jar(table, index, hand.cards.len()),
                // Whether the rules pay the hand as a natural (the offer's sixth category), so
                // the browser words NATURAL from a served fact (LJ-03).
                "natural": winning_category(std::slice::from_ref(result), table) == Some(NATURAL),
            }))
        })
        .collect();
    let insurance = results
        .iter()
        .find(|result| result.hand.is_none() && result.label.contains("Insurance"))
        .map(|result| json!({"stake": result.stake, "gross": result.gross}));
    let gross = Variant::Lightning(round.boost).gross(results);
    let principal: i64 = results.iter().map(|result| result.stake).sum();
    let (natural, bust) = dealer_flags(table);
    let dealer = json!({
        "cards": table.dealer.iter().copied().map(public).collect::<Vec<_>>(),
        "total": score(&table.dealer).0,
        "natural": natural,
        "bust": bust,
    });
    (
        json!({
            "dealer": dealer,
            "hands": hands,
            "insurance": insurance,
            "fee": round.fee,
            "offer": round.boost.offer,
            "consumed": consumed(round.boost),
            "earned": earned(table, round, results, carry),
            "gross": gross,
            "net": gross - principal - round.fee,
        }),
        PublicBook::from([(MAIN.into(), gross)]),
    )
}

/// What the ledger has recorded as added to `book` (Double, Split, Insure) so far.
fn added_so_far(seat: &TableSeat, book: BookId) -> i64 {
    seat.wallet()
        .economy()
        .state()
        .books
        .get(&book)
        .map_or(0, |record| record.added_stake.0)
}

fn rule(error: impl std::fmt::Display) -> Refusal {
    Refusal::new("table_rule", error.to_string(), None)
}

impl LeydenTable {
    fn seat(&self) -> Result<&TableSeat, Refusal> {
        self.seat.as_ref().ok_or_else(|| {
            Refusal::new("table_unavailable", crate::game::NOT_ON_THIS_NETWORK, None)
        })
    }

    // F8: a native mid-hand reshuffle cannot silently substitute a new shoe. Private
    // composition is inspected only internally, never returned while the hole is down.
    fn ensure_shoe(&self) -> Result<(), Refusal> {
        let drawn = self.table.dealer.len()
            + self
                .table
                .seats
                .iter()
                .flat_map(|seat| &seat.hands)
                .map(|hand| hand.cards.len())
                .sum::<usize>();
        if usize::try_from(self.table.unseen().total()).unwrap_or_default() + drawn
            == usize::try_from(shoe_size()).unwrap_or_default()
        {
            Ok(())
        } else {
            Err(rule("Unexpected shoe replacement during a hand"))
        }
    }

    fn sync_balance(&mut self) {
        if let Some(seat) = &self.seat {
            self.table.balance = seat.available();
        }
    }

    fn room(&self) -> i64 {
        match (&self.seat, &self.round) {
            (Some(seat), Some(round)) => seat.wallet().contingent_room(round.book).0,
            _ => 0,
        }
    }

    pub(super) fn in_hand_state(&mut self, hole_down: bool) -> Value {
        self.sync_balance();
        let room = self.room();
        let unavailable = offers::unavailable(&mut self.table, room);
        self.round.as_ref().map_or(Value::Null, |round| {
            game_state(&self.table, &self.lightning, round, hole_down, unavailable)
        })
    }

    pub(super) fn movement_steps(&mut self) -> Vec<EventBody> {
        let revision = self.round.as_ref().map(|round| round.revision);
        if let Some(revision) = revision {
            let state = self.in_hand_state(true);
            let room = self.room();
            let offers = offers::offers(&mut self.table, room);
            vec![
                EventBody::GameState {
                    state,
                    reveal_at: None,
                },
                EventBody::Offered {
                    intent: None,
                    offers,
                    revision,
                },
            ]
        } else {
            let state = self.game_state();
            self.tell();
            vec![EventBody::GameState {
                state,
                reveal_at: None,
            }]
        }
    }

    /// Replays the placement list onto the same chance lineage, with its fee reserved once.
    fn stake_live(&mut self) -> Result<(), Refusal> {
        self.table.clear().map_err(rule)?;
        self.table.balance = self.seat()?.available();
        for amount in self.placements() {
            self.table.place(0, Bet::Main, amount).map_err(rule)?;
            self.table.balance -= book::fee_of(amount);
        }
        self.write_book();
        self.table.can_deal().map_err(rule)
    }

    /// A DEAL refused with the betting state as the table reads it now: bets reopen on the
    /// same wager, and the carry, its cover and any departure notice are published first.
    fn refused_showing(&mut self, refusal: RoundRefusal) -> Vec<Step> {
        self.refused_with_state(refusal.into())
    }

    /// [`Self::refused_showing`] of a fault the hand met before any card was public (a stake
    /// the wallet no longer holds, after another session's withdrawal): the core refuses
    /// the DEAL's intent with it as it would the error itself.
    pub(super) fn refused_showing_fault(&mut self, fault: Refusal) -> Vec<Step> {
        self.table.clear().ok();
        self.refused_with_state(BackendRefusal {
            reason: fault.reason,
            rule: fault.rule,
            live_limit: fault.live_limit,
        })
    }

    fn refused_with_state(&mut self, refusal: BackendRefusal) -> Vec<Step> {
        self.book.release();
        let state = self.game_state();
        self.tell();
        vec![
            Step::GameState {
                state,
                offset_ms: None,
            },
            Step::Refused(refusal),
        ]
    }

    /// The explicitly allowed CR-LJ2 fallback. The native variant commit is still private;
    /// generic commitment and a single `add_stake` per paid decision preserve the money seam.
    pub(super) fn play_hand(&mut self, cadence: Cadence) -> Result<Vec<Step>, Refusal> {
        // The economy plays one hand of this game at a time per account (Q57). The quote
        // request is built on the carry read now; a book shown under another one is shown
        // again and committed only on the next DEAL (ADR 0002, grill log Q58).
        let refused = |table: &mut Self, refusal: RoundRefusal| {
            table.book.release();
            Ok(vec![Step::Refused(refusal.into())])
        };
        if self.settle_owed().is_err() {
            return refused(self, RoundRefusal::PayableOwed);
        }
        if self.carry_ledger().open_round(self.own_book()).is_some() {
            // The other session's hand may have redeemed the charge this book was composed
            // under: the refusal shows the carry the ledger holds now, the covered part
            // allocated again and the departure notice, the wager unchanged (Codex df9c20c0
            // B3).
            self.read_carry();
            return Ok(self.refused_showing(RoundRefusal::RoundElsewhere));
        }
        // The baseline is the carry the player was last shown, not one a recovery installed
        // since (the shared core's commit recovery syncs the carry: Codex 4272183c B1).
        let shown = self.keeper.published().map(HeldCarry::price);
        self.read_carry();
        if let Err(refusal) = self.priceable() {
            return refused(self, refusal);
        }
        if self.keeper.held().map(HeldCarry::price) != shown {
            return Ok(self.refused_showing(RoundRefusal::CarryChanged));
        }
        self.stake_live()?;
        let offer = self.lightning.pending_offer();
        self.lightning.freeze(&self.table, offer);
        let boost = self.lightning.boost();
        let variant = Variant::Lightning(boost);
        let request = variant.request(&self.table);
        // The journal's numeric limit rides on the public refusal (Codex a69806cd B2).
        let from = journal_mark(self.seat()?.wallet());
        let admitted = self.seat()?.commit(request, &variant.rules());
        let (book, accepted) = match admitted {
            Ok(Ok(accepted)) => accepted,
            Ok(Err(reason)) => {
                self.table.clear().map_err(rule)?;
                self.book.release();
                let mut refused = Step::refused(
                    reason,
                    craps_terminal::economy::adapter::refusal_text(reason),
                );
                if let Step::Refused(refusal) = &mut refused {
                    refusal.live_limit = journaled_live_limit(self.seat()?.wallet(), from, reason);
                }
                return Ok(vec![refused]);
            }
            Err(error) => {
                self.table.clear().map_err(rule)?;
                self.book.release();
                return Err(error);
            }
        };
        self.accepted();
        // The hand holds the carry it redeemed: it has not gone to another session.
        let mut keeper = std::mem::take(&mut self.keeper);
        keeper.spent_here(self.carry_ledger());
        self.keeper = keeper;
        // Freeze -> acceptance -> publish: no Debug/Serialize of Lightning or Boost here.
        self.lightning.publish_offer();
        let round = Round {
            book,
            main: boost.stake,
            fee: self.lightning.round_fee,
            boost,
            revision: 0,
            cadence,
            peek_no_natural: false,
            peek_natural: false,
        };
        // `committed` clears the snapshot's cards: the last hand no longer rests on the table.
        self.resting = None;
        let mut steps = vec![
            accepted,
            Step::GameState {
                state: json!({"offer": self.lightning.quotes, "consumed": consumed(boost)}),
                offset_ms: Some(0),
            },
        ];
        let opened = self
            .table
            .deal()
            .map_err(rule)
            .and_then(|()| self.ensure_shoe());
        if let Err(fault) = opened {
            return self.void_before_chance(book, fault);
        }
        self.round = Some(round);
        // The fresh view includes only the three face-up opening cards, never the hole.
        steps.push(Step::Shoe {
            view: shoe(&self.table, true),
            offset_ms: Some(0),
        });
        // The charge (EDGE's, from the offer at 0) fills before the first card leaves the shoe.
        let mut clock = Clock::new(cadence);
        clock.hold(cadence.charge_ms());
        steps.extend(deal(&self.table, &mut clock));
        self.table.reveal_opening().map_err(rule)?;
        // Opening state precedes any forced completion, even if the deal fixes the outcome.
        steps.push(Step::GameState {
            state: self.in_hand_state(true),
            offset_ms: Some(clock.now()),
        });
        self.conclude(&mut steps, &mut clock, false)?;
        Ok(steps)
    }

    /// The economy accepted book `id`, but its hand could not be dealt from a fresh shoe (a
    /// recorded deck can cause it, nothing else: grill log Q59, F8). Nothing of the hand is
    /// public yet, so the book is voided, which restores a charge it redeemed with its
    /// deadline; the table starts again on the next table-chance generation, as when it is
    /// opened again (Q147); the voided Main is the open wager again, as the public snapshot
    /// still holds it (LJ-23); and the refusal shows the charge the ledger holds.
    fn void_before_chance(&mut self, id: BookId, fault: Refusal) -> Result<Vec<Step>, Refusal> {
        let seat = self.seat.as_mut().ok_or_else(|| {
            Refusal::new("table_unavailable", crate::game::NOT_ON_THIS_NETWORK, None)
        })?;
        seat.wallet().economy_mut().void(id).map_err(rule)?;
        (self.table, self.lightning) = book::configured(seat.chance().next_seed());
        // The voided Main is the open wager again, shown under the charge the void restored.
        self.book.void();
        self.sync_carry();
        let state = self.game_state();
        self.tell();
        Ok(vec![
            Step::GameState {
                state,
                offset_ms: None,
            },
            Step::Refused(BackendRefusal {
                reason: fault.reason,
                rule: fault.rule,
                live_limit: fault.live_limit,
            }),
        ])
    }

    /// Offers the next decision, or completes the dealer and settles on the cadence: the
    /// dealer's turn ([`dealer`]), the Result after the camera to the payout pose, the payout
    /// hold after a payout, the discharge when a charge is earned (its state stamped at its
    /// end), and the between-hands state when the cards are collected.
    fn conclude(
        &mut self,
        steps: &mut Vec<Step>,
        clock: &mut Clock,
        peeked: bool,
    ) -> Result<(), Refusal> {
        if matches!(self.table.phase, Phase::Insurance | Phase::Player) {
            let room = self.room();
            let offers = offers::offers(&mut self.table, room);
            steps.push(Step::Offered { offers });
            return Ok(());
        }
        self.table.complete_dealer().map_err(rule)?;
        self.ensure_shoe()?;
        steps.extend(dealer(&self.table, clock, peeked));
        steps.push(Step::GameState {
            state: self.in_hand_state(false),
            offset_ms: Some(clock.now()),
        });
        let c = *clock.cadence();
        let results = self
            .table
            .projected_settlements()
            .ok_or_else(|| rule("Dealer completion is missing"))?;
        let round = self.round.as_ref().ok_or_else(|| rule("No open hand"))?;
        let variant = Variant::Lightning(round.boost);
        let gross = variant.gross(&results);
        let carry = variant.earned(&results, &self.table);
        let earned = earned(&self.table, round, &results, carry);
        let (outcome, returns) = outcome(&self.table, round, &results, carry);
        // What rests on the table between hands: the outcome without the spent offer, so no
        // between-hands state names an offer (the battery is dark until the next deal).
        let mut resting = outcome.clone();
        if let Some(fields) = resting.as_object_mut() {
            fields.remove("offer");
        }
        self.resting = Some(resting);
        let hand = self.played();
        steps.push(Step::Outcome {
            outcome,
            returns,
            offset_ms: clock.hold(c.camera_dealer_to_payout),
        });
        if gross > 0 {
            clock.hold(c.hold_after_chip_payouts);
        }
        let paid = self.seat()?.settle(round.book, Cents(gross), carry);
        let settled = paid.iter().any(|step| matches!(step, Step::Settled { .. }));
        if let (true, Some(multiplier)) = (settled, carry) {
            // The settlement booked the charge the hand earned (statistics' "highest kept").
            self.kept(hand, multiplier.0);
        }
        if !settled {
            // The payout is owed (the seat's payable rule): its charge is booked with it (G14).
            self.owed = Some(round.book);
            self.owed_hand = hand;
            if let Some(multiplier) = carry {
                self.keeper.await_payable(multiplier.0, round.fee);
            }
        }
        // The earned state is announced after settled, before credit. It is not a new carry
        // until the ledger books it; an unsettled payable does not light the keeper.
        let mut state = self.in_hand_state(false);
        state["earned"] = if settled { earned } else { Value::Null };
        let credit = paid.iter().find_map(|step| match step {
            Step::Credited {
                available,
                offset_ms,
            } => Some((*available, *offset_ms)),
            _ => None,
        });
        for step in paid {
            if !matches!(step, Step::Credited { .. }) {
                steps.push(step);
            }
        }
        if settled {
            let discharged = if state["earned"].is_null() {
                clock.now()
            } else {
                clock.hold(c.lightning_strike)
            };
            steps.push(Step::GameState {
                state,
                offset_ms: Some(discharged),
            });
        }
        if let Some((available, offset_ms)) = credit {
            steps.push(Step::Credited {
                available,
                offset_ms,
            });
        }
        self.table.settle().map_err(rule)?;
        self.round = None;
        self.finished();
        if let Some((available, _)) = credit {
            self.credited(available);
            self.unreported_book = None;
        }
        self.sync_carry();
        // The between-hands state carries the new carry and withdraws the offer: stamped after
        // the Result, so no viewer sees the earned carry, or the battery go dark, before it
        // (LJ-03).
        let state = self.game_state();
        self.tell();
        steps.push(Step::GameState {
            state,
            offset_ms: Some(clock.hold(c.wait_before_collect + c.collect_cards)),
        });
        Ok(())
    }

    /// A decision is validated before any economy call; a paid action makes exactly one
    /// `add_stake` call under the generic fallback and derives its public debit from the record.
    pub(super) fn decide_hand(&mut self, offer: &Offer) -> Result<Vec<Step>, DecideRefusal> {
        let action = Action::from_word(&offer.action).ok_or(DecideRefusal::NotOffered)?;
        let book = self.round.as_ref().ok_or(DecideRefusal::NoRound)?.book;
        let turn = self.table.turn;
        if !action.table_wide() && offer.target != turn.map(|(_, hand)| id(hand)) {
            return Err(DecideRefusal::NotOffered);
        }
        self.sync_balance();
        let room = self.room();
        let current = offers::offers(&mut self.table, room)
            .into_iter()
            .find(|current| current.action == offer.action && current.target == offer.target)
            .ok_or(DecideRefusal::NotOffered)?;
        if let Some(reason) = current.unavailable {
            return Err(DecideRefusal::Unfunded(reason));
        }
        let decision = action.decision();
        self.table
            .can_decide(decision)
            .map_err(DecideRefusal::Unfunded)?;
        let stake = contingent(&self.table, decision);
        let mut steps = Vec::new();
        if let Some((amount, kind)) = stake {
            let seat = self.seat().map_err(DecideRefusal::Economy)?;
            let before = added_so_far(seat, book);
            seat.wallet()
                .add_stake(book, Cents(amount), kind)
                .map_err(|error| {
                    DecideRefusal::Economy(Refusal::new("economy_error", error.to_string(), None))
                })?;
            let after = added_so_far(seat, book);
            let kind = match kind {
                StakeKind::Double => "double",
                StakeKind::Split => "split",
                StakeKind::Insurance => "insurance",
            };
            steps.extend(added_stake(before, after, kind)?);
        }
        self.table
            .decide(decision)
            .map_err(|_| DecideRefusal::RecoveryRequired)?;
        self.ensure_shoe()
            .map_err(|_| DecideRefusal::RecoveryRequired)?;
        let cadence = match self.round.as_mut() {
            Some(round) => {
                round.revision += 1;
                let answered = matches!(decision, Decision::Insure | Decision::DeclineInsurance);
                let natural = answered && dealer_flags(&self.table).0;
                round.peek_natural = natural;
                round.peek_no_natural = answered && !natural;
                round.cadence
            }
            None => return Err(DecideRefusal::RecoveryRequired),
        };
        let mut clock = Clock::new(cadence);
        let peeked = matches!(decision, Decision::Insure | Decision::DeclineInsurance);
        match decision {
            Decision::Hit | Decision::Double => {
                if let Some((_, hand)) = turn {
                    steps.extend(drawn(&self.table, hand, &mut clock));
                }
            }
            Decision::Split => steps.extend(split(&self.table, &mut clock)),
            // The dealer's check line after an insurance answer (2000 ms): the peek's result
            // is published at its start, so the line stands for the whole interval, and the
            // stage's state at its end carries the same fact (LJ-33, Codex 5bca5f57 B2).
            _ if peeked => {
                steps.push(Step::GameState {
                    state: self.in_hand_state(true),
                    offset_ms: Some(clock.now()),
                });
                clock.hold(cadence.dealer_peek_message);
            }
            _ => {}
        }
        steps.push(Step::GameState {
            state: self.in_hand_state(true),
            offset_ms: Some(clock.now()),
        });
        self.conclude(&mut steps, &mut clock, peeked)
            .map_err(|_| DecideRefusal::RecoveryRequired)?;
        Ok(steps)
    }
}
