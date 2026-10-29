//! One crate-owned table and its local ledger seat, configured through a policy profile.
use super::coup::Beats;
use crate::protocol::Rate;
use craps_terminal::baccarat::rules::{Card, Hand, Winner};
use craps_terminal::boosted_baccarat::rules::{LightningCard, Round, Rules};

/// Every value that makes one boosted table itself: its rules, its words and its files. The
/// core reads a table only through one of these.
pub struct Profile {
    /// The table's rules: chips, limits, the fee, the boost model, the economy's game.
    pub rules: &'static Rules,
    /// The display name.
    pub name: &'static str,
    /// The coup in one line, as the lobby lists it.
    pub round: &'static str,
    /// The roster artifact, relative to the Table Server crate.
    pub roster_artifact: &'static str,
    /// The notes' facts, one sentence each.
    pub notes: &'static [&'static str],
    /// Why the table refuses a Playback Rate, if it does (the table's cadence decides).
    pub rate_refusal: fn(Rate) -> Option<&'static str>,
    /// The cadence table the table serves (`TableInfo.cadence`).
    pub cadence: fn() -> Value,
    /// When a drawn coup's steps are revealed at a Playback Rate, from the coup and its
    /// committed book.
    pub beats: fn(Rate, &Round, &BTreeMap<Bet, i64>) -> Beats,
}

impl Profile {
    /// Whether the table's cadence has Playback Rate `rate` (`GameModule::has_rate`).
    #[must_use]
    pub fn has_rate(&self, rate: Rate) -> bool {
        (self.rate_refusal)(rate).is_none()
    }

    /// Why `set_rate` refuses `rate` at this table, if it does.
    #[must_use]
    pub fn rate_refusal(&self, rate: Rate) -> Option<&'static str> {
        (self.rate_refusal)(rate)
    }
}

use super::{
    book::Book,
    coup,
    refusals::{self, Code},
    roster, shoe, statistics,
};
use crate::{
    favourites::BookFacts,
    game::{
        not_at_this_table, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext,
        TableListing, TargetQuote,
    },
    protocol::{EventBody, PublicBook, Refusal, RosterSummary, TableInfo, TableLimits},
    seat::{Step, TableSeat},
};
use craps_terminal::boosted_baccarat::{economy, rules::Bet};
use craps_terminal::economy::{
    quote::{types::QuoteRequest, validate::ValidateBook},
    run_draw::NativeRound,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Registers one policy over the same boosted mechanism.
pub fn register(registry: &mut GameRegistry, profile: &'static Profile) {
    registry.register(
        TableListing::open(profile.rules.game, profile.name, profile.round).table_drawn(),
        move || Box::new(BoostedTable::new(profile)),
    );
}

/// One session, its crate-owned shoe and book, and its local economy seat.
pub struct BoostedTable {
    profile: &'static Profile,
    book: Book,
    seat: Option<TableSeat>,
    rules: Box<dyn ValidateBook>,
    shoe: u32,
    /// The coups of the shoe on the table since it was opened, newest first: the roads read
    /// these, so the drawer's window cuts the figures and never the shoe.
    shoe_coups: Vec<statistics::CoupFacts>,
}

impl BoostedTable {
    #[must_use]
    pub fn new(profile: &'static Profile) -> Self {
        Self {
            profile,
            book: Book::new(0, profile.rules, 0),
            seat: None,
            rules: Box::new(economy::rules(profile.rules)),
            shoe: 1,
            shoe_coups: Vec::new(),
        }
    }

    fn request(&self, stakes: &BTreeMap<Bet, i64>) -> Result<QuoteRequest, Refusal> {
        economy::request(&self.book.table, stakes)
            .map_err(|_| Refusal::new("invalid_book", "The table could not quote this book", None))
    }

    fn added(&self, bet: Bet) -> Result<QuoteRequest, Refusal> {
        let amount = self.book.chip();
        if self.book.table.eligibility(bet, amount).is_err() {
            let facts = self.book.target(roster::target_id(bet))?;
            let code = refusals::name_place_with_cap(
                &self.book.table,
                bet,
                amount,
                facts.stake + facts.room,
            );
            return Err(code.refusal(self.profile.rules));
        }
        let mut stakes = self.book.table.book.clone();
        *stakes.entry(bet).or_default() += amount;
        self.request(&stakes)
    }

    /// Plays the committed book through the seat, its steps stamped at `rate`'s beats.
    fn play_at(&mut self, rate: Rate) -> Result<Vec<Step>, Refusal> {
        let seat = self.seat.as_ref().ok_or_else(|| {
            Refusal::new("table_unavailable", crate::game::NOT_ON_THIS_NETWORK, None)
        })?;
        let beats = self.profile.beats;
        let steps = coup::play(&mut self.book, seat, &mut self.shoe, |round, book| {
            beats(rate, round, book)
        })?;
        for step in &steps {
            if let Step::Outcome { outcome, .. } = step {
                let facts = statistics::facts(outcome).ok_or_else(|| {
                    Refusal::new(
                        "invalid_outcome",
                        "The table could not read this coup",
                        None,
                    )
                })?;
                if self
                    .shoe_coups
                    .first()
                    .is_some_and(|newest| newest.road.shoe != facts.road.shoe)
                {
                    self.shoe_coups.clear();
                }
                self.shoe_coups.insert(0, facts);
            }
        }
        // The coup settled and reshuffled before it returned: when the table's shoe is no longer
        // the newest recorded coup's, bets open on a new shoe whose roads are empty.
        if self
            .shoe_coups
            .first()
            .is_some_and(|newest| newest.road.shoe != self.shoe)
        {
            self.shoe_coups.clear();
        }
        Ok(steps)
    }
}

#[derive(Clone, Copy)]
enum PaceBranch {
    Plain,
    LosingMatch,
    Boosted,
    Tie,
}

impl PaceBranch {
    const ALL: [Self; 4] = [Self::Plain, Self::LosingMatch, Self::Boosted, Self::Tie];
}

fn pace_coup(cards: usize, branch: PaceBranch) -> (Round, BTreeMap<Bet, i64>) {
    let card = |rank| Card { rank, suit: 0 };
    let mut player = vec![card(2), card(3)];
    let mut banker = vec![card(4), card(6)];
    if cards >= 5 {
        player.push(card(5));
    }
    if cards == 6 {
        banker.push(card(7));
    }
    let winner = if matches!(branch, PaceBranch::Tie) {
        Winner::Tie
    } else {
        Winner::Player
    };
    let mut round = Round {
        hand: Hand {
            player,
            banker,
            winner,
            natural: false,
        },
        lightning: Vec::new(),
    };
    let mut book = BTreeMap::new();
    match branch {
        PaceBranch::LosingMatch => round.lightning.push(LightningCard {
            card: round.hand.banker[0],
            multiplier: 2,
        }),
        PaceBranch::Boosted => {
            round.lightning.push(LightningCard {
                card: round.hand.player[0],
                multiplier: 2,
            });
            book.insert(Bet::Player, 100);
        }
        PaceBranch::Plain | PaceBranch::Tie => {}
    }
    (round, book)
}

/// The earliest Result at `rate`: the shortest coup is the pace floor that never overstates it.
fn reveal_floor_ms(profile: &Profile, rate: Rate) -> u64 {
    if !profile.has_rate(rate) {
        return 0;
    }
    (4..=6)
        .flat_map(|cards| {
            PaceBranch::ALL
                .into_iter()
                .map(move |branch| (cards, branch))
        })
        .map(|(cards, branch)| {
            let (round, book) = pace_coup(cards, branch);
            (profile.beats)(rate, &round, &book).result
        })
        .min()
        .unwrap_or(0)
}

impl GameModule for BoostedTable {
    fn open(&mut self, mut context: OpenContext) -> TableInfo {
        let seed = context
            .seat
            .as_mut()
            .map_or(0, |seat| seat.chance().next_seed());
        self.book = Book::new(seed, self.profile.rules, context.spendable);
        self.seat = context.seat;
        self.shoe = 1;
        self.shoe_coups.clear();
        let artifact = roster::artifact(self.profile.rules);
        TableInfo {
            game: self.profile.rules.game_id.into(),
            name: self.profile.name.into(),
            backend: context.backend,
            unit: context.unit,
            chips: artifact.table.chips,
            limits: TableLimits {
                stake_quantum: artifact.table.stake_quantum,
                table_limit: artifact.table.table_limit,
            },
            roster: RosterSummary {
                artifact: self.profile.roster_artifact.into(),
                schema: roster::SCHEMA,
                targets: artifact.targets.len(),
            },
            cadence: (self.profile.cadence)(),
            // No decisions, and no Runs: rounds share a shoe.
            actions: Vec::new(),
            runs: None,
        }
    }

    fn opening(&mut self) -> Vec<Step> {
        vec![
            Step::Shoe {
                view: shoe::view(&self.book.table, self.shoe),
                offset_ms: None,
            },
            Step::GameState {
                state: self.book.state(),
                offset_ms: None,
            },
        ]
    }

    fn draws(&self) -> Draws {
        Draws::Table
    }

    fn reveal_after_ms(&self, _round: &str, rate: Rate) -> u64 {
        reveal_floor_ms(self.profile, rate)
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        self.book.command(command)
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let facts = self.book.target(target)?;
        let bet =
            roster::bet(target).ok_or_else(|| Code::UnknownTarget.refusal(self.profile.rules))?;
        Ok(TargetQuote {
            id: facts.id.into(),
            name: facts.name.into(),
            payout: facts.payout,
            payout_line: Some(roster::printed(self.profile.rules, bet)),
            stake: facts.stake,
            chip: facts.chip,
            limit: facts.limit,
            room: facts.room,
            room_rule: facts.room_rule,
            alone: self.request(&BTreeMap::from([(bet, facts.chip)]))?,
            added: self.added(bet),
        })
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        if self.book.table.book.is_empty() {
            return Err(Code::EmptyBook.refusal(self.profile.rules));
        }
        self.request(&self.book.table.book)
    }

    fn rules(&self) -> &dyn ValidateBook {
        &*self.rules
    }
    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        self.book.close()
    }
    fn release(&mut self) {
        self.book.reopen();
    }
    fn outcome(&mut self, _: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        Err(not_at_this_table())
    }
    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        self.play_at(Rate::Normal)
    }
    // The core passes the rate captured at the commit, so a change mid-coup applies from the
    // next coup.
    fn play_round(&mut self, _intent: u64, rate: Rate) -> Result<Vec<Step>, Refusal> {
        self.play_at(rate)
    }
    fn previous_book(&self) -> PublicBook {
        self.book.previous_book()
    }
    fn credited(&mut self, available: i64) {
        self.book.observe_spendable(available);
    }
    // R9: the book reserves its stakes and their fee, so a movement's reply carries the
    // native book's fee-inclusive balance and withdrawal admission keeps both.
    fn after_movement(&mut self) -> Vec<EventBody> {
        self.book.after_movement()
    }
    fn reserved(&self) -> Option<i64> {
        Some(self.book.total_bet() + self.book.fees())
    }
    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        self.book.describe_book(book)
    }

    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        let facts = history
            .iter()
            .map(|outcome| {
                statistics::facts(outcome).ok_or_else(|| {
                    Refusal::new(
                        "invalid_outcome",
                        "The table could not read this coup",
                        None,
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut figures = statistics::statistics(&facts);
        figures.roads = statistics::shoe_roads(&self.shoe_coups);
        let mut figures = serde_json::to_value(figures)
            .map_err(|e| Refusal::new("invalid_outcome", e.to_string(), None))?;
        figures["spins"] = json!(history.len());
        figures["note"] = json!(statistics::NOTE);
        Ok(figures)
    }

    fn has_rate(&self, rate: Rate) -> bool {
        self.profile.has_rate(rate)
    }
}
