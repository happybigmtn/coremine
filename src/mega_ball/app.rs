#[path = "run_controls.rs"]
mod run_controls;
use super::{
    capture::CaptureFixture,
    economy,
    rules::{
        round_stake_limit_message, Card, Generator, Round, BUNDLES, MAX_CARDS, MAX_ROUND_STAKE,
        STAKES,
    },
};
use crate::{
    economy::{
        adapter::{
            NativeBalances, NativePlay, NativeReceipt, NativeRecovery, NativeRecoveryStage,
            PreviewError, Wallet,
        },
        quote::types::{GameId, Quote},
        run_draw::{NativeInputs, NativeRound},
        units::BookId,
    },
    navigation::{chip_menu_for_at, KeyboardMenu, MenuAction, MenuEntry},
    shell::TerminalGame,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, MouseEvent};
use ratatui::{layout::Rect, Frame};
use std::time::Duration;
use tachyonfx::{fx, Effect};
#[derive(Clone, Copy, Debug)]
pub enum Action {
    Buy(usize),
    Play,
    Undo,
    Clear,
    Repeat,
}
pub struct App {
    run_round: Option<crate::economy::run_session::RunRound>,
    pub(super) quote_inspector: crate::economy::quote_ui::Inspector,
    pub balance: i64,
    pub cards: Vec<Card>,
    pub chip: usize,
    pub selected: usize,
    pub round: Option<Round>,
    pub visible: usize,
    pub drawing: bool,
    pub pending_settlement: bool,
    pub gross: i64,
    pub net: i64,
    pub rounds: usize,
    pub message: String,
    pub reduced_motion: bool,
    pub bet_menu: Option<KeyboardMenu<Action>>,
    pub chips: Option<KeyboardMenu<usize>>,
    pub fixture: Option<CaptureFixture>,
    pub effect: Option<Effect>,
    pub effect_area: Rect,
    /// The status-line text of the last refusal, shown in red while it is the message.
    pub refusal: Option<String>,
    generator: Generator,
    wallet: Option<Wallet>,
    recovering: bool,
    pending_round: Option<usize>,
    receipt_balances: Option<NativeBalances>,
    /// The CHIPS the economy paid at the draw, hidden until the reveal projects the round.
    paid_now: i64,
    elapsed: Duration,
    purchases: Vec<usize>,
    last_count: usize,
    last_stake: usize,
    quit: bool,
    menu_requested: bool,
}
impl App {
    pub fn new(seed: u64, reduced_motion: bool) -> Self {
        Self {
            run_round: None,
            quote_inspector: crate::economy::quote_ui::Inspector::default(),
            balance: 100000,
            cards: vec![],
            chip: 4,
            selected: 0,
            round: None,
            visible: 0,
            drawing: false,
            pending_settlement: false,
            gross: 0,
            net: 0,
            rounds: 0,
            message: "Buy cards · Enter starts the draw".into(),
            reduced_motion,
            bet_menu: None,
            chips: None,
            fixture: None,
            effect: None,
            effect_area: Rect::default(),
            refusal: None,
            generator: Generator::new(seed),
            wallet: None,
            recovering: false,
            pending_round: None,
            receipt_balances: None,
            paid_now: 0,
            elapsed: Duration::ZERO,
            purchases: vec![],
            last_count: 0,
            last_stake: 4,
            quit: false,
            menu_requested: false,
        }
    }
    /// Seats this table at the casino's wallet: its balance becomes a view of the player's
    /// available CHIPS minus the cards bought for the next round, and Play commits through
    /// the economy.
    #[must_use]
    pub fn with_wallet(mut self, wallet: Wallet) -> Self {
        self.wallet = Some(wallet);
        self.recover_book();
        self.sync_balance();
        self
    }
    /// Refreshes the balance view from the wallet. While the balls are drawing the CHIPS
    /// paid at the draw stay hidden, so the view shows the wallet as it stood after
    /// acceptance.
    fn sync_balance(&mut self) {
        let Some(wallet) = &self.wallet else {
            return;
        };
        if wallet.economy().requires_reopen() {
            self.recovering = true;
            return;
        }
        let held = if self.run_round.is_some() {
            0
        } else if self.drawing {
            self.paid_now
        } else if self.recovering {
            0
        } else {
            self.cost()
        };
        self.balance = wallet.available().0 - held;
    }
    pub(super) fn balance_label(&self) -> String {
        if self.balance_unavailable() {
            "Balance unavailable · reopen required".into()
        } else {
            format!("Bal {}", crate::presentation::money(self.balance))
        }
    }
    pub(super) fn balance_unavailable(&self) -> bool {
        self.wallet
            .as_ref()
            .is_some_and(|wallet| wallet.economy().requires_reopen())
    }
    fn refuse(&mut self, text: String) {
        let text = crate::presentation::restate_amounts(&text);
        self.message.clone_from(&text);
        self.refusal = Some(text);
    }
    fn highlighted_quote(&self) -> Result<Quote, PreviewError> {
        match self
            .bet_menu
            .as_ref()
            .and_then(|menu| menu.selected())
            .map(|entry| entry.value)
        {
            Some(Action::Buy(count)) => self.preview_quote(count, STAKES[self.chip]),
            Some(Action::Play | Action::Undo | Action::Clear | Action::Repeat) => {
                self.preview_book()
            }
            None => self.preview_quote(1, STAKES[self.chip]),
        }
    }
    pub(super) fn quote_rows(&self) -> crate::economy::quote_ui::QuoteRows {
        crate::economy::quote_ui::QuoteRows::new(&self.highlighted_quote(), self.wallet.as_ref())
    }
    pub(super) fn candidate_refusal(&self) -> Option<String> {
        let entry = self.bet_menu.as_ref()?.selected()?;
        if !entry.enabled {
            return None;
        }
        let Action::Buy(count) = entry.value else {
            return None;
        };
        let request = economy::request(self.cards.len() + count, STAKES[self.chip]);
        crate::economy::quote_ui::candidate_refusal(
            self.wallet.as_ref(),
            Ok(request),
            &economy::bundle_rules(),
        )
    }
    /// The quote of a purchase of `cards` cards at `price` cents each, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or the purchase fails the table rules or cannot be priced.
    pub fn preview_quote(&self, cards: usize, price: i64) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = economy::request(cards, price);
        Ok(wallet.preview(&request, &economy::bundle_rules())?)
    }
    /// The quote of the cards bought for the next round, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, no card is bought, or the purchase cannot be priced.
    pub fn preview_book(&self) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = economy::request(self.cards.len(), STAKES[self.chip]);
        Ok(wallet.preview(&request, &economy::rules(&self.cards))?)
    }
    pub fn capture_replay(f: CaptureFixture, reduced: bool) -> Result<Self, String> {
        f.validate()?;
        let mut a = Self::new(0, reduced);
        a.balance = f.initial_balance_cents;
        a.chip = STAKES
            .iter()
            .position(|s| *s == f.round.stake_cents)
            .ok_or("Unsupported captured stake")?;
        a.fixture = Some(f);
        Ok(a)
    }
    pub fn cost(&self) -> i64 {
        self.cards.len() as i64 * STAKES[self.chip]
    }
    /// Returns the current public presentation stage's elapsed time.
    ///
    /// Renderers may interpolate geometry with this clock; number and multiplier
    /// disclosure remain controlled by `public_balls` and `public_mega`.
    pub fn stage_elapsed(&self) -> Duration {
        self.elapsed
    }
    pub fn public_balls(&self) -> Vec<u8> {
        if !self.cards.is_empty() && !self.drawing && !self.pending_settlement {
            return vec![];
        }
        self.round
            .as_ref()
            .map(|r| {
                r.balls
                    .iter()
                    .copied()
                    .chain(r.megas.iter().map(|m| m.number))
                    .take(self.visible)
                    .collect()
            })
            .unwrap_or_default()
    }
    /// The captured client offers a multiplier with a null ball, then supplies
    /// the number separately. Keep the existing number/settlement clock; this
    /// earlier disclosure is presentation state, never a qualified line.
    pub fn public_mega(&self, index: usize) -> (Option<u8>, Option<u16>) {
        if !self.cards.is_empty() && !self.drawing && !self.pending_settlement {
            return (None, None);
        }
        let Some(mega) = self.round.as_ref().and_then(|r| r.megas.get(index)) else {
            return (None, None);
        };
        if self.visible > 20 + index {
            (Some(mega.number), Some(mega.multiplier))
        } else if self.drawing
            && self.visible == 20 + index
            && self.elapsed >= Duration::from_millis(600)
        {
            (None, Some(mega.multiplier))
        } else {
            (None, None)
        }
    }
    /// Follow only already completed public lines; stable purchase order and
    /// grids never change, even when the source visually promotes its winners.
    pub fn next_completed_card(&mut self) {
        let cards = self.display_cards();
        if cards.is_empty() {
            return;
        }
        let balls = self.public_balls();
        if let Some(index) = (1..=cards.len())
            .map(|offset| (self.selected + offset) % cards.len())
            .find(|index| !cards[*index].lines(&balls).is_empty())
        {
            self.selected = index;
        }
    }
    pub fn display_cards(&self) -> &[Card] {
        if !self.cards.is_empty() {
            &self.cards
        } else {
            self.round
                .as_ref()
                .map(|r| r.cards.as_slice())
                .unwrap_or(&[])
        }
    }
    pub fn buy(&mut self, n: usize) {
        if self.drawing || self.pending_settlement || self.recovering {
            return;
        }
        self.sync_balance();
        if self.fixture.is_some() && self.rounds > 0 {
            self.message =
                "Recorded journey complete; switch to local demo for fresh rounds".into();
            return;
        }
        if self.cards.len() + n > MAX_CARDS || n == 0 || self.balance < n as i64 * STAKES[self.chip]
        {
            self.message = "Card limit or balance prevents purchase".into();
            return;
        }
        if (self.cards.len() + n) as i64 * STAKES[self.chip] > MAX_ROUND_STAKE {
            self.message = crate::presentation::restate_amounts(&round_stake_limit_message());
            return;
        }
        if let Some(f) = &self.fixture {
            if self.cards.len() + n > f.round.cards.len() {
                self.message = "Replay requires exactly the recorded card bundle".into();
                return;
            }
            self.cards
                .extend_from_slice(&f.round.cards[self.cards.len()..self.cards.len() + n]);
        } else {
            self.cards.extend((0..n).map(|_| self.generator.card()));
        }
        self.balance -= n as i64 * STAKES[self.chip];
        self.purchases.push(n);
        self.message = format!(
            "Bought {n} cards · each {}",
            crate::presentation::money(STAKES[self.chip])
        );
    }
    pub fn select_stake(&mut self, index: usize) {
        if self.drawing || self.pending_settlement || self.recovering || index >= STAKES.len() {
            return;
        }
        self.sync_balance();
        if self
            .fixture
            .as_ref()
            .is_some_and(|f| STAKES[index] != f.round.stake_cents)
        {
            self.message = "Replay keeps the recorded per-card stake".into();
            return;
        }
        if self.cards.len() as i64 * STAKES[index] > MAX_ROUND_STAKE {
            self.message = crate::presentation::restate_amounts(&round_stake_limit_message());
            return;
        }
        let difference = self.cards.len() as i64 * (STAKES[index] - STAKES[self.chip]);
        if difference > self.balance {
            self.message = "Insufficient balance to change all purchased cards".into();
            return;
        }
        self.balance -= difference;
        self.chip = index;
    }
    pub fn undo(&mut self) {
        if self.drawing || self.pending_settlement || self.recovering {
            return;
        }
        if let Some(n) = self.purchases.pop() {
            self.cards.truncate(self.cards.len() - n);
            self.balance += n as i64 * STAKES[self.chip];
            self.selected = self.selected.min(self.cards.len().saturating_sub(1));
        }
    }
    pub fn clear(&mut self) {
        if self.drawing || self.pending_settlement || self.recovering {
            return;
        }
        self.balance += self.cost();
        self.cards.clear();
        self.purchases.clear();
        self.selected = 0;
    }
    /// Play: commits the purchase, draws the balls and settles the round in this call; the
    /// ball-by-ball reveal only projects. During the draw it skips to the reveal.
    pub fn start(&mut self) {
        if self.recovering {
            self.recover_book();
            return;
        }
        if self.drawing {
            self.visible = 20 + self.round.as_ref().map_or(0, |r| r.megas.len());
            self.effect = None;
            self.settle();
            return;
        }
        self.sync_balance();
        if self.pending_settlement || self.cards.is_empty() {
            return;
        }
        if self
            .fixture
            .as_ref()
            .is_some_and(|f| self.cards != f.round.cards)
        {
            self.message = "Replay needs all captured cards before Play".into();
            return;
        }
        let Some((round, paid_now)) = self.draw() else {
            return;
        };
        self.begin_reveal(round, paid_now);
    }
    fn begin_reveal(&mut self, round: Round, paid_now: i64) {
        self.last_count = self.cards.len();
        self.last_stake = self.chip;
        let megas = round.megas.len();
        self.round = Some(round);
        self.paid_now = paid_now;
        self.visible = 0;
        self.drawing = true;
        self.elapsed = Duration::ZERO;
        self.message = "Machine spins · numbered balls arrive first".into();
        if self.reduced_motion {
            self.visible = 20 + megas;
            self.settle();
        }
    }
    /// Draws the round. At a wallet the purchase is validated, quoted, accepted, drawn,
    /// settled and finalized here; a refusal keeps every card bought and reserved.
    fn draw(&mut self) -> Option<(Round, i64)> {
        if let Some(f) = &self.fixture {
            return Some((f.round.clone(), 0));
        }
        let price = STAKES[self.chip];
        let Some(wallet) = self.wallet.clone() else {
            return Some((self.generator.round(self.cards.clone(), price), 0));
        };
        let request = economy::request(self.cards.len(), price);
        let played = crate::economy::adapter::run_control::play(
            &wallet,
            self.run_round.take(),
            request,
            NativeInputs::MegaCards(self.cards.clone()),
        );
        match played {
            Ok(NativePlay::Settled(receipt)) => self.native_outcome(receipt),
            Ok(NativePlay::Refused(reason)) => {
                self.refuse(economy::refusal_text(reason, self.cards.len(), price));
                None
            }
            Err(error) => {
                self.recovering = match wallet.native_recovery(GameId::MegaBall) {
                    Ok(
                        NativeRecovery::None
                        | NativeRecovery::Recoverable {
                            stage: NativeRecoveryStage::Finalized,
                            ..
                        },
                    ) => false,
                    Ok(
                        NativeRecovery::Recoverable {
                            stage: NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled,
                            ..
                        }
                        | NativeRecovery::OpaqueUnresolved { .. },
                    )
                    | Err(_) => true,
                };
                let next = if self.recovering {
                    self.round = None;
                    self.visible = 0;
                    "recovery required · Space retries; reopen after journal errors"
                } else {
                    "cards stay bought"
                };
                self.refuse(format!("Economy error: {error} · {next}"));
                None
            }
        }
    }
    fn native_outcome(&mut self, receipt: NativeReceipt) -> Option<(Round, i64)> {
        let round = match receipt.outcome {
            NativeRound::Mega(round) => round,
            NativeRound::American(_) | NativeRound::Xxxtreme(_) | NativeRound::Dream(_) => {
                self.recovering = true;
                self.refuse("Recovery returned another game's outcome · reopen the journal".into());
                return None;
            }
        };
        let (Some(chip), Ok(ordinal)) = (
            STAKES.iter().position(|price| *price == round.stake_cents),
            usize::try_from(receipt.round),
        ) else {
            self.recovering = true;
            self.refuse("Recovery receipt has an unsupported price or round ordinal".into());
            return None;
        };
        self.cards.clone_from(&round.cards);
        if let Some(wallet) = &self.wallet {
            match wallet.native_receipt_balances(receipt.book) {
                Ok(balances) => self.receipt_balances = Some(balances),
                Err(error) => {
                    self.recovering = true;
                    self.refuse(format!(
                        "Book {} receipt unavailable: {error}",
                        receipt.book.0
                    ));
                    return None;
                }
            }
        }
        self.chip = chip;
        self.pending_round = Some(ordinal);
        self.recovering = false;
        self.refusal = None;
        Some((round, receipt.payout.paid_now.0))
    }
    fn recover_book(&mut self) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        let recovery = match wallet.native_recovery(GameId::MegaBall) {
            Ok(recovery) => recovery,
            Err(error) => {
                self.recovering = true;
                self.refuse(format!(
                    "Recovery unavailable: {error} · reopen the durable journal"
                ));
                return;
            }
        };
        match recovery {
            NativeRecovery::None => self.recovering = false,
            NativeRecovery::OpaqueUnresolved { book } => {
                self.recovering = true;
                self.refuse(format!(
                    "Book {} has unresolved legacy chance · accepted right stays locked",
                    book.0
                ));
            }
            NativeRecovery::Recoverable { book, stage, .. } => {
                self.restore_native_book(&wallet, book, stage);
            }
        }
    }
    fn restore_native_book(&mut self, wallet: &Wallet, book: BookId, stage: NativeRecoveryStage) {
        self.recovering = true;
        let restored = match stage {
            NativeRecoveryStage::Finalized => wallet.finalized_native_receipt(book),
            NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled => {
                wallet.resume_draw(book)
            }
        };
        let receipt = match restored {
            Ok(receipt) => receipt,
            Err(error) => {
                self.refuse(format!(
                    "Book {} recovery failed: {error} · Space retries",
                    book.0
                ));
                return;
            }
        };
        if let Some((round, paid_now)) = self.native_outcome(receipt) {
            self.begin_reveal(round, paid_now);
            if stage == NativeRecoveryStage::Finalized && self.drawing {
                self.visible = 20 + self.round.as_ref().map_or(0, |r| r.megas.len());
                self.settle();
            }
        }
    }
    fn settle(&mut self) {
        let r = self.round.as_ref().unwrap();
        self.gross = match r.gross() {
            Ok(gross) => gross,
            Err(reason) => {
                self.pending_settlement = true;
                self.drawing = false;
                self.message =
                    format!("Settlement pending: {reason}. Stake remains reserved; leave via F1.");
                return;
            }
        };
        self.net = self.gross - r.cards.len() as i64 * r.stake_cents;
        self.balance += self.gross;
        self.rounds = self.pending_round.take().unwrap_or(self.rounds + 1);
        self.cards.clear();
        self.purchases.clear();
        self.drawing = false;
        self.bet_menu = None;
        self.message = self.receipt_balances.map_or_else(
            || {
                format!(
                    "Settled · returned {} · net {} · controls restored",
                    crate::presentation::money(self.gross),
                    crate::presentation::money(self.net)
                )
            },
            |balances| {
                format!(
                    "Settled · Balance {} → {} · returned {} · net {} · controls restored",
                    crate::presentation::money(balances.before_credit.0),
                    crate::presentation::money(balances.after_credit.0),
                    crate::presentation::money(self.gross),
                    crate::presentation::money(self.net)
                )
            },
        );
        self.sync_balance();
    }
    pub fn repeat(&mut self) {
        if !self.drawing && !self.recovering && self.cards.is_empty() && self.last_count > 0 {
            self.select_stake(self.last_stake);
            self.buy(self.last_count);
        }
    }
    fn open_bets(&mut self) {
        let mut entries = Vec::new();
        for (n, m) in BUNDLES.into_iter().zip(["o", "t", "f", "h"]) {
            let mut e = MenuEntry::new(
                Action::Buy(n),
                format!(
                    "Buy {n} cards · {}",
                    crate::presentation::money(n as i64 * STAKES[self.chip])
                ),
                m,
            );
            if self.drawing
                || self.pending_settlement
                || self
                    .fixture
                    .as_ref()
                    .is_some_and(|f| self.rounds > 0 || self.cards.len() + n > f.round.cards.len())
                || self.cards.len() + n > MAX_CARDS
                || self.balance < n as i64 * STAKES[self.chip]
            {
                e = e.disabled("Drawing, replay/card limit, or insufficient balance");
            } else if (self.cards.len() + n) as i64 * STAKES[self.chip] > MAX_ROUND_STAKE {
                e = e.disabled("Round stake limit · shared 500k CMLOC cap");
            }
            entries.push(e);
        }
        for (a, l, m, ok) in [
            (Action::Play, "Play", "p", !self.cards.is_empty()),
            (
                Action::Undo,
                "Undo last bundle",
                "u",
                !self.cards.is_empty(),
            ),
            (Action::Clear, "Clear cards", "x", !self.cards.is_empty()),
            (
                Action::Repeat,
                "Repeat last purchase",
                "r",
                self.cards.is_empty() && self.last_count > 0,
            ),
        ] {
            let ok =
                ok && !(matches!(a, Action::Repeat) && self.fixture.is_some() && self.rounds > 0);
            let e = MenuEntry::new(a, l, m);
            entries.push(if ok && !self.drawing && !self.pending_settlement {
                e
            } else {
                e.disabled("Unavailable in this state")
            });
        }
        self.bet_menu = Some(KeyboardMenu::new(entries));
    }
    fn open_chips(&mut self) {
        let entries = chip_menu_for_at(&STAKES, self.chip)
            .entries()
            .iter()
            .cloned()
            .map(|e| {
                if self
                    .fixture
                    .as_ref()
                    .is_some_and(|f| STAKES[e.value] != f.round.stake_cents)
                {
                    e.disabled("Recorded stake fixed in replay")
                } else if self.cards.len() as i64 * STAKES[e.value] > MAX_ROUND_STAKE {
                    e.disabled("Round stake limit · shared 500k CMLOC cap")
                } else if self.cards.len() as i64 * (STAKES[e.value] - STAKES[self.chip])
                    > self.balance
                {
                    e.disabled("Insufficient balance to reprice book")
                } else {
                    e
                }
            })
            .collect();
        self.chips = Some(KeyboardMenu::new(entries).with_selected_index(self.chip));
    }
    fn act(&mut self, a: Action) {
        match a {
            Action::Buy(n) => self.buy(n),
            Action::Play => self.start(),
            Action::Undo => self.undo(),
            Action::Clear => self.clear(),
            Action::Repeat => self.repeat(),
        }
    }
}
impl TerminalGame for App {
    fn tick(&mut self, d: Duration) {
        if self.quote_inspector.is_open() {
            return;
        }
        if self.drawing {
            self.advance(d);
        }
        self.sync_balance();
    }
    fn render(&mut self, f: &mut Frame, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            let preview = self.highlighted_quote();
            self.quote_inspector.render_table(
                f,
                &preview,
                self.wallet.as_ref(),
                &economy::bundle_rules(),
            );
            return;
        }
        self.sync_balance();
        super::ui::render(f, self);
        if let Some(effect) = &mut self.effect {
            effect.process(elapsed.into(), f.buffer_mut(), self.effect_area);
            if effect.done() {
                self.effect = None;
            }
        }
    }
    fn key(&mut self, k: KeyEvent) {
        self.sync_balance();
        if self.quote_inspector.handle(k) {
            return;
        }
        if self.recovering {
            if k.kind != KeyEventKind::Press {
                return;
            }
            match k.code {
                KeyCode::Enter | KeyCode::Char(' ') => self.start(),
                KeyCode::Char('q') => self.quit = true,
                KeyCode::Esc => self.menu_requested = true,
                _ => {}
            }
            self.sync_balance();
            return;
        }
        self.route_key(k);
        self.sync_balance();
    }
    fn presentation_paused(&self) -> bool {
        self.quote_inspector.is_open()
    }
    fn mouse(&mut self, _: MouseEvent) {}
    fn resized(&mut self) {
        self.effect = None;
    }
    fn quitting(&self) -> bool {
        self.quit
    }
    fn menu_requested(&self) -> bool {
        self.menu_requested
    }
    fn take_menu_request(&mut self) -> bool {
        std::mem::take(&mut self.menu_requested)
    }
}
impl App {
    /// Reveals the balls the elapsed time has reached, then projects the settled round.
    fn advance(&mut self, d: Duration) {
        self.elapsed += d;
        let total = 20 + self.round.as_ref().unwrap().megas.len();
        loop {
            if self.visible >= total {
                if self.elapsed >= Duration::from_millis(600) {
                    self.settle();
                }
                break;
            }
            let interval = if self.visible >= 20 {
                Duration::from_millis(1250)
            } else {
                Duration::from_millis(500)
            };
            if self.elapsed >= interval {
                self.elapsed -= interval;
                self.visible += 1;
                self.message = if self.visible > 20 {
                    "MEGA BALL · number and multiplier revealed".into()
                } else {
                    format!("Ball {}/20 · marked cells form public lines", self.visible)
                };
                if !self.reduced_motion {
                    self.effect = Some(fx::fade_from_fg(crate::presentation::GOLD, 240));
                }
            } else {
                break;
            }
        }
    }
    fn handle_bet_menu(&mut self, k: KeyEvent) -> bool {
        if k.code == KeyCode::Enter {
            if let Some(reason) = self.candidate_refusal() {
                self.refuse(reason);
                return true;
            }
        }
        let Some(menu) = &mut self.bet_menu else {
            return false;
        };
        match menu.handle(k) {
            MenuAction::Select(a) => {
                self.bet_menu = None;
                self.act(a)
            }
            MenuAction::Cancel => self.bet_menu = None,
            _ => {}
        }
        true
    }
    fn route_key(&mut self, k: KeyEvent) {
        let k = if self.chips.is_none() && self.bet_menu.is_none() {
            crate::navigation::normalize_navigation_key(k)
        } else {
            k
        };
        if k.kind == KeyEventKind::Release
            || (k.kind == KeyEventKind::Repeat
                && !((self.chips.is_some() || self.bet_menu.is_some())
                    && k.modifiers.is_empty()
                    && matches!(k.code, KeyCode::Char('h' | 'j' | 'k' | 'l')))
                && !matches!(
                    k.code,
                    KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down
                ))
        {
            return;
        }
        if let Some(menu) = &mut self.chips {
            match menu.handle(k) {
                MenuAction::Select(i) => {
                    self.chips = None;
                    self.select_stake(i)
                }
                MenuAction::Cancel => self.chips = None,
                _ => {}
            }
            return;
        }
        if self.handle_bet_menu(k) {
            return;
        }
        match k.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc => self.menu_requested = true,
            KeyCode::Char('b') => self.open_bets(),
            KeyCode::Char('i') if !self.drawing && !self.pending_settlement => self.open_chips(),
            KeyCode::Char(c) if ('1'..='7').contains(&c) => {
                self.select_stake(c as usize - '1' as usize)
            }
            KeyCode::Char('+') => self.select_stake((self.chip + 1).min(STAKES.len() - 1)),
            KeyCode::Char('-') => self.select_stake(self.chip.saturating_sub(1)),
            KeyCode::Enter | KeyCode::Char(' ') => self.start(),
            KeyCode::Char('u') => self.undo(),
            KeyCode::Char('x') => self.clear(),
            KeyCode::Char('r') => self.repeat(),
            KeyCode::Right | KeyCode::Down => {
                self.selected =
                    (self.selected + 1).min(self.display_cards().len().saturating_sub(1))
            }
            KeyCode::Left | KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Char('n') => self.next_completed_card(),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = self.display_cards().len().saturating_sub(1),
            KeyCode::Char('m') => {
                self.reduced_motion = !self.reduced_motion;
                if self.reduced_motion && self.drawing {
                    self.start();
                }
            }
            _ => {}
        }
    }
}
