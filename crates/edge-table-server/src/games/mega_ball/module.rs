//! Ball draw's module (seam S2, the game's walking skeleton): a book of cards over the one
//! target `cards`, bought at one price from the price ladder, each card generated from
//! table chance; the purchase is quoted and checked by the economy's own Ball draw rules
//! (`mega_ball::economy`) and drawn by the economy's native round through the table seat
//! (`Wallet::play_recoverable` with the bought cards). No rule, price or draw is restated.
use super::{
    admission::{refusal_words, House},
    book::{Book, Held},
    commands::bets_closed,
    NAME,
};
use crate::{
    favourites::BookFacts,
    game::{
        not_at_this_table, BundleQuote, Draws, Edit, GameCommand, GameModule, OpenContext,
        TargetQuote,
    },
    protocol::{PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
    seat::{Drawn, NativePlayed, Step, TableSeat},
};
use craps_terminal::{
    economy::{
        quote::{
            types::{GameId, QuoteRequest},
            validate::{InvalidBook, ValidateBook},
        },
        run_draw::{NativeInputs, NativeRound},
    },
    mega_ball::{
        economy,
        rules::{Card, Generator, MAX_ROUND_STAKE, STAKES},
    },
};
use serde_json::Value;

/// The economy's Gilt Ball rules for the cards held (layouts, uniqueness, price and round
/// stake); a book of another size (a bundle's would-be book, quoted before its cards exist)
/// is checked as the bet menu checks it, by `bundle_rules`.
struct CardRules(Vec<Card>);

impl ValidateBook for CardRules {
    fn validate_book(&self, request: &QuoteRequest) -> Result<(), InvalidBook> {
        if request.legs.len() == self.0.len() {
            economy::rules(&self.0).validate_book(request)
        } else {
            economy::bundle_rules().validate_book(request)
        }
    }
}

/// The default card price: 0.20, the fifth price (grill Q22).
const DEFAULT_PRICE: i64 = STAKES[4];

/// One session's Gilt Ball table.
pub struct BallDraw {
    pub(super) seat: Option<TableSeat>,
    pub(super) house: House,
    pub(super) generator: Option<Generator>,
    /// The selected price; while cards are held, theirs.
    pub(super) chip: i64,
    pub(super) book: Book,
    /// The held cards' layouts, lent to the ledger's quote hook.
    cards: CardRules,
    pub(super) spendable: i64,
    pub(super) unit_symbol: String,
    pub(super) committed: bool,
    /// The book id of a purchase the economy accepted and has not settled (S2-recovery).
    held_book: Option<String>,
    /// The Playback Rate the round in play was committed at (MB-40): its reveal is paced at
    /// it, a held book's too when `catch_up` settles it.
    rate: Rate,
}

impl Default for BallDraw {
    fn default() -> Self {
        Self::new()
    }
}

fn refusal(rule: &str, reason: impl Into<String>, live_limit: Option<i64>) -> Refusal {
    Refusal::new(rule, reason, live_limit)
}

impl BallDraw {
    #[must_use]
    pub fn new() -> Self {
        Self {
            seat: None,
            house: House::Seat,
            generator: None,
            chip: DEFAULT_PRICE,
            book: Book::new(DEFAULT_PRICE),
            cards: CardRules(Vec::new()),
            spendable: 0,
            unit_symbol: String::new(),
            committed: false,
            held_book: None,
            rate: Rate::Normal,
        }
    }

    /// A server-built fixture table (CR-MB1): cards from `Generator::new(seed)`, a balance of
    /// `spendable`, and `house` answering admission's third step in place of a seat, so the
    /// command grammar can compose books the local ledger does not admit yet. It never draws.
    #[must_use]
    pub fn fixture(
        seed: u64,
        spendable: i64,
        house: impl Fn(usize, i64) -> Result<(), Refusal> + 'static,
    ) -> Self {
        Self {
            house: House::Fixture(Box::new(house)),
            generator: Some(Generator::new(seed)),
            spendable,
            ..Self::new()
        }
    }

    /// Keeps the ledger's quote hook on the cards held.
    pub(super) fn sync_rules(&mut self) {
        self.cards.0 = self
            .book
            .cards()
            .iter()
            .map(|held| held.card.clone())
            .collect();
    }

    fn seat(&self) -> Result<&TableSeat, Refusal> {
        self.seat
            .as_ref()
            .ok_or_else(|| refusal("table_unavailable", crate::game::NOT_ON_THIS_NETWORK, None))
    }

    /// A drawn purchase (now, or a held book settled by `catch_up`): the cards become the
    /// previous round, and the compact outcome and the draw facts go between `accepted` and
    /// the money (MB-05, CR-MB6, grill Q62). A held book's steps start at its reveal; its
    /// book id is the one its `accepted` step published.
    fn drawn(&mut self, drawn: Drawn<NativeRound>) -> Vec<Step> {
        let round = match &drawn.outcome {
            NativeRound::Mega(round) => Some(round.clone()),
            NativeRound::American(_) | NativeRound::Xxxtreme(_) | NativeRound::Dream(_) => None,
        };
        // The session card IDs, in purchase order, before the book becomes the previous round.
        let ids: Vec<String> = self.book.cards().iter().map(Held::id).collect();
        let held = self.held_book.take();
        self.book.drawn();
        self.sync_rules();
        self.committed = false;
        let mut steps = drawn.steps(Vec::new());
        let (at, book_id) = match steps.first() {
            Some(Step::Accepted { book_id, .. }) => (1, Some(book_id.clone())),
            _ => (0, held),
        };
        if let (Some(round), Some(book_id)) = (round, book_id) {
            let revealed = super::outcome::reveal(&ids, &round, &book_id, self.rate);
            steps = with_reveal(steps, at, revealed, self.book.state());
        }
        steps
    }
}

impl GameModule for BallDraw {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        self.unit_symbol.clone_from(&context.unit.symbol);
        self.seat = context.seat;
        self.house = House::Seat;
        // Each opening takes the table's next chance generation: new cards every time.
        self.generator = self
            .seat
            .as_mut()
            .map(|seat| Generator::new(seat.chance().next_seed()));
        // MB-05's Normal and MB-40's Turbo cadence (CR-MB6), in the shell's shape.
        let cadence = super::cadence::table_cadence(&context.backend);
        TableInfo {
            game: GameId::MegaBall.ledger_name().into(),
            name: NAME.into(),
            backend: context.backend,
            unit: context.unit,
            chips: STAKES.to_vec(),
            limits: TableLimits {
                stake_quantum: 1,
                table_limit: MAX_ROUND_STAKE,
            },
            roster: RosterSummary {
                artifact: super::roster::FILE.into(),
                schema: super::roster::SCHEMA,
                targets: 1,
            },
            cadence,
            actions: Vec::new(),
            // A table-drawn table commits no Runs (the Run executor plays through the ledger).
            runs: None,
        }
    }

    fn draws(&self) -> Draws {
        Draws::Table
    }

    /// MB-30: the selected price (0.20 at opening, grill Q22), announced after `table_opened`.
    fn selected_chip(&self) -> Option<i64> {
        Some(self.chip)
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        self.apply(command)
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        self.quote_cards(target)
    }

    fn bundle_quote(&self, target: &str) -> Option<BundleQuote> {
        self.quote_bundle(target)
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        if self.book.is_empty() {
            return Err(empty_book());
        }
        super::admission::request(self.book.count(), self.book.price())
    }

    fn rules(&self) -> &dyn ValidateBook {
        &self.cards
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        if self.committed {
            return Err(bets_closed());
        }
        if self.book.is_empty() {
            return Err(empty_book());
        }
        self.committed = true;
        Ok(self.book.public())
    }

    fn release(&mut self) {
        self.committed = false;
    }

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let _ = outcome;
        Err(not_at_this_table())
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        self.play_at_rate(Rate::Normal)
    }

    /// MB-40: the round plays as committed at `rate`, so its Result is that rate's offset.
    fn play_at_rate(&mut self, rate: Rate) -> Result<Vec<Step>, Refusal> {
        self.rate = rate;
        let cards = self.cards.0.clone();
        let (count, price) = (cards.len(), self.book.price());
        let request = super::admission::request(count, price)?;
        let played = self
            .seat()?
            .play_native(request, NativeInputs::MegaCards(cards))?;
        match played {
            // Story 81: a draw refused here keeps its cards; the core releases the book.
            NativePlayed::Refused(reason) => Ok(vec![Step::refused(
                reason,
                refusal_words(reason, count, price),
            )]),
            NativePlayed::Drawn(drawn) => Ok(self.drawn(drawn)),
            // S2-recovery: accepted and not settled; the cards stay committed with their frozen
            // draw until `catch_up` settles it.
            NativePlayed::Unsettled(accepted) => {
                if let Step::Accepted { book_id, .. } = &accepted {
                    self.held_book = Some(book_id.clone());
                }
                Ok(vec![accepted])
            }
        }
    }

    fn catch_up(&mut self) -> Option<Result<Vec<Step>, Refusal>> {
        match self.seat.as_ref()?.resume_native() {
            Ok(Some(drawn)) => Some(Ok(self.drawn(drawn))),
            Ok(None) => None,
            Err(refusal) => Some(Err(refusal)),
        }
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
    }

    fn previous_book(&self) -> PublicBook {
        self.book.previous_book().clone()
    }

    /// A favourite of a Gilt Ball book is its size and price (grill Q155): the count of
    /// cards, all at one price; its numbers are not kept (placing buys fresh cards).
    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        let mut prices = book.values();
        let first = prices.next().copied();
        if book.keys().any(|id| super::book::serial_of(id).is_none())
            || prices.any(|price| Some(*price) != first)
        {
            return Err(refusal(
                "unknown_target",
                "A Gilt Ball book is cards at one price",
                None,
            ));
        }
        Ok(BookFacts {
            chips: u32::try_from(book.len()).unwrap_or(u32::MAX),
            numbers: Vec::new(),
        })
    }

    fn has_rate(&self, rate: Rate) -> bool {
        super::cadence::has_rate(rate)
    }

    // MB-27: the listing probe, one card at the lowest price.
    fn admits_smallest_book(&self, seat: &TableSeat) -> Result<(), Refusal> {
        super::listing::admits_smallest_book(seat)
    }

    // CR-MB8 (MB-44): MB-11's figures over the identity's compact outcomes.
    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        super::statistics::statistics(history)
    }
}

/// A drawn round's steps with its reveal (MB-05, CR-MB6): the compact outcome, then the draw
/// facts in game `state`, both stamped at the Result, between `accepted` and the money (grill
/// Q62); the facts stay in game state until the next purchase's `game_state` replaces it.
/// The wallet has settled by now, so a reveal that failed (a drawn round always reveals)
/// leaves the money steps to reach the client as they are (MB-29's review follow-up).
fn with_reveal(
    mut steps: Vec<Step>,
    at: usize,
    revealed: Result<super::outcome::Revealed, Refusal>,
    mut state: Value,
) -> Vec<Step> {
    if let Ok(revealed) = revealed {
        state["draw"] = revealed.facts;
        let facts = Step::GameState {
            state,
            offset_ms: Some(revealed.offset_ms),
        };
        steps.splice(at..at, [revealed.outcome, facts]);
    }
    steps
}

fn empty_book() -> Refusal {
    refusal("empty_book", "Buy a card before drawing", None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn money() -> Vec<Step> {
        vec![
            Step::Accepted {
                book_id: "b1".into(),
                quote_id: "q1".into(),
                stake: 20,
                fees: 0,
                expected_cost: "0".into(),
                credit: "0".into(),
                max_profit: 0,
                run: None,
            },
            Step::Settled {
                book_id: None,
                gross: 0,
                paid_now: 0,
                queued: 0,
                offset_ms: None,
            },
            Step::Credited {
                available: 99_980,
                offset_ms: None,
            },
        ]
    }

    /// MB-29's review follow-up: a reveal that fails after the wallet settled still lets
    /// every money step reach the client, in order.
    #[test]
    fn a_failed_reveal_keeps_the_money_steps() {
        let failed = Err(Refusal::new("economy_error", "Economy error: x", None));
        assert_eq!(
            with_reveal(money(), 1, failed, json!({"cards": []})),
            money()
        );
    }

    #[test]
    fn a_reveal_goes_between_accepted_and_the_money() {
        let outcome = Step::Outcome {
            outcome: json!({"balls": [1]}),
            returns: PublicBook::new(),
            offset_ms: 9,
        };
        let revealed = super::super::outcome::Revealed {
            outcome: outcome.clone(),
            facts: json!({"balls": [1]}),
            offset_ms: 9,
        };
        let steps = with_reveal(money(), 1, Ok(revealed), json!({"cards": []}));
        let facts = Step::GameState {
            state: json!({"cards": [], "draw": {"balls": [1]}}),
            offset_ms: Some(9),
        };
        let mut expected = money();
        expected.splice(1..1, [outcome, facts]);
        assert_eq!(steps, expected);
    }
}
