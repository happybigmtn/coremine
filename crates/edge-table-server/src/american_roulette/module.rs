//! American Roulette behind the game module seam: the CM-38 book model over the 159-target
//! roster, the adapter contract's quote request builder and table rules, the outcome read
//! from the native round, and the cadence table: CM-36's frozen Normal and Fast references,
//! served as the Normal (CM-46) and Turbo (CM-47) Playback Rates.
use super::{
    book::{self, BookCommand, BookModel},
    roster::{self, target_id},
    statistics,
};
use crate::{
    favourites::BookFacts,
    game::{Edit, GameCommand, GameModule, GameRegistry, OpenContext, TableListing, TargetQuote},
    price::PricedBet,
    protocol::{EventBody, PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
};
use craps_terminal::{
    american_roulette::{
        economy,
        rules::{Bet, Pocket, Round, CHIPS, STAKE_QUANTUM, TABLE_LIMIT},
    },
    economy::{
        quote::{
            types::{GameId, QuoteRequest},
            validate::ValidateBook,
        },
        run_draw::NativeRound,
    },
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The game's ID on every surface.
pub const GAME: &str = "american-roulette";

/// Registers American Roulette.
pub fn register(registry: &mut GameRegistry) {
    registry.register(
        TableListing::open(
            GameId::AmericanRoulette,
            "American Roulette",
            "One spin of a double-zero wheel",
        )
        .with_targets(&["straight-17", "split-0-00", "corner-17", "red"])
        // The lobby tile's price (S23): each bet family and the law row it is quoted from.
        .priced(&[
            PricedBet {
                name: "straight",
                row: "american-roulette.straight",
            },
            PricedBet {
                name: "split",
                row: "american-roulette.split",
            },
            PricedBet {
                name: "street",
                row: "american-roulette.street",
            },
            PricedBet {
                name: "zero street",
                row: "american-roulette.zerostreet",
            },
            PricedBet {
                name: "corner",
                row: "american-roulette.corner",
            },
            PricedBet {
                name: "five-number",
                row: "american-roulette.five",
            },
            PricedBet {
                name: "line",
                row: "american-roulette.line",
            },
            PricedBet {
                name: "column",
                row: "american-roulette.column",
            },
            PricedBet {
                name: "dozen",
                row: "american-roulette.dozen",
            },
            PricedBet {
                name: "even-money",
                row: "american-roulette.red",
            },
        ])
        .with_command(
            "place_neighbours",
            "Enter on a racetrack number (with + and -): one selected chip on the pocket \
             `centre` (such as 17, 0 or 00) and on `count` wheel neighbours each side (0 to 9, \
             default 2), all or nothing, one undo step.",
        ),
        || Box::new(AmericanRoulette::new()),
    );
}

/// One American Roulette table.
pub struct AmericanRoulette {
    model: BookModel,
    rules: Box<dyn ValidateBook>,
}

impl Default for AmericanRoulette {
    fn default() -> Self {
        Self::new()
    }
}

impl AmericanRoulette {
    #[must_use]
    pub fn new() -> Self {
        Self {
            model: BookModel::new(0),
            rules: Box::new(economy::rules()),
        }
    }

    fn public_book(&self) -> PublicBook {
        self.model
            .book()
            .iter()
            .map(|(bet, stake)| (target_id(*bet), *stake))
            .collect()
    }

    fn refusal(&self, refusal: book::Refusal) -> Refusal {
        let live_limit = match refusal {
            book::Refusal::InsufficientBalance | book::Refusal::ChipUnaffordable { .. } => {
                Some(self.model.balance())
            }
            other => other.live_limit(),
        };
        Refusal::new(refusal.rule(), refusal.to_string(), live_limit)
    }

    fn apply(&mut self, command: BookCommand) -> Result<(), Refusal> {
        self.model
            .apply(command)
            .map_err(|refusal| self.refusal(refusal))
    }

    fn target(&self, id: &str) -> Result<Bet, Refusal> {
        roster::bet(id).ok_or_else(|| self.refusal(book::Refusal::UnknownTarget))
    }

    /// A racetrack pocket by its label (`17`, `0`, `00`).
    fn pocket(&self, label: &str) -> Result<Pocket, Refusal> {
        match roster::bet(&format!("straight-{label}")) {
            Some(Bet::Straight(pocket)) => Ok(pocket),
            _ => Err(self.refusal(book::Refusal::UnknownTarget)),
        }
    }

    /// 2×: the book model's double (each target raised to at most its maximum, as the
    /// terminal table does), naming every target held at its maximum; a book none of whose
    /// targets can grow is refused at the first target's maximum.
    fn double(&mut self) -> Result<Edit, Refusal> {
        let capped: Vec<(Bet, i64)> = self
            .model
            .book()
            .iter()
            .filter(|(bet, stake)| *stake * 2 > bet.limit())
            .map(|(bet, _)| (*bet, bet.limit()))
            .collect();
        let full = !self.model.book().is_empty()
            && self
                .model
                .book()
                .iter()
                .all(|(bet, stake)| *stake >= bet.limit());
        if let (true, Some((_, limit))) = (full, capped.first()) {
            return Err(self.refusal(book::Refusal::TargetLimit { limit: *limit }));
        }
        self.apply(BookCommand::Double)?;
        let capped: Vec<Value> = capped
            .into_iter()
            .map(|(bet, limit)| {
                let refusal = self.refusal(book::Refusal::TargetLimit { limit });
                json!({
                    "target": target_id(bet),
                    "rule": refusal.rule,
                    "reason": refusal.reason,
                    "live_limit": refusal.live_limit,
                })
            })
            .collect();
        Ok(Edit {
            events: vec![self.book_changed("double")],
            detail: json!({ "capped": capped }),
        })
    }

    /// A public book as the book model's, every target on the roster.
    fn book_of(&self, book: &PublicBook) -> Result<book::Book, Refusal> {
        book.iter()
            .map(|(id, stake)| Ok((self.target(id)?, *stake)))
            .collect()
    }

    fn book_changed(&self, command: &str) -> EventBody {
        EventBody::BookChanged {
            command: command.into(),
            book: self.public_book(),
            locked: std::collections::BTreeSet::new(),
            total_bet: self.model.active(),
            balance: self.model.balance(),
            reveal_at: None,
        }
    }
}

/// The Normal Result window, in milliseconds after the Commit: inside CM-36's measured
/// 12.8–16.1 s, narrowed so that the ball's measured beats (leaving the track, reaching the
/// pocket ring) fit in their own measured windows at every Result.
const NORMAL_RESULT_MS: (u64, u64) = (14_000, 15_600);

/// The Turbo Result window: inside the reference's Fast 6.6–9.7 s (median 8.5 s), narrowed
/// the same way, so that the pocket-ring entry falls inside Fast's measured 5.0–6.9 s whatever
/// the Result.
const TURBO_RESULT_MS: (u64, u64) = (7_300, 8_400);

/// The Result window of `rate`, if the table has that rate.
fn result_ms(rate: Rate) -> Option<(u64, u64)> {
    match rate {
        Rate::Normal => Some(NORMAL_RESULT_MS),
        Rate::Turbo => Some(TURBO_RESULT_MS),
        Rate::Ultra => None,
    }
}

/// The cue durations the server schedules with, per Playback Rate and backend, in seconds:
/// CM-36's frozen Normal reference for Normal and its Fast reference for Turbo (desktop
/// 1440×900 medians from the Commit or the Result; the ball's beats and the portrait camera
/// from the phone's top-down wheel, where the track is measurable). Camera durations are what
/// was observed, not the configured values. Ultra arrives with CM-51.
fn cadence() -> Value {
    json!({
        "source": {
            "campaign": "CM-36",
            "table": "games/american-roulette/validation/cm36-rea-baseline/cadence.json",
            "profiles": {"normal": "normal", "turbo": "fast"},
            "devices": {
                "normal": {
                    "desktop": "desktop 1440x900, sessions desktop-normal-c1 and -c2 (22 rounds)",
                    "ball": "phone portrait 390x844 top-down wheel, sessions portrait-normalx-c1 and -c2 (33 rounds)",
                },
                "turbo": {
                    "desktop": "desktop 1440x900, sessions desktop-fast-c1 and -c2 (24 rounds)",
                    "ball": "phone portrait 390x844 top-down wheel, sessions portrait-fast-c1, portrait-fastA-c1 and -c2, portrait-nomusic-fast-c1 (45 rounds)",
                },
            },
            "configured": {
                "camera_to_wheel": {"desktop": 1.8, "phone": {"normal": 1.5, "turbo": 1.0}},
                "camera_to_grid": {"normal": 1.0, "turbo": 0.5},
                "rebet_pills_hold": {"normal": 4.0, "turbo": 3.0},
                "note": "the reference bundle's configured values, beside the observed ones served here",
            },
            "note": "medians of the reference's observed beats; each Result window is EDGE's, inside the observed range",
        },
        "units": "seconds",
        "anchors": "from the Commit unless a beat says after the Result; reveal_at stamps the Result",
        "rates": {
            "normal": {"local": {
                "result": window(NORMAL_RESULT_MS),
                "camera_to_wheel": {"at": 0.17, "duration": 1.78},
                "camera_to_wheel_portrait": {"at": 0.167, "duration": 1.51},
                "launch": 0.43,
                "ball": {
                    "leave_track": {"min": 10.8, "max": 13.5},
                    "ring_before_result": {"min": 1.5, "max": 2.35},
                    "descent": {"min": 0.3, "max": 1.1},
                    "rest_before_result": {"min": 0.22, "max": 0.45},
                    "revolutions": {"min": 9.4, "max": 11.3},
                    "speed_at_leave": {"min": 140.0, "max": 166.0},
                    "decay": {"min": 0.085, "max": 0.135},
                },
                "credit": 0.0,
                "tile": {"in": 0.049, "in_duration": 0.384, "out": {"win": 8.09, "loss": 5.443}, "out_duration": 0.233},
                "losing_chips": {"at": 0.013, "duration": 0.728},
                "winning_chips_collected": 4.516,
                "rebet_pills": {"in": 0.016, "in_duration": 0.374, "out": 4.023, "out_duration": 0.384},
                "camera_to_grid": {
                    "win": {"at": 8.001, "duration": 0.53},
                    "loss": {"at": 4.007, "duration": 0.515},
                },
                "bets_open": {"win": 8.352, "loss": 5.695},
                "run_hold": ms(run_hold_ms(Rate::Normal)),
            }},
            "turbo": {"local": {
                "result": window(TURBO_RESULT_MS),
                "camera_to_wheel": {"at": 0.19, "duration": 1.78},
                "camera_to_wheel_portrait": {"at": 0.14, "duration": 0.99},
                "launch": 0.36,
                "ball": {
                    "leave_track": {"min": 4.1, "max": 6.3},
                    "ring_before_result": {"min": 1.5, "max": 2.35},
                    "descent": {"min": 0.3, "max": 1.1},
                    "rest_before_result": {"min": 0.22, "max": 0.45},
                    "revolutions": {"min": 2.6, "max": 3.4},
                    "speed_at_leave": {"min": 145.0, "max": 178.0},
                    "decay": {"min": 0.085, "max": 0.2},
                },
                "credit": 0.0,
                "tile": {"in": 0.057, "in_duration": 0.384, "out": {"win": 3.844, "loss": 4.482}, "out_duration": 0.23},
                "losing_chips": {"at": 0.015, "duration": 0.737},
                "winning_chips_collected": 3.33,
                "rebet_pills": {"in": 0.021, "in_duration": 0.367, "out": 3.031, "out_duration": 0.386},
                "camera_to_grid": {
                    "win": {"at": 3.748, "duration": 0.533},
                    "loss": {"at": 3.016, "duration": 0.518},
                },
                "bets_open": {"win": 4.082, "loss": 4.716},
                "run_hold": ms(run_hold_ms(Rate::Turbo)),
            }},
            "ultra": {"local": {"pending": "CM-51"}},
        }
    })
}

/// How long a Run holds each round's Result before the next round commits: EDGE's choice
/// (CM-50), long enough to read the result tile, short of a single spin's whole rebet window.
const RUN_HOLD_MS: [(Rate, u64); 2] = [(Rate::Normal, 2_500), (Rate::Turbo, 1_500)];

/// The Run's hold after each Result at `rate` (0 for a rate without one).
#[must_use]
pub fn run_hold_ms(rate: Rate) -> u64 {
    RUN_HOLD_MS
        .iter()
        .find(|(r, _)| *r == rate)
        .map_or(0, |(_, ms)| *ms)
}

/// A Result window in seconds.
fn window((min, max): (u64, u64)) -> Value {
    json!({"min": ms(min), "max": ms(max)})
}

#[expect(clippy::cast_precision_loss, reason = "a few seconds in milliseconds")]
fn ms(value: u64) -> f64 {
    value as f64 / 1000.0
}

/// FNV-1a, 64 bits: a cosmetic hash of a public identifier (never an economic seed).
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The Result's offset from the Commit for round `round` (the ledger's public book ID) at
/// Playback Rate `rate`: inside the rate's Result window, the same on every server and every
/// replay; 0 for a rate the table has not got.
#[must_use]
pub fn reveal_after_ms(round: &str, rate: Rate) -> u64 {
    let Some((min, max)) = result_ms(rate) else {
        return 0;
    };
    let hash = fnv1a(format!("american-roulette/reveal/{round}").as_bytes());
    min + hash % (max - min + 1)
}

impl GameModule for AmericanRoulette {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.model = BookModel::new(context.spendable);
        TableInfo {
            game: GAME.into(),
            name: "American Roulette".into(),
            backend: context.backend,
            unit: context.unit,
            chips: CHIPS.to_vec(),
            limits: TableLimits {
                stake_quantum: STAKE_QUANTUM,
                table_limit: TABLE_LIMIT,
            },
            roster: RosterSummary {
                artifact: "american-roulette-roster.json".into(),
                schema: roster::SCHEMA,
                targets: roster::artifact().targets.len(),
            },
            cadence: cadence(),
            actions: Vec::new(),
            runs: None,
        }
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        let (edit, name) = match command {
            GameCommand::SelectChip { value } => {
                self.apply(BookCommand::SelectChip { value: *value })?;
                return Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]));
            }
            GameCommand::Double => return self.double(),
            GameCommand::PlaceFavourite { book } => {
                let book = self.book_of(book)?;
                self.model
                    .place_book(&book)
                    .map_err(|refusal| self.refusal(refusal))?;
                return Ok(Edit::events(vec![self.book_changed("place_favourite")]));
            }
            GameCommand::Place { target, chips } => (
                BookCommand::Place {
                    target: self.target(target)?,
                    chips: *chips,
                },
                "place",
            ),
            GameCommand::PlaceNeighbours { centre, count } => (
                BookCommand::PlaceNeighbours {
                    centre: self.pocket(centre)?,
                    count: *count,
                },
                "place_neighbours",
            ),
            GameCommand::Remove { target } => (
                BookCommand::Remove {
                    target: self.target(target)?,
                },
                "remove",
            ),
            GameCommand::Undo => (BookCommand::Undo, "undo"),
            GameCommand::Clear => (BookCommand::Clear, "clear"),
            GameCommand::Rebet => (BookCommand::Rebet, "rebet"),
        };
        self.apply(edit)?;
        Ok(Edit::events(vec![self.book_changed(name)]))
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let bet = self.target(target)?;
        let stake = self.model.book().get(&bet).copied().unwrap_or(0);
        let chip = self.model.chip();
        let rooms = [
            (bet.limit() - stake, "target_limit"),
            (self.model.balance(), "insufficient_balance"),
            (TABLE_LIMIT - self.model.active(), "table_limit"),
        ];
        let (room, room_rule) = rooms
            .into_iter()
            .min_by_key(|(room, _)| *room)
            .unwrap_or((0, "target_limit"));
        let mut added = self.model.clone();
        let added = added
            .apply(BookCommand::Place {
                target: bet,
                chips: 1,
            })
            .map(|()| economy::request(added.book()))
            .map_err(|refusal| self.refusal(refusal));
        Ok(TargetQuote {
            id: target_id(bet),
            name: bet.label(),
            payout: bet.profit_ratio(),
            payout_line: None,
            stake,
            chip,
            limit: bet.limit(),
            room: room.max(0),
            room_rule,
            alone: economy::request([(&bet, &chip)]),
            added,
        })
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        if self.model.book().is_empty() {
            return Err(self.refusal(book::Refusal::EmptyBook));
        }
        Ok(economy::request(self.model.book()))
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        self.model
            .commit()
            .map_err(|refusal| self.refusal(refusal))?;
        Ok(self.public_book())
    }

    fn release(&mut self) {
        self.model.release();
    }

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let NativeRound::American(Round { number }) = outcome else {
            return Err(Refusal::new(
                "foreign_outcome",
                "The ledger returned another game's outcome",
                None,
            ));
        };
        let round = Round { number: *number };
        let returns = self
            .model
            .book()
            .iter()
            .map(|(bet, stake)| {
                (
                    target_id(*bet),
                    stake * i64::from(round.return_multiple(*bet)),
                )
            })
            .collect();
        self.model
            .settle(*number)
            .map_err(|refusal| self.refusal(refusal))?;
        Ok((json!({"pocket": number.label()}), returns))
    }

    fn run_outcome(&self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let NativeRound::American(Round { number }) = outcome else {
            return Err(Refusal::new(
                "foreign_outcome",
                "The ledger returned another game's outcome",
                None,
            ));
        };
        if self.model.phase() != book::Phase::Committed {
            return Err(self.refusal(book::Refusal::NotCommitted));
        }
        let round = Round { number: *number };
        let returns = self
            .model
            .book()
            .iter()
            .map(|(bet, stake)| {
                (
                    target_id(*bet),
                    stake * i64::from(round.return_multiple(*bet)),
                )
            })
            .collect();
        Ok((json!({"pocket": number.label()}), returns))
    }

    fn run_hold_ms(&self, rate: Rate) -> u64 {
        run_hold_ms(rate)
    }

    fn credited(&mut self, available: i64) {
        self.model.observe_spendable(available);
    }

    fn reveal_after_ms(&self, round: &str, rate: Rate) -> u64 {
        reveal_after_ms(round, rate)
    }

    fn has_rate(&self, rate: Rate) -> bool {
        result_ms(rate).is_some()
    }

    fn previous_book(&self) -> PublicBook {
        self.model
            .previous()
            .iter()
            .map(|(bet, stake)| (target_id(*bet), *stake))
            .collect()
    }

    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        let book = self.book_of(book)?;
        // The fewest chips: the largest that fits first, which the 0.10 chip always finishes.
        let chips = book
            .values()
            .map(|stake| {
                CHIPS
                    .iter()
                    .rev()
                    .fold((0_u32, *stake), |(chips, left), chip| {
                        let used = left / chip;
                        (chips + u32::try_from(used).unwrap_or(u32::MAX), left % chip)
                    })
            })
            .map(|(chips, _)| chips)
            .sum();
        let covered: BTreeSet<Pocket> = book.keys().flat_map(|bet| bet.numbers()).collect();
        let numbers = roster::felt_order()
            .filter(|pocket| covered.contains(pocket))
            .map(Pocket::label)
            .collect();
        Ok(BookFacts { chips, numbers })
    }

    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        let pockets: Vec<String> = history
            .iter()
            .map(|outcome| outcome["pocket"].as_str().unwrap_or_default().to_owned())
            .collect();
        let foreign = |reason: String| Refusal::new("foreign_outcome", reason, None);
        let figures = statistics::statistics(&pockets).map_err(foreign)?;
        serde_json::to_value(figures).map_err(|error| foreign(error.to_string()))
    }
}
