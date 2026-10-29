use crate::{
    craps::demo::{representative_dice, Bet, DemoTable, Money, CHIPS},
    craps::economy::{Roll, Seat},
    craps::ui,
    craps::view::{ResultKind, SettlementView, TableView},
    economy::{
        adapter::{PreviewError, Wallet},
        quote::types::Quote,
    },
    navigation::{KeyboardMenu, MenuAction, MenuEntry},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use rand::{rngs::StdRng, Rng, SeedableRng};
use ratatui::layout::Rect;
use std::collections::BTreeMap;
use std::time::Duration;
use tachyonfx::{fx, EffectManager, Interpolation, Motion};

/// The refusal of taking down an accepted contract (also served by the Table Server).
pub const LOCKED_CONTRACT: &str =
    "This contract is accepted and locked until it resolves; its odds resolve with it";
/// The refusal of taking down, or adding to, accepted odds (also served by the Table Server).
pub const LOCKED_ODDS: &str =
    "These odds are accepted and locked with their contract until it resolves";

fn settlement_amounts(receipt: &SettlementView, total: u8) -> (Money, Money) {
    match receipt.kind {
        ResultKind::Win => {
            let (numerator, denominator) = receipt.bet.ratio(total);
            let base = receipt.stake + receipt.stake * numerator / denominator;
            (base, receipt.gross_return - base)
        }
        ResultKind::Push => (receipt.stake, receipt.odds),
        ResultKind::Loss => (receipt.stake, receipt.odds),
        ResultKind::Off | ResultKind::Travel | ResultKind::Unresolved => (0, 0),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Target {
    Bet(Bet),
    Odds(u64),
    Number(u8),
    Chip(usize),
    Roll,
    Undo,
    Double,
    Repeat,
    Clear,
    Mode,
    Learn,
    Settings,
    Close,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Overlay {
    None,
    Help,
    Settings,
    Learn,
    Contracts,
    Results,
}
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub rect: Rect,
    pub target: Target,
}
#[derive(Debug)]
struct Throw {
    dice: [u8; 2],
    elapsed: Duration,
    settled: bool,
    /// The table after the roll, which the reveal projects.
    next: Option<DemoTable>,
    /// At a wallet, the balance view as it stood after acceptance, shown until the reveal.
    frozen: Option<Money>,
}

pub(crate) struct ChipFlight {
    pub from: Rect,
    pub to: Rect,
    pub stake: Money,
    pub prefix_width: u16,
    pub elapsed: Duration,
}

pub(crate) struct SettlementChip {
    pub from: Rect,
    pub amount: Money,
    pub kind: ResultKind,
}

pub(crate) struct SettlementMotion {
    pub chips: Vec<SettlementChip>,
    pub elapsed: Duration,
}

pub struct App {
    pub(super) quote_inspector: crate::economy::quote_ui::Inspector,
    pub table: DemoTable,
    pub selected: Bet,
    pub chip: usize,
    pub easy: bool,
    pub overlay: Overlay,
    pub message: String,
    pub quitting: bool,
    pub reduced_motion: bool,
    pub tutorial_total: u8,
    pub tutorial_hard: bool,
    pub tutorial_result: Option<String>,
    pub tutorial_point: Option<u8>,
    pub contract_cursor: usize,
    pub result_cursor: usize,
    pub hits: Vec<Hit>,
    pub effects: EffectManager<(&'static str, usize)>,
    pub motion_area: Rect,
    pub bet_menu: Option<KeyboardMenu<Bet>>,
    pub chip_menu: Option<KeyboardMenu<usize>>,
    pub odds_menu: Option<KeyboardMenu<u64>>,
    rng: StdRng,
    roll_seed: u64,
    throw: Option<Throw>,
    pub replay: Option<crate::craps::capture::CaptureFixture>,
    replay_round: usize,
    pub(crate) chip_cues: BTreeMap<Target, tachyonfx::Effect>,
    pub(crate) chip_cue_areas: Vec<(Target, Rect)>,
    pub(crate) chip_locations: BTreeMap<u64, (Rect, Option<u8>, u16)>,
    pub(crate) chip_flights: Vec<ChipFlight>,
    pub(crate) settlement_motion: Option<SettlementMotion>,
    pub(crate) return_area: Rect,
    pub show_wager_book: bool,
    /// The status-line text of the last refusal, shown in red while it is the message.
    pub refusal: Option<String>,
    seat: Option<Seat>,
}
impl App {
    pub fn new(seed: u64, reduced_motion: bool) -> Self {
        let table = DemoTable::default();
        Self {
            quote_inspector: crate::economy::quote_ui::Inspector::default(),
            table,
            selected: Bet::Pass,
            chip: 0,
            easy: false,
            overlay: Overlay::None,
            message: "Select a spot. Place a chip. Roll when ready.".into(),
            quitting: false,
            reduced_motion,
            tutorial_total: 7,
            tutorial_hard: false,
            tutorial_result: None,
            tutorial_point: None,
            contract_cursor: 0,
            result_cursor: 0,
            hits: Vec::new(),
            effects: EffectManager::default(),
            motion_area: Rect::default(),
            bet_menu: None,
            chip_menu: None,
            odds_menu: None,
            rng: StdRng::seed_from_u64(seed),
            roll_seed: seed,
            throw: None,
            replay: None,
            replay_round: 0,
            chip_cues: BTreeMap::new(),
            chip_cue_areas: vec![],
            chip_locations: BTreeMap::new(),
            chip_flights: vec![],
            settlement_motion: None,
            return_area: Rect::default(),
            show_wager_book: true,
            refusal: None,
            seat: None,
        }
    }
    /// Seats this table at the casino's wallet: its balance becomes a view of the player's
    /// available CHIPS minus this table's reservations, and Space commits through the economy.
    #[must_use]
    pub fn with_wallet(mut self, wallet: Wallet) -> Self {
        let mut seat = Seat::new(wallet);
        match seat.restore() {
            Ok(Some(snapshot)) => {
                self.roll_seed = snapshot.seed;
                self.table = snapshot.table;
            }
            Ok(None) => {}
            Err(error) => self.refuse(format!("Economy error: {error} · strict recovery required")),
        }
        self.seat = Some(seat);
        self.sync_balance();
        self
    }
    /// Refreshes the balance view from the wallet. Until the reveal the view stays as it
    /// stood after acceptance, so the drawn result never leaks.
    fn sync_balance(&mut self) {
        let Some(seat) = &self.seat else {
            return;
        };
        let view = match &self.throw {
            Some(Throw {
                frozen: Some(frozen),
                settled: false,
                ..
            }) => *frozen,
            Some(_) | None => seat.view(&self.table),
        };
        self.table.set_balance(view);
    }
    fn refuse(&mut self, text: String) {
        let text = crate::presentation::restate_amounts(&text);
        self.message.clone_from(&text);
        self.refusal = Some(text);
    }
    fn highlighted_quote(&self) -> Result<Quote, PreviewError> {
        if let Some(entry) = self.odds_menu.as_ref().and_then(|menu| menu.selected()) {
            let seat = self.seat.as_ref().ok_or(PreviewError::Detached)?;
            return seat.preview_odds(&self.table, entry.value, self.chip_amount());
        }
        let bet = self
            .bet_menu
            .as_ref()
            .and_then(|menu| menu.selected())
            .map_or(self.selected, |entry| entry.value);
        self.preview_quote(bet, self.chip_amount())
    }
    pub(super) fn quote_rows(&self) -> crate::economy::quote_ui::QuoteRows {
        crate::economy::quote_ui::QuoteRows::new(
            &self.highlighted_quote(),
            self.seat.as_ref().map(Seat::wallet),
        )
    }
    /// The quote of `bet` at `chip` cents on the current table state, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or the bet fails the table rules or cannot be priced.
    pub fn preview_quote(&self, bet: Bet, chip: Money) -> Result<Quote, PreviewError> {
        let seat = self.seat.as_ref().ok_or(PreviewError::Detached)?;
        seat.preview(&self.table, bet, chip)
    }
    /// The quotes of every book the next roll would commit (D70), without committing them.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or a book fails the table rules or cannot be priced.
    pub fn preview_book(&self) -> Result<Vec<Quote>, PreviewError> {
        let seat = self.seat.as_ref().ok_or(PreviewError::Detached)?;
        seat.preview_books(&self.table)
    }

    pub(super) fn candidate_refusal(&self) -> Option<String> {
        self.seat.as_ref()?;
        let mut projected = self.table.clone();
        let placed = if let Some(entry) = self.bet_menu.as_ref().and_then(|m| m.selected()) {
            if !entry.enabled {
                return None;
            }
            projected.place(entry.value, self.chip_amount())
        } else {
            let entry = self.odds_menu.as_ref().and_then(|m| m.selected())?;
            if !entry.enabled {
                return None;
            }
            projected.odds(entry.value, self.chip_amount())
        };
        match placed {
            Ok(()) => self.layout_refusal(&projected),
            Err(error) => Some(format!("Refused before deal: {error}")),
        }
    }

    pub(super) fn book_refusal(&self) -> Option<String> {
        self.layout_refusal(&self.table)
    }

    fn layout_refusal(&self, table: &DemoTable) -> Option<String> {
        let seat = self.seat.as_ref()?;
        match seat.preflight_books(table) {
            Ok(Some(refused)) => Some(crate::economy::quote_ui::projected_refusal(&refused)),
            Ok(None) => None,
            Err(error) => Some(format!("Refused before deal: {error}")),
        }
    }
    pub fn capture_replay(
        fixture: crate::craps::capture::CaptureFixture,
        reduced: bool,
    ) -> Result<Self, String> {
        fixture.validate()?;
        let mut app = Self::new(0, reduced);
        app.selected = fixture.bet_type()?;
        app.table = fixture.initial_table()?;
        app.table.off_come_out = fixture.initial_off_come_out.unwrap_or(fixture.off_come_out);
        app.chip = CHIPS
            .iter()
            .position(|a| *a == fixture.bet.as_ref().map_or(CHIPS[0], |b| b.stake_cents))
            .ok_or("Captured stake is not a supported chip denomination")?;
        app.message =
            "CAPTURE REPLAY · Place the selected chip, then roll the recorded outcome.".into();
        app.replay = Some(fixture);
        Ok(app)
    }
    pub fn view(&self) -> TableView {
        self.table.view()
    }
    pub fn chip_amount(&self) -> Money {
        CHIPS[self.chip]
    }
    pub fn busy(&self) -> bool {
        self.throw.is_some()
    }
    pub fn throw_progress(&self) -> Option<f32> {
        self.throw
            .as_ref()
            .map(|t| (t.elapsed.as_millis() as f32 / 1000.0).min(1.0))
    }
    pub(crate) fn throw_elapsed(&self) -> Option<Duration> {
        self.throw.as_ref().map(|throw| throw.elapsed)
    }
    pub fn displayed_dice(&self) -> Option<[u8; 2]> {
        match &self.throw {
            Some(t) if t.elapsed.as_millis() < 1000 => Some([
                ((t.elapsed.as_millis() / 70) % 6 + 1) as u8,
                ((t.elapsed.as_millis() / 70 * 5 + 3) % 6 + 1) as u8,
            ]),
            Some(t) => Some(t.dice),
            None => self.table.dice,
        }
    }
    pub fn status(&self) -> &str {
        match &self.throw {
            Some(t) if t.elapsed.as_millis() < 1000 => "DICE IN MOTION",
            Some(t) if !t.settled => "DICE REVEALED",
            Some(_) => "ROLL SETTLED",
            None if self.table.point.is_some() => "POINT ROLL",
            None => "COME-OUT ROLL",
        }
    }
    pub fn tick(&mut self, dt: Duration) {
        self.advance_clock(dt);
        self.sync_balance();
    }
    fn advance_clock(&mut self, dt: Duration) {
        if let Some(motion) = &mut self.settlement_motion {
            motion.elapsed += dt;
            if motion.elapsed >= Duration::from_millis(760) {
                self.settlement_motion = None;
            }
        }
        for flight in &mut self.chip_flights {
            flight.elapsed += dt;
        }
        self.chip_flights
            .retain(|f| f.elapsed < Duration::from_millis(320));
        let settle = if let Some(t) = &mut self.throw {
            t.elapsed += dt;
            t.elapsed.as_millis() >= 1400 && !t.settled
        } else {
            false
        };
        if settle {
            self.settle_throw();
        }
        if self
            .throw
            .as_ref()
            .is_some_and(|t| t.elapsed.as_millis() >= 2400)
        {
            self.throw = None;
        }
    }
    fn settle_throw(&mut self) {
        let Some(t) = &mut self.throw else { return };
        if t.settled {
            return;
        }
        t.settled = true;
        let dice = t.dice;
        if let Some(next) = t.next.take() {
            self.table = next;
        }
        self.message = format!(
            "{} + {} = {}. Net {} · returned {}",
            dice[0],
            dice[1],
            dice[0] + dice[1],
            crate::craps::demo::money(self.table.last_net),
            crate::craps::demo::money(self.table.last_return)
        );
        let notes: Vec<String> = [
            self.refusal.take(),
            self.seat.as_ref().and_then(Seat::payable_text),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !notes.is_empty() {
            let text = format!("{} · {}", self.message, notes.join(" · "));
            self.refuse(text);
        }
        self.sync_balance();
        if !self.reduced_motion {
            self.arm_settlement_motion();
            let color = if self
                .table
                .settlements
                .iter()
                .any(|s| s.kind == crate::craps::view::ResultKind::Win)
                || self.table.last_net >= 0
            {
                ui::GOLD
            } else {
                ui::RED
            };
            self.effects.add_unique_effect(
                ("settlement", 0),
                fx::fade_from_fg(color, (700, Interpolation::SineOut)).with_area(self.motion_area),
            );
        }
    }
    fn settlement_origin(&self, receipt: &SettlementView, odds: bool) -> Option<Rect> {
        let target = if odds {
            Target::Odds(receipt.id)
        } else {
            Target::Bet(receipt.bet)
        };
        let own_point = match receipt.bet {
            Bet::Come | Bet::DontCome => receipt.point.is_some(),
            Bet::Pass
            | Bet::DontPass
            | Bet::Win(_)
            | Bet::Lose(_)
            | Bet::Hard(_)
            | Bet::Field
            | Bet::Seven
            | Bet::Craps
            | Bet::Two
            | Bet::Three
            | Bet::Twelve
            | Bet::Eleven
            | Bet::Ce => false,
        };
        if odds || !own_point {
            return self
                .chip_cue_areas
                .iter()
                .find(|(t, _)| *t == target)
                .map(|(_, r)| *r);
        }
        let (area, _, prefix) = self.chip_locations.get(&receipt.id)?;
        let label = format!("●{}", crate::craps::ui::compact_money(receipt.stake));
        let width = label.chars().count() as u16;
        Some(Rect::new(
            area.x + (area.width / 2).saturating_sub((width + prefix) / 2) + prefix,
            area.y,
            width,
            1,
        ))
    }
    fn arm_settlement_motion(&mut self) {
        let elapsed = self
            .throw
            .as_ref()
            .unwrap()
            .elapsed
            .saturating_sub(Duration::from_millis(1400));
        if elapsed >= Duration::from_millis(760) {
            return;
        }
        let Some(dice) = self.table.dice else { return };
        let mut chips = Vec::new();
        for receipt in &self.table.settlements {
            let (base, odds) = settlement_amounts(receipt, dice[0] + dice[1]);
            for (attached, amount) in [(false, base), (true, odds)] {
                if amount == 0 {
                    continue;
                }
                if let Some(from) = self.settlement_origin(receipt, attached) {
                    chips.push(SettlementChip {
                        from,
                        amount,
                        kind: receipt.kind,
                    });
                }
            }
        }
        self.settlement_motion = Some(SettlementMotion { chips, elapsed });
    }
    pub fn start_roll(&mut self) {
        if self.busy() || self.settle_payables() {
            return;
        }
        self.sync_balance();
        if self.table.wagers().is_empty() {
            self.message = "Place a bet before rolling".into();
            return;
        }
        let Some((dice, next, frozen)) = self.draw() else {
            self.sync_balance();
            return;
        };
        self.chip_cues.clear();
        self.settlement_motion = None;
        self.throw = Some(Throw {
            dice,
            elapsed: Duration::ZERO,
            settled: false,
            next: Some(next),
            frozen,
        });
        self.sync_balance();
        if !self.reduced_motion {
            self.effects.add_unique_effect(
                ("throw", 0),
                fx::sweep_in(
                    Motion::LeftToRight,
                    6,
                    1,
                    ui::BG,
                    (450, Interpolation::QuadOut),
                )
                .with_area(self.motion_area),
            );
        }
        if self.reduced_motion {
            self.settle_throw();
            self.throw = None;
        }
    }
    /// The next captured roll, when the layout matches the capture; draws no chance and
    /// emits nothing.
    fn replay_dice(&mut self) -> Option<[u8; 2]> {
        let fixture = self.replay.as_ref()?;
        let Some(fixture) = fixture.round(self.replay_round) else {
            self.message = "Capture replay complete. Restart to review this witness again.".into();
            return None;
        };
        let wagers = self.table.wagers();
        if wagers.len()
            != fixture.bets().count()
                + fixture.initial_contracts.len()
                + fixture.initial_board_bets.len()
            || fixture.bets().any(|captured| {
                !wagers.iter().any(|w| {
                    w.bet.target_id() == captured.target_id
                        && w.stake == captured.stake_cents
                        && w.odds == 0
                        && w.point.is_none()
                })
            })
            || fixture.initial_contracts.iter().any(|held| {
                !wagers.iter().any(|w| {
                    w.bet.target_id() == held.target_id
                        && w.stake == held.stake_cents
                        && w.odds == fixture.placed_odds(held)
                        && w.point == Some(held.own_point)
                })
            })
            || fixture.initial_board_bets.iter().any(|held| {
                !wagers.iter().any(|w| {
                    w.bet.target_id() == held.target_id
                        && w.stake == held.stake_cents
                        && w.odds == 0
                        && w.point.is_none()
                })
            })
            || self.table.balance() != fixture.placed.balance_cents
            || self.table.total() != fixture.placed.active_stake_cents
            || self.table.point != fixture.initial.point
            || self.table.rolls != fixture.initial_rolls
            || self.table.off_come_out != fixture.off_come_out
            || self.table.keep_winners
            || self.table.off_next
        {
            self.message =
                "Capture replay needs the original wager, stake, point and off setting.".into();
            return None;
        }
        self.replay_round += 1;
        Some(fixture.result.dice)
    }
    /// Draws the roll: a capture's recorded dice, the standalone table's own dice, or, at a
    /// wallet, the dice drawn inside the economy's commit call after every book of the roll
    /// is quoted and admitted (and settled or advanced right after the draw).
    fn draw(&mut self) -> Option<([u8; 2], DemoTable, Option<Money>)> {
        if self.replay.is_some() {
            let dice = self.replay_dice()?;
            return self.project(dice).map(|next| (dice, next, None));
        }
        let Some(seat) = self.seat.as_mut() else {
            let dice = [self.rng.random_range(1..=6), self.rng.random_range(1..=6)];
            return self.project(dice).map(|next| (dice, next, None));
        };
        let roll = seat.roll_owned(&self.table, self.roll_seed);
        match roll {
            Roll::Stopped { layout, note } => {
                self.table = layout;
                self.refuse(note);
                None
            }
            Roll::Drawn(drawn) => {
                self.table = drawn.layout;
                match drawn.note {
                    Some(note) => self.refuse(note),
                    None => self.refusal = None,
                }
                Some((drawn.dice, drawn.next, Some(drawn.frozen)))
            }
        }
    }
    /// The table after `dice`, for the reveal to project.
    fn project(&mut self, dice: [u8; 2]) -> Option<DemoTable> {
        let mut next = self.table.clone();
        match next.roll(dice) {
            Ok(()) => Some(next),
            Err(error) => {
                self.message = error;
                None
            }
        }
    }
    /// Settles the books an earlier roll drew but could not settle; true when there were
    /// any, so this Space rolls nothing.
    fn settle_payables(&mut self) -> bool {
        let Some(seat) = self.seat.as_mut() else {
            return false;
        };
        let Some(note) = seat.settle_payables() else {
            return false;
        };
        if seat.owes() {
            self.refuse(note);
        } else {
            self.refusal = None;
            self.message = note;
        }
        self.sync_balance();
        true
    }
    /// Adds the selected chip as odds; a wallet table refuses a second attachment once the
    /// contract's odds are accepted (they are locked with it).
    fn add_odds(&mut self, id: u64) -> Result<(), String> {
        if self.seat.as_ref().is_some_and(|seat| seat.odds_locked(id)) {
            return Err(LOCKED_ODDS.into());
        }
        self.table.odds(id, self.chip_amount())
    }
    /// Takes a wager down at par; an accepted contract is locked until it resolves.
    fn take_down(&mut self, id: u64) -> Result<(), String> {
        if self.seat.as_ref().is_some_and(|seat| seat.is_locked(id)) {
            return Err(LOCKED_CONTRACT.into());
        }
        self.table.remove(id)
    }
    /// Takes a contract's odds down; accepted odds are locked with their contract.
    fn take_down_odds(&mut self, id: u64) -> Result<(), String> {
        if self.seat.as_ref().is_some_and(|seat| seat.odds_locked(id)) {
            return Err(LOCKED_ODDS.into());
        }
        self.table.remove_odds(id)
    }
    /// Clears the layout but keeps accepted contracts and their accepted odds.
    fn clear_unlocked(&mut self) -> Result<(), String> {
        let Some(seat) = &self.seat else {
            return self.table.clear();
        };
        self.table
            .clear_keeping(|id| seat.is_locked(id), |id| seat.odds_locked(id))
    }
    pub fn skip(&mut self) {
        self.effects = EffectManager::default();
        self.chip_cues.clear();
        self.settle_throw();
        self.throw = None;
        self.chip_flights.clear();
        self.settlement_motion = None;
    }
    fn report(&mut self, result: Result<(), String>) {
        self.message = match result {
            Ok(()) => "Betting layout updated".into(),
            Err(e) => e,
        };
    }
    pub fn visible_bets(&self) -> Vec<Bet> {
        Bet::all()
            .into_iter()
            .filter(|b| !self.easy || b.easy())
            .collect()
    }
    fn open_bet_menu(&mut self) {
        let selected = self
            .visible_bets()
            .iter()
            .position(|b| *b == self.selected)
            .unwrap_or(0);
        self.bet_menu = Some(
            KeyboardMenu::new(
                self.visible_bets()
                    .into_iter()
                    .map(|bet| {
                        let shortcut = match bet {
                            Bet::Pass => "p".into(),
                            Bet::DontPass => "dp".into(),
                            Bet::Come => "c".into(),
                            Bet::DontCome => "dc".into(),
                            Bet::Win(n) => format!("w{n}"),
                            Bet::Lose(n) => format!("l{n}"),
                            Bet::Hard(n) => format!("h{n}"),
                            Bet::Field => "f".into(),
                            Bet::Seven => "7".into(),
                            Bet::Craps => "x".into(),
                            Bet::Two => "2".into(),
                            Bet::Three => "3".into(),
                            Bet::Eleven => "11".into(),
                            Bet::Twelve => "12".into(),
                            Bet::Ce => "e".into(),
                        };
                        let entry = MenuEntry::new(
                            bet,
                            format!("{} · {}", bet.label(), bet.ratio_label()),
                            shortcut,
                        );
                        match self.table.can_place(bet, self.chip_amount()) {
                            Ok(()) => entry,
                            Err(reason) => entry.disabled(reason),
                        }
                    })
                    .collect(),
            )
            .with_selected_index(selected),
        );
    }
    fn open_odds_menu(&mut self) {
        let mut used = BTreeMap::<String, usize>::new();
        let entries = self
            .table
            .wagers()
            .iter()
            .filter_map(|w| {
                let point = w.point?;
                let stem = match w.bet {
                    Bet::Pass => "p".into(),
                    Bet::DontPass => "dp".into(),
                    Bet::Come => format!("c{point}"),
                    Bet::DontCome => format!("dc{point}"),
                    _ => return None,
                };
                let count = used.entry(stem.clone()).or_default();
                *count += 1;
                let mnemonic = if *count == 1 {
                    stem
                } else {
                    format!("{stem}-{count}")
                };
                let remaining = w.odds_limit() - w.odds;
                let entry = MenuEntry::new(
                    w.id,
                    format!(
                        "{} @{point} · WORKING · base ●{} · odds ●{} · left {}",
                        w.bet.label(),
                        crate::craps::demo::money(w.stake),
                        crate::craps::demo::money(w.odds),
                        crate::craps::demo::money(remaining)
                    ),
                    mnemonic,
                );
                let locked = self
                    .seat
                    .as_ref()
                    .is_some_and(|seat| seat.odds_locked(w.id));
                Some(if locked {
                    entry.disabled(LOCKED_ODDS)
                } else if self.chip_amount() > remaining {
                    entry.disabled("1x parent cap: select a smaller chip or remove existing odds")
                } else if self.chip_amount() > self.table.balance() {
                    entry.disabled("Not enough available CHIPS")
                } else {
                    entry
                })
            })
            .collect::<Vec<_>>();
        if entries.is_empty() {
            self.message = "Odds need an established Pass / Don't Pass / Come / Don't Come point. Place the base, then roll its point first.".into();
            return;
        }
        self.odds_menu = Some(KeyboardMenu::new(entries));
    }
    fn cycle(&mut self, delta: i32) {
        let bets = self.visible_bets();
        let current = bets.iter().position(|b| *b == self.selected).unwrap_or(0);
        let next = (current as i32 + delta).rem_euclid(bets.len() as i32) as usize;
        self.selected = bets[next];
        self.tutorial_result = None;
        self.tutorial_point = None;
    }
    fn move_spatial(&mut self, dx: i32, dy: i32) {
        let Some(origin) = self
            .hits
            .iter()
            .find(|h| h.target == Target::Bet(self.selected))
        else {
            self.cycle(if dx + dy < 0 { -1 } else { 1 });
            return;
        };
        let x = origin.rect.x as i32 + origin.rect.width as i32 / 2;
        let y = origin.rect.y as i32 + origin.rect.height as i32 / 2;
        let next = self
            .hits
            .iter()
            .filter_map(|h| {
                let Target::Bet(bet) = h.target else {
                    return None;
                };
                let hx = h.rect.x as i32 + h.rect.width as i32 / 2 - x;
                let hy = h.rect.y as i32 + h.rect.height as i32 / 2 - y;
                let along = hx * dx + hy * dy;
                if along <= 0 {
                    return None;
                }
                let across = (hx * dy - hy * dx).abs();
                Some((along + across * 4, bet))
            })
            .min_by_key(|(score, _)| *score);
        if let Some((_, bet)) = next {
            self.selected = bet;
            self.tutorial_result = None;
        }
    }
    pub fn action(&mut self, target: Target) {
        self.sync_balance();
        self.act(target);
        self.sync_balance();
    }
    fn act(&mut self, target: Target) {
        if self.busy() {
            if target == Target::Roll {
                self.skip();
            }
            return;
        }
        match target {
            Target::Bet(bet) => {
                self.selected = bet;
                if self.overlay == Overlay::Learn {
                    self.tutorial_result = None;
                } else {
                    let result = self.table.place(bet, self.chip_amount());
                    if result.is_ok() {
                        self.pulse(Target::Bet(bet));
                    }
                    self.report(result);
                }
            }
            Target::Odds(id) => {
                let result = self.add_odds(id);
                if result.is_ok() {
                    self.pulse(Target::Odds(id));
                }
                self.report(result);
            }
            Target::Number(n) => {
                let bets = number_bets(n, self.table.point, self.easy);
                let batch: Vec<_> = bets.into_iter().map(|b| (b, self.chip_amount())).collect();
                let result = self.table.place_batch(&batch);
                if result.is_ok() {
                    for (bet, _) in batch {
                        self.pulse(Target::Bet(bet));
                    }
                }
                self.report(result);
            }
            Target::Chip(i) => self.chip = i,
            Target::Roll => self.start_roll(),
            Target::Undo => {
                self.chip_cues.clear();
                let r = self.table.undo();
                self.report(r);
            }
            Target::Double => {
                self.chip_cues.clear();
                let before = self.table.wagers().to_vec();
                let r = self.table.double();
                if r.is_ok() {
                    self.pulse_changed_bases(&before);
                }
                self.report(r);
            }
            Target::Repeat => {
                self.chip_cues.clear();
                let before = self.table.wagers().to_vec();
                let r = self.table.rebet();
                if r.is_ok() {
                    self.pulse_changed_bases(&before);
                }
                self.report(r);
            }
            Target::Clear => {
                self.chip_cues.clear();
                let r = self.clear_unlocked();
                self.report(r);
            }
            Target::Mode => {
                if !self.easy && self.table.wagers().iter().any(|w| !w.bet.easy()) {
                    self.message = "Clear or resolve Full Mode bets before Easy Mode".into();
                } else {
                    self.easy = !self.easy;
                    if !self.visible_bets().contains(&self.selected) {
                        self.selected = Bet::Field;
                    }
                    self.message = if self.easy {
                        "Easy Mode: one-roll and Place to Win spots"
                    } else {
                        "Full Mode: all captured bet families"
                    }
                    .into();
                }
            }
            Target::Learn => {
                self.overlay = if self.overlay == Overlay::Learn {
                    Overlay::None
                } else {
                    Overlay::Learn
                };
                self.tutorial_result = None;
                self.tutorial_point = None;
            }
            Target::Settings => self.overlay = Overlay::Settings,
            Target::Close => self.overlay = Overlay::None,
        }
    }
    fn pulse(&mut self, target: Target) {
        if self.reduced_motion {
            return;
        }
        // Accepted edits bind to the named wager rather than the current hit
        // list index. Geometry is resolved after the new amount is rendered.
        self.chip_cues.insert(
            target,
            fx::fade_from_fg(ui::WHITE, (250, Interpolation::SineOut)),
        );
    }
    fn pulse_changed_bases(&mut self, before: &[crate::craps::demo::Wager]) {
        let changed = self
            .table
            .wagers()
            .iter()
            .filter(|w| {
                !before
                    .iter()
                    .any(|old| old.id == w.id && old.stake == w.stake)
            })
            .map(|w| w.bet)
            .collect::<Vec<_>>();
        for bet in changed {
            self.pulse(Target::Bet(bet));
        }
    }
    pub fn key(&mut self, key: KeyEvent) {
        self.sync_balance();
        if self.quote_inspector.handle(key) {
            return;
        }
        self.handle_key(key);
        self.sync_balance();
    }
    fn handle_bet_menu(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Enter {
            if let Some(reason) = self.candidate_refusal() {
                self.refuse(reason);
                return true;
            }
        }
        let Some(menu) = &mut self.bet_menu else {
            return false;
        };
        match menu.handle(key) {
            MenuAction::Highlight(bet) => self.selected = bet,
            MenuAction::Select(bet) => {
                self.bet_menu = None;
                self.action(Target::Bet(bet));
            }
            MenuAction::Cancel => self.bet_menu = None,
            MenuAction::None => {}
        }
        true
    }
    fn handle_key(&mut self, key: KeyEvent) {
        let key = if self.bet_menu.is_none()
            && self.chip_menu.is_none()
            && self.odds_menu.is_none()
            && !matches!(self.overlay, Overlay::Help | Overlay::Settings)
        {
            crate::navigation::normalize_navigation_key(key)
        } else {
            key
        };
        if key.kind == crossterm::event::KeyEventKind::Release
            || key.kind == crossterm::event::KeyEventKind::Repeat && key.code == KeyCode::Enter
        {
            return;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.quitting = true;
            return;
        }
        if self.handle_bet_menu(key) {
            return;
        }
        if let Some(menu) = &mut self.chip_menu {
            match menu.handle(key) {
                MenuAction::Select(chip) => {
                    self.chip = chip;
                    self.chip_menu = None;
                }
                MenuAction::Cancel => self.chip_menu = None,
                _ => {}
            }
            return;
        }
        if let Some(menu) = &mut self.odds_menu {
            match menu.handle(key) {
                MenuAction::Select(id) => {
                    self.odds_menu = None;
                    self.overlay = Overlay::None;
                    self.action(Target::Odds(id));
                }
                MenuAction::Cancel => self.odds_menu = None,
                _ => {}
            }
            return;
        }
        if key.code == KeyCode::Char('q') {
            self.quitting = true;
            return;
        }
        if key.code == KeyCode::Esc {
            if self.busy() {
                self.skip();
            } else {
                self.overlay = Overlay::None;
            }
            return;
        }
        if self.busy() {
            if matches!(key.code, KeyCode::Char(' ') | KeyCode::Enter) {
                self.skip();
            }
            return;
        }
        match self.overlay {
            Overlay::Help => {
                if matches!(
                    key.code,
                    KeyCode::Char('?') | KeyCode::Char('h') | KeyCode::Enter
                ) {
                    self.overlay = Overlay::None;
                }
                return;
            }
            Overlay::Settings => {
                match key.code {
                    KeyCode::Char('k') => self.table.keep_winners = !self.table.keep_winners,
                    KeyCode::Char('t') => self.table.off_next = !self.table.off_next,
                    KeyCode::Char('b') => self.table.off_come_out = !self.table.off_come_out,
                    KeyCode::Char('a') => self.reduced_motion = !self.reduced_motion,
                    _ => {}
                }
                return;
            }
            Overlay::Contracts => {
                let len = self.table.wagers().len();
                if len == 0 {
                    self.overlay = Overlay::None;
                    return;
                }
                self.contract_cursor = self.contract_cursor.min(len - 1);
                match key.code {
                    KeyCode::Char('b') | KeyCode::Char('O') => self.open_odds_menu(),
                    KeyCode::Up | KeyCode::Left => {
                        self.contract_cursor = self.contract_cursor.saturating_sub(1)
                    }
                    KeyCode::Down | KeyCode::Right => {
                        self.contract_cursor = (self.contract_cursor + 1).min(len - 1)
                    }
                    KeyCode::Char('o') | KeyCode::Enter => {
                        let id = self.table.wagers()[self.contract_cursor].id;
                        let r = self.add_odds(id);
                        if r.is_ok() {
                            self.pulse(Target::Odds(id));
                        }
                        self.report(r);
                    }
                    KeyCode::Char('x') => {
                        self.chip_cues.clear();
                        let id = self.table.wagers()[self.contract_cursor].id;
                        let r = self.take_down(id);
                        self.report(r);
                    }
                    KeyCode::Char('d') => {
                        self.chip_cues.clear();
                        let id = self.table.wagers()[self.contract_cursor].id;
                        let r = self.take_down_odds(id);
                        self.report(r);
                    }
                    _ => {}
                }
                return;
            }
            Overlay::Results => {
                let len = self.table.settlements.len();
                match key.code {
                    KeyCode::Up | KeyCode::Left => {
                        self.result_cursor = self.result_cursor.saturating_sub(1)
                    }
                    KeyCode::Down | KeyCode::Right => {
                        self.result_cursor = (self.result_cursor + 1).min(len.saturating_sub(1))
                    }
                    KeyCode::Char('v') => self.overlay = Overlay::None,
                    _ => {}
                }
                return;
            }
            Overlay::Learn => {
                match key.code {
                    KeyCode::Left => self.cycle(-1),
                    KeyCode::Right | KeyCode::Tab => self.cycle(1),
                    KeyCode::Up => self.tutorial_total = (self.tutorial_total + 1).min(12),
                    KeyCode::Down => {
                        self.tutorial_total = self.tutorial_total.saturating_sub(1).max(2)
                    }
                    KeyCode::Char('d') => self.tutorial_hard = !self.tutorial_hard,
                    KeyCode::Char('r') => {
                        self.tutorial_point = None;
                        self.tutorial_result = None;
                    }
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        let dice = representative_dice(self.tutorial_total, self.tutorial_hard);
                        let w = crate::craps::demo::Wager {
                            id: 0,
                            bet: self.selected,
                            stake: 500,
                            odds: 0,
                            point: self.tutorial_point,
                        };
                        let result = crate::craps::demo::outcome(&w, dice);
                        self.tutorial_result = Some(format!(
                            "{} + {} = {} → {:?}",
                            dice[0], dice[1], self.tutorial_total, result
                        ));
                        self.tutorial_point = match result {
                            crate::craps::view::ResultKind::Travel => Some(self.tutorial_total),
                            crate::craps::view::ResultKind::Unresolved => self.tutorial_point,
                            _ => None,
                        };
                    }
                    KeyCode::Char('L') => self.overlay = Overlay::None,
                    _ => {}
                }
                return;
            }
            Overlay::None => {}
        }
        match key.code {
            KeyCode::Tab => self.cycle(1),
            KeyCode::BackTab => self.cycle(-1),
            KeyCode::Left => self.move_spatial(-1, 0),
            KeyCode::Right => self.move_spatial(1, 0),
            KeyCode::Up => self.move_spatial(0, -1),
            KeyCode::Down => self.move_spatial(0, 1),
            KeyCode::Enter | KeyCode::Char('+') => self.action(Target::Bet(self.selected)),
            KeyCode::Char(' ') => self.start_roll(),
            KeyCode::Char('[') => self.chip = self.chip.saturating_sub(1),
            KeyCode::Char(']') => self.chip = (self.chip + 1).min(CHIPS.len() - 1),
            KeyCode::Char(c @ '1'..='7') => self.chip = (c as u8 - b'1') as usize,
            KeyCode::Char('u') | KeyCode::Backspace => self.action(Target::Undo),
            KeyCode::Char('d') => self.action(Target::Double),
            KeyCode::Char('r') => self.action(Target::Repeat),
            KeyCode::Char('c') => self.action(Target::Clear),
            KeyCode::Char('m') => self.action(Target::Mode),
            KeyCode::Char('L') => self.action(Target::Learn),
            KeyCode::Char('s') => self.overlay = Overlay::Settings,
            KeyCode::Char('?') => self.overlay = Overlay::Help,
            KeyCode::Char('o') => self.overlay = Overlay::Contracts,
            KeyCode::Char('O') => self.open_odds_menu(),
            KeyCode::Char('n') => self.show_wager_book = !self.show_wager_book,
            KeyCode::Char('v') => {
                self.overlay = Overlay::Results;
                self.result_cursor = 0;
            }
            KeyCode::Char('K') => self.table.keep_winners = !self.table.keep_winners,
            KeyCode::Char('t') => self.table.off_next = !self.table.off_next,
            KeyCode::Char('b') => self.open_bet_menu(),
            KeyCode::Char('i') => self.chip_menu = Some(crate::navigation::chip_menu_at(self.chip)),
            KeyCode::Char('x') => {
                self.chip_cues.clear();
                if let Some(w) = self
                    .table
                    .wagers()
                    .iter()
                    .rev()
                    .find(|w| w.bet == self.selected)
                {
                    let id = w.id;
                    let r = self.take_down(id);
                    self.report(r);
                }
            }
            _ => {}
        }
    }
    pub fn mouse(&mut self, event: MouseEvent) {
        self.sync_balance();
        self.handle_mouse(event);
        self.sync_balance();
    }
    fn handle_mouse(&mut self, event: MouseEvent) {
        if self.bet_menu.is_some() || self.chip_menu.is_some() || self.odds_menu.is_some() {
            return;
        }
        if self.busy() {
            if event.kind == MouseEventKind::Down(MouseButton::Left)
                && self.hits.iter().any(|h| {
                    h.target == Target::Roll && h.rect.contains((event.column, event.row).into())
                })
            {
                self.skip();
            }
            return;
        }
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(hit) = self
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.rect.contains((event.column, event.row).into()))
                {
                    self.action(hit.target);
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                if let Some(hit) = self
                    .hits
                    .iter()
                    .find(|h| h.rect.contains((event.column, event.row).into()))
                {
                    if let Target::Bet(bet) = hit.target {
                        self.selected = bet;
                        if let Some(w) = self.table.wagers().iter().rev().find(|w| w.bet == bet) {
                            let id = w.id;
                            let r = self.take_down(id);
                            self.report(r);
                        }
                    }
                }
            }
            MouseEventKind::ScrollUp => self.chip = (self.chip + 1).min(CHIPS.len() - 1),
            MouseEventKind::ScrollDown => self.chip = self.chip.saturating_sub(1),
            _ => {}
        }
    }
}
/// The spots a bet on total `n` covers (My Numbers): every spot that wins on it, for the phase
/// (`point`) and the layout (`easy`).
pub fn number_bets(n: u8, point: Option<u8>, easy: bool) -> Vec<Bet> {
    let mut bets = match n {
        2 => vec![Bet::Field, Bet::Two],
        3 => vec![Bet::Field, Bet::Three],
        4 | 9 | 10 => vec![Bet::Win(n), Bet::Field],
        5 | 6 | 8 => vec![Bet::Win(n)],
        7 => vec![Bet::Seven],
        11 => vec![Bet::Field, Bet::Eleven],
        12 => vec![Bet::Field, Bet::Twelve],
        _ => Vec::new(),
    };
    if !easy {
        match n {
            2 | 3 | 12 => {
                bets.extend([Bet::Craps, Bet::Ce]);
                bets.push(if point.is_some() {
                    Bet::DontCome
                } else {
                    Bet::DontPass
                });
            }
            7 => {
                bets.extend(crate::craps::demo::POINTS.map(Bet::Lose));
                bets.push(if point.is_some() {
                    Bet::Come
                } else {
                    Bet::Pass
                });
            }
            11 => {
                bets.push(Bet::Ce);
                bets.push(if point.is_some() {
                    Bet::Come
                } else {
                    Bet::Pass
                });
            }
            4 | 6 | 8 | 10 => bets.push(Bet::Hard(n)),
            _ => {}
        }
    }
    bets
}

impl crate::shell::TerminalGame for App {
    fn tick(&mut self, elapsed: Duration) {
        if !self.quote_inspector.is_open() {
            App::tick(self, elapsed);
        }
    }
    fn render(&mut self, frame: &mut ratatui::Frame, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            if self.bet_menu.is_none()
                && self.odds_menu.is_none()
                && !self.table.wagers().is_empty()
            {
                let preview = self.preview_book();
                self.quote_inspector.render_books(
                    frame,
                    &preview,
                    self.seat.as_ref(),
                    self.book_refusal(),
                );
                return;
            }
            let preview = self.highlighted_quote();
            self.quote_inspector
                .render_seat(frame, &preview, self.seat.as_ref());
            return;
        }
        ui::render(frame, self);
        crate::presentation::process_wager_cues(
            &mut self.chip_cues,
            frame,
            elapsed,
            &self.chip_cue_areas,
            self.reduced_motion,
        );
        let area = frame.area();
        self.effects
            .process_effects(elapsed.into(), frame.buffer_mut(), area);
    }
    fn key(&mut self, key: KeyEvent) {
        App::key(self, key)
    }
    fn presentation_paused(&self) -> bool {
        self.quote_inspector.is_open()
    }
    fn mouse(&mut self, mouse: MouseEvent) {
        if self.quote_inspector.is_open() {
            return;
        }
        App::mouse(self, mouse)
    }
    fn resized(&mut self) {
        self.effects = EffectManager::default();
        self.chip_locations.clear();
        self.chip_flights.clear();
        self.settlement_motion = None;
        self.chip_cues.clear();
        self.chip_cue_areas.clear();
    }
    fn quitting(&self) -> bool {
        self.quitting
    }
}
