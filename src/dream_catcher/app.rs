#[path = "run_controls.rs"]
mod run_controls;
use super::{
    capture::CaptureFixture,
    economy,
    rules::{Bet, Round, Sector, Table, CHIPS},
    ui,
};
use crate::{
    economy::{
        adapter::{
            refusal_text, NativePlay, NativeReceipt, NativeRecovery, NativeRecoveryStage,
            PreviewError, Wallet,
        },
        quote::types::{GameId, Quote, QuoteRequest},
        run_draw::{NativeInputs, NativeRound},
        units::BookId,
    },
    navigation::{chip_menu_for_at, KeyboardMenu, MenuAction, MenuEntry},
    presentation::{money, GOLD},
    results::{CompletedMeta, CreditBalances, ResultKind, ResultRow, ResultView},
    shell::TerminalGame,
};
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{layout::Rect, Frame};
use std::time::Duration;
use tachyonfx::{fx, EffectManager, Interpolation};
struct Spin {
    round: Round,
    index: usize,
    elapsed: Duration,
    settled: bool,
    continuation: Option<Continuation>,
    /// The CHIPS the economy paid at the draw, hidden until the table projects the round.
    paid_now: i64,
}
#[derive(Clone, Copy)]
enum Continuation {
    Automatic,
    Manual,
}
pub struct App {
    run_round: Option<crate::economy::run_session::RunRound>,
    pub(super) quote_inspector: crate::economy::quote_ui::Inspector,
    pub table: Table,
    pub selected: Bet,
    pub chip: usize,
    pub bet_menu: Option<KeyboardMenu<Bet>>,
    pub chip_menu: Option<KeyboardMenu<usize>>,
    pub help: bool,
    pub message: String,
    pub reduced_motion: bool,
    pub quitting: bool,
    pub menu_requested: bool,
    pub hits: Vec<(Rect, Bet)>,
    pub effects: EffectManager<(&'static str, usize)>,
    pub wheel_area: Rect,
    pub replay: Option<CaptureFixture>,
    /// The status-line text of the last refusal, shown in red while it is the message.
    pub refusal: Option<String>,
    pub completed: Option<CompletedMeta>,
    pub results: ResultView,
    pending_round: Option<u64>,
    pending_balances: Option<CreditBalances>,
    completed_balances: Option<CreditBalances>,
    spin: Option<Spin>,
    wallet: Option<Wallet>,
    /// An accepted or uncertain right blocks fresh books until durable recovery succeeds.
    recovering: bool,
    replay_used: bool,
    last_reveal: Option<(usize, Sector)>,
    payout_shown: bool,
}
impl App {
    pub fn new(seed: u64, reduced_motion: bool) -> Self {
        Self {
            run_round: None,
            quote_inspector: crate::economy::quote_ui::Inspector::default(),
            table: Table::new(seed),
            selected: Bet::One,
            chip: 0,
            bet_menu: None,
            chip_menu: None,
            help: false,
            message: "b →1→Enter places; a bets on all; Space spins".into(),
            reduced_motion,
            quitting: false,
            menu_requested: false,
            hits: vec![],
            effects: EffectManager::default(),
            wheel_area: Rect::default(),
            replay: None,
            refusal: None,
            completed: None,
            results: ResultView::default(),
            pending_round: None,
            pending_balances: None,
            completed_balances: None,
            spin: None,
            wallet: None,
            recovering: false,
            replay_used: false,
            last_reveal: None,
            payout_shown: false,
        }
    }
    /// Seats this table at the casino's wallet: its balance becomes a view of the player's
    /// available CHIPS minus this table's reservations, and Space commits through the economy.
    #[must_use]
    pub fn with_wallet(mut self, wallet: Wallet) -> Self {
        self.wallet = Some(wallet);
        self.recover_book();
        self.sync_balance();
        self
    }
    /// Refreshes the balance view from the wallet. While a drawn chain is unrevealed the
    /// CHIPS paid at the draw stay hidden, so the view shows the wallet as it stood after
    /// acceptance; continuation spins never change it.
    fn sync_balance(&mut self) {
        let Some(wallet) = &self.wallet else {
            return;
        };
        let held = if self.run_round.is_some() {
            0
        } else {
            self.presentation_hold()
        };
        self.table.balance = wallet.available().0 - held;
    }
    fn presentation_hold(&self) -> i64 {
        match &self.spin {
            Some(spin) if !spin.settled => spin.paid_now,
            None if self.recovering => 0,
            Some(_) | None => self.table.active(),
        }
    }
    fn refuse(&mut self, text: String) {
        let text = crate::presentation::restate_amounts(&text);
        self.message.clone_from(&text);
        self.refusal = Some(text);
    }
    fn highlighted_quote(&self) -> Result<Quote, PreviewError> {
        let bet = self
            .bet_menu
            .as_ref()
            .and_then(|menu| menu.selected())
            .map_or(self.selected, |entry| entry.value);
        let projected = self
            .table
            .preview_place(bet, CHIPS[self.chip])
            .map_err(|reason| {
                PreviewError::Quote(crate::economy::quote::QuoteError::InvalidBook(
                    crate::economy::quote::validate::InvalidBook::Rule(reason),
                ))
            })?;
        let increment = projected.get(&bet).copied().unwrap_or(0)
            - self.table.stakes.get(&bet).copied().unwrap_or(0);
        self.preview_quote(bet, increment)
    }
    pub(super) fn placement_label(&self) -> String {
        self.highlighted_quote().map_or_else(
            |_| format!("chip {}", money(CHIPS[self.chip])),
            |quote| {
                format!(
                    "adds {} · chip {}",
                    money(quote.terms.stake.0),
                    money(CHIPS[self.chip])
                )
            },
        )
    }
    pub(super) fn quote_rows(&self) -> crate::economy::quote_ui::QuoteRows {
        crate::economy::quote_ui::QuoteRows::new(&self.highlighted_quote(), self.wallet.as_ref())
    }
    pub(super) fn candidate_refusal(&self) -> Option<String> {
        let entry = self.bet_menu.as_ref()?.selected()?;
        if !entry.enabled {
            return None;
        }
        let projected = self.table.preview_place(entry.value, CHIPS[self.chip]);
        crate::economy::quote_ui::candidate_refusal(
            self.wallet.as_ref(),
            projected.map(|book| economy::request(&book)),
            &economy::rules(),
        )
    }
    /// The quote of one number at `chip` cents, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or the wager fails the table rules or cannot be priced.
    pub fn preview_quote(&self, bet: Bet, chip: i64) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = economy::request(&[(bet, chip)].into_iter().collect());
        Ok(wallet.preview(&request, &economy::rules())?)
    }
    /// The quote of the whole book on the table, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, the book is empty, or it cannot be priced.
    pub fn preview_book(&self) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = economy::request(&self.table.stakes);
        Ok(wallet.preview(&request, &economy::rules())?)
    }
    pub fn capture_replay(f: CaptureFixture, reduced: bool) -> Result<Self, String> {
        f.validate()?;
        let mut a = Self::new(0, reduced);
        a.table.balance = f.initial_balance_cents;
        a.selected = f.bets[0].bet;
        a.chip = CHIPS
            .iter()
            .position(|c| *c == f.bets[0].stake_cents)
            .ok_or("Captured chip unavailable")?;
        a.replay = Some(f);
        a.message = "CAPTURE REPLAY · place original book, Space".into();
        Ok(a)
    }
    pub fn busy(&self) -> bool {
        self.spin.is_some() || self.recovering
    }
    pub(super) fn balance_label(&self) -> String {
        if self
            .wallet
            .as_ref()
            .is_some_and(|wallet| wallet.economy().requires_reopen())
        {
            "Balance unavailable · reopen required".into()
        } else {
            format!("Balance {}", money(self.table.balance))
        }
    }
    pub fn elapsed_ms(&self) -> u128 {
        self.spin.as_ref().map_or(0, |s| s.elapsed.as_millis())
    }
    pub fn public_spins(&self) -> Vec<Sector> {
        match &self.spin {
            Some(s) => {
                s.round.spins[..s.index + usize::from(s.elapsed.as_millis() >= 2300)].to_vec()
            }
            None if self.table.active() == 0 && !self.table.results.is_empty() => self
                .table
                .history
                .last()
                .map_or(vec![], |r| r.spins.clone()),
            None => vec![],
        }
    }
    pub fn public_multiplier(&self) -> u64 {
        self.public_spins().iter().fold(1_u64, |a, s| match s {
            Sector::Multiplier(n) => a.saturating_mul(u64::from(*n)),
            _ => a,
        })
    }
    pub fn public_sector(&self) -> Option<Sector> {
        self.public_spins().last().copied()
    }
    /// Display only multipliers whose wheel stop is already public. The cap
    /// follows this pack's explicitly provisional profit-cap interpretation.
    pub fn public_profit_odds(&self, bet: Bet) -> u64 {
        if matches!(self.public_sector(), Some(Sector::Number(_))) {
            return u64::from(bet.number());
        }
        u64::from(bet.number())
            .saturating_mul(self.public_multiplier())
            .min(20000)
    }
    pub fn status(&self) -> &'static str {
        if self.recovering {
            return "RECOVERY REQUIRED";
        }
        match &self.spin {
            None => "BETTING READY",
            Some(s) if s.index > 0 && s.elapsed.as_millis() < 2300 => match s.continuation {
                Some(Continuation::Automatic) => "CONTINUATION · AUTO · NO NEW DEBIT",
                Some(Continuation::Manual) => "CONTINUATION · MANUAL · NO NEW DEBIT",
                None => "CONTINUATION · ORIGINAL BOOK HELD",
            },
            Some(s) if s.elapsed.as_millis() < 600 => "WAGERS LOCKED",
            Some(s) if s.elapsed.as_millis() < 2300 => "WHEEL IN MOTION",
            Some(s) if matches!(s.round.spins[s.index], Sector::Multiplier(_)) => {
                "MULTIPLIER · STAKES RETAINED"
            }
            Some(s) if !s.settled => "NUMBER REVEALED",
            Some(_) => "SETTLED · RESTORING CONTROLS",
        }
    }
    pub fn continuation_seconds(&self) -> Option<u128> {
        let s = self.spin.as_ref()?;
        if s.elapsed.as_millis() < 2300 || !matches!(s.round.spins[s.index], Sector::Multiplier(_))
        {
            return None;
        }
        let deadline = if s.index == 0 { 7300 } else { 3400 };
        Some((deadline - s.elapsed.as_millis().min(deadline)).div_ceil(1000))
    }
    fn report(&mut self, r: Result<(), String>, ok: &str) {
        self.message = match r {
            Ok(()) => ok.into(),
            Err(e) => e,
        };
    }
    fn pulse(&mut self, bet: Bet) {
        if self.reduced_motion {
            return;
        }
        if let Some((area, _)) = self.hits.iter().find(|(_, b)| *b == bet) {
            self.effects.add_unique_effect(
                ("chip", bet.number() as usize),
                fx::fade_from_fg(GOLD, (300, Interpolation::SineOut)).with_area(*area),
            );
        }
    }
    pub fn place(&mut self, b: Bet) {
        if self.busy() {
            return;
        }
        self.sync_balance();
        self.selected = b;
        let before = self.table.active();
        let r = self.table.place(b, CHIPS[self.chip]);
        if r.is_ok() {
            self.pulse(b);
            self.message = format!(
                "Number {} · placed {} · stake {}",
                b.label(),
                money(self.table.active() - before),
                money(self.table.stakes[&b])
            );
        } else {
            self.report(r, "");
        }
    }
    /// Space: commits the book, draws its whole spin chain and settles it in this call; the
    /// continuation spins and the reveal only project.
    pub fn start_spin(&mut self) {
        if self.recovering {
            self.recover_book();
            return;
        }
        if self.busy() {
            self.quick_or_continue();
            return;
        }
        self.sync_balance();
        if self.table.active() == 0 {
            let r = self.table.rebet();
            self.report(r, "Previous wagers restored · Space spins");
            return;
        }
        self.pending_round = None;
        self.pending_balances = None;
        let drawn = if self.replay.is_some() {
            self.replay_round().map(|round| (round, 0))
        } else {
            self.draw_round()
        };
        let Some((round, paid_now)) = drawn else {
            return;
        };
        self.begin_reveal(round, paid_now);
    }
    fn begin_reveal(&mut self, round: Round, paid_now: i64) {
        if let Err(e) = self.table.commit() {
            self.message = e;
            return;
        }
        self.replay_used = self.replay.is_some();
        self.spin = Some(Spin {
            round,
            index: 0,
            elapsed: Duration::ZERO,
            settled: false,
            continuation: None,
            paid_now,
        });
        self.last_reveal = None;
        self.payout_shown = false;
        self.effects = EffectManager::default();
        self.message = "Book committed · no wagers change until numbered settlement".into();
        self.sync_balance();
        if self.reduced_motion {
            self.finish();
        }
    }
    /// The captured round, once, when the book and wallet match the capture; draws no
    /// chance and emits nothing.
    fn replay_round(&mut self) -> Option<Round> {
        let f = self.replay.as_ref()?;
        if self.replay_used {
            self.message = "Capture replay complete".into();
            return None;
        }
        if f.bets.len() != self.table.stakes.len()
            || f.bets
                .iter()
                .any(|b| self.table.stakes.get(&b.bet) != Some(&b.stake_cents))
        {
            self.message = "Replay requires original wager book".into();
            return None;
        }
        if self.table.balance != f.after_place_balance_cents {
            self.message = "Replay requires original post-debit balance".into();
            return None;
        }
        Some(f.round.clone())
    }
    /// Draws the chain up to its terminal number. At a wallet the book is validated, quoted,
    /// accepted, drawn, settled and finalized here once for the whole chain; a
    /// refusal leaves every chip on the table as a reservation.
    fn draw_round(&mut self) -> Option<(Round, i64)> {
        let Some(wallet) = self.wallet.clone() else {
            return Some((self.table.demonstration_round(), 0));
        };
        let request = economy::request(&self.table.stakes);
        match crate::economy::adapter::run_control::play(
            &wallet,
            self.run_round.take(),
            request,
            NativeInputs::FreshIndependent,
        ) {
            Ok(NativePlay::Settled(receipt)) => self.native_outcome(receipt),
            Ok(NativePlay::Refused(reason)) => {
                self.refuse(refusal_text(reason));
                None
            }
            Err(error) => {
                self.recovering = match wallet.native_recovery(GameId::DreamCatcher) {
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
                    "recovery required · Space retries; reopen after journal errors"
                } else {
                    "chips stay on the table"
                };
                self.refuse(format!("Economy error: {error} · {next}"));
                None
            }
        }
    }
    fn native_outcome(&mut self, receipt: NativeReceipt) -> Option<(Round, i64)> {
        let round = match receipt.outcome {
            NativeRound::Dream(round) => round,
            NativeRound::American(_) | NativeRound::Xxxtreme(_) | NativeRound::Mega(_) => {
                self.recovering = true;
                self.refuse("Recovery returned another game's outcome · reopen the journal".into());
                return None;
            }
        };
        if let Some(wallet) = &self.wallet {
            match wallet.native_receipt_balances(receipt.book) {
                Ok(balances) => {
                    self.pending_balances = Some(CreditBalances {
                        before_credit: balances.before_credit.0,
                        after_credit: balances.after_credit.0,
                    });
                }
                Err(error) => {
                    self.recovering = true;
                    self.refuse(format!(
                        "Book {} receipt unavailable: {error} · reopen the journal",
                        receipt.book.0
                    ));
                    return None;
                }
            }
        }
        self.pending_round = Some(receipt.round);
        self.recovering = false;
        self.refusal = None;
        Some((round, receipt.payout.paid_now.0))
    }
    fn recover_book(&mut self) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        let recovery = match wallet.native_recovery(GameId::DreamCatcher) {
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
            NativeRecovery::Recoverable {
                book,
                request,
                stage,
            } => {
                self.restore_native_book(&wallet, book, &request, stage);
            }
        }
    }
    fn restore_native_book(
        &mut self,
        wallet: &Wallet,
        book: BookId,
        request: &QuoteRequest,
        stage: NativeRecoveryStage,
    ) {
        self.recovering = true;
        let mut stakes = std::collections::BTreeMap::<Bet, i64>::new();
        for leg in &request.legs {
            let Some(bet) = Bet::ALL
                .iter()
                .find(|bet| economy::family(**bet) == leg.family)
            else {
                self.refuse("Recovery wager unavailable · accepted right stays locked".into());
                return;
            };
            let total = stakes.entry(*bet).or_default();
            let Some(sum) = total.checked_add(leg.stake.0) else {
                self.refuse("Recovery stake overflow · accepted right stays locked".into());
                return;
            };
            *total = sum;
        }
        self.table.stakes = stakes;
        let receipt = match stage {
            NativeRecoveryStage::Finalized => wallet.finalized_native_receipt(book),
            NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled => {
                wallet.resume_draw(book)
            }
        };
        let receipt = match receipt {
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
            if stage == NativeRecoveryStage::Finalized {
                self.finish();
            }
        }
    }
    pub fn quick_or_continue(&mut self) {
        let Some(s) = &mut self.spin else {
            return;
        };
        if s.elapsed.as_millis() >= 2300 && matches!(s.round.spins[s.index], Sector::Multiplier(_))
        {
            s.index += 1;
            s.elapsed = Duration::ZERO;
            s.continuation = Some(Continuation::Manual);
            self.last_reveal = None;
            self.message = "Manual next spin · same paid book · no new debit".into();
        } else if s.elapsed.as_millis() < 2300 {
            s.elapsed = Duration::from_millis(2300);
        } else {
            self.finish();
        }
    }
    pub fn finish(&mut self) {
        if let Some(s) = self.spin.take() {
            if !s.settled {
                if let Err(e) = self.project_settlement(s.round) {
                    self.message = e;
                    return;
                }
            }
            self.message = format!(
                "RESULT {} · returned {} · net {} · BETTING READY",
                self.table
                    .history
                    .last()
                    .and_then(|r| r.winner())
                    .unwrap()
                    .label(),
                money(self.table.results.iter().map(|r| r.gross).sum()),
                money(self.table.results.iter().map(|r| r.net).sum())
            );
            if !self.reduced_motion {
                self.effects.add_unique_effect(
                    ("result", 0),
                    fx::fade_from_fg(GOLD, (650, Interpolation::SineOut))
                        .with_area(self.wheel_area),
                );
            }
            self.sync_balance();
        }
    }
    fn project_settlement(&mut self, round: Round) -> Result<(), String> {
        let number = match self.pending_round.take() {
            Some(number) => number,
            None => self
                .completed
                .map_or(Some(1), |meta| meta.round.checked_add(1))
                .ok_or("Completed round number overflow")?,
        };
        self.table.settle(round)?;
        self.completed_balances = self.pending_balances.take();
        let balance = self
            .completed_balances
            .map_or(self.table.balance, |balances| balances.after_credit);
        self.completed = Some(CompletedMeta::next(self.completed, number, balance));
        Ok(())
    }
    fn result_rows(&self) -> Vec<ResultRow> {
        self.table
            .results
            .iter()
            .map(|row| ResultRow {
                label: row.bet.label(),
                stake: row.stake,
                fee: 0,
                gross: row.gross,
                net: row.net,
                kind: if row.gross > 0 {
                    ResultKind::Win
                } else {
                    ResultKind::Loss
                },
                matched_multiplier: None,
            })
            .collect()
    }
    pub fn tick(&mut self, elapsed: Duration) {
        if let Some(s) = &mut self.spin {
            s.elapsed += elapsed;
        }
        while self.advance_automatic() {}
        let mut settle = None;
        let mut finish = false;
        if let Some(s) = &mut self.spin {
            match s.round.spins[s.index] {
                Sector::Multiplier(_) => {}
                Sector::Number(_) => {
                    if s.elapsed.as_millis() >= 2800 && !s.settled {
                        s.settled = true;
                        settle = Some(s.round.clone());
                    }
                    finish = s.elapsed.as_millis() >= 3400;
                }
            }
        }
        if let Some(r) = settle {
            let result = self.project_settlement(r);
            self.report(result, "Number settled · controls restore next");
        }
        if finish {
            self.finish();
        }
        self.sync_balance();
    }
    fn advance_automatic(&mut self) -> bool {
        let Some(s) = &mut self.spin else {
            return false;
        };
        let deadline = Duration::from_millis(if s.index == 0 { 7300 } else { 3400 });
        if !matches!(s.round.spins[s.index], Sector::Multiplier(_)) || s.elapsed < deadline {
            return false;
        }
        s.index += 1;
        s.elapsed -= deadline;
        s.continuation = Some(Continuation::Automatic);
        self.last_reveal = None;
        self.message = "Automatic next spin · same paid book · no new debit".into();
        true
    }
    pub fn handle_key(&mut self, key: KeyEvent) {
        self.sync_balance();
        if self.quote_inspector.handle(key) {
            return;
        }
        self.route_key(key);
        self.sync_balance();
    }
    fn handle_bet_menu(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Enter {
            if let Some(reason) = self.candidate_refusal() {
                self.refuse(reason);
                return true;
            }
        }
        let Some(m) = &mut self.bet_menu else {
            return false;
        };
        match m.handle(key) {
            MenuAction::Select(b) => {
                self.bet_menu = None;
                self.place(b);
            }
            MenuAction::Cancel => self.bet_menu = None,
            _ => {}
        }
        true
    }
    fn route_key(&mut self, key: KeyEvent) {
        if self.results.handle(key, self.table.results.len()) {
            return;
        }
        let key = if self.bet_menu.is_none() && self.chip_menu.is_none() && !self.help {
            crate::navigation::normalize_navigation_key(key)
        } else {
            key
        };
        if key.kind == KeyEventKind::Release
            || (key.kind == KeyEventKind::Repeat
                && !((self.bet_menu.is_some() || self.chip_menu.is_some())
                    && key.modifiers.is_empty()
                    && matches!(key.code, KeyCode::Char('h' | 'j' | 'k' | 'l')))
                && !matches!(
                    key.code,
                    KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down | KeyCode::Tab
                ))
        {
            return;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.quitting = true;
            return;
        }
        if key.code == KeyCode::F(1) {
            self.menu_requested = true;
            return;
        }
        if self.handle_bet_menu(key) {
            return;
        }
        if let Some(m) = &mut self.chip_menu {
            match m.handle(key) {
                MenuAction::Select(i) => {
                    self.chip = i;
                    self.chip_menu = None;
                }
                MenuAction::Cancel => self.chip_menu = None,
                _ => {}
            }
            return;
        }
        if self.help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?')) {
                self.help = false;
            }
            return;
        }
        if key.code == KeyCode::Char('q') {
            self.quitting = true;
            return;
        }
        if key.code == KeyCode::Esc {
            self.menu_requested = true;
            return;
        }
        if self.recovering {
            if key.code == KeyCode::Char(' ') {
                self.recover_book();
            }
            return;
        }
        if self.busy() {
            if key.code == KeyCode::Char(' ') {
                self.quick_or_continue();
            }
            return;
        }
        self.handle_idle_key(key);
    }
    fn open_bet_menu(&mut self) {
        let entries = Bet::ALL
            .into_iter()
            .map(|b| {
                let e = MenuEntry::new(b, format!("{} · {}:1", b.label(), b.number()), b.label());
                match self.table.eligibility(
                    b,
                    CHIPS[self.chip]
                        .min(b.limit() - self.table.stakes.get(&b).copied().unwrap_or(0)),
                ) {
                    Ok(()) => e,
                    Err(r) => e.disabled(crate::presentation::restate_amounts(&r)),
                }
            })
            .collect();
        self.bet_menu = Some(
            KeyboardMenu::new(entries)
                .with_selected_index(Bet::ALL.iter().position(|b| *b == self.selected).unwrap()),
        );
    }
    fn open_chip_menu(&mut self) {
        let entries = chip_menu_for_at(&CHIPS, self.chip)
            .entries()
            .iter()
            .cloned()
            .map(|e| {
                if CHIPS[e.value] > self.table.balance {
                    e.disabled("Insufficient balance")
                } else {
                    e
                }
            })
            .collect();
        self.chip_menu = Some(KeyboardMenu::new(entries).with_selected_index(self.chip));
    }
    fn handle_idle_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('V') => self.results.open(),
            KeyCode::Char('b') => self.open_bet_menu(),
            KeyCode::Char('i') => self.open_chip_menu(),
            KeyCode::Char(c) if ('1'..='7').contains(&c) => {
                let i = (c as u8 - b'1') as usize;
                if CHIPS[i] <= self.table.balance {
                    self.chip = i;
                }
            }
            KeyCode::Enter => self.place(self.selected),
            KeyCode::Char(' ') => self.start_spin(),
            KeyCode::Char('a') => {
                let r = self.table.all(CHIPS[self.chip]);
                if r.is_ok() {
                    for b in Bet::ALL {
                        self.pulse(b);
                    }
                }
                self.report(r, "BET ON ALL · each available target incremented once");
            }
            KeyCode::Char('u') | KeyCode::Backspace => {
                let r = self.table.undo();
                self.report(r, "Previous edit undone");
            }
            KeyCode::Char('x') => {
                let r = self.table.clear();
                self.report(r, "Uncommitted book cleared");
            }
            KeyCode::Char('d') => {
                let r = self.table.double();
                self.report(r, "Book doubled within limits");
            }
            KeyCode::Char('r') => {
                let r = self.table.rebet();
                self.report(r, "Previous book restored");
            }
            KeyCode::Char('?') => self.help = true,
            KeyCode::Left | KeyCode::Up | KeyCode::Right | KeyCode::Down | KeyCode::Tab => {
                let i = Bet::ALL.iter().position(|b| *b == self.selected).unwrap();
                let next = if matches!(key.code, KeyCode::Left | KeyCode::Up) {
                    (i + 5) % 6
                } else {
                    (i + 1) % 6
                };
                self.selected = Bet::ALL[next];
            }
            _ => {}
        }
    }
}
impl App {
    fn animate_sector_reveal(&mut self) {
        if self.busy() && self.elapsed_ms() >= 2300 {
            let s = self.spin.as_ref().unwrap();
            let revealed = (s.index, s.round.spins[s.index]);
            if self.last_reveal != Some(revealed) {
                self.last_reveal = Some(revealed);
                if !self.reduced_motion {
                    self.effects.add_unique_effect(
                        ("sector", revealed.0),
                        fx::fade_from_fg(GOLD, (550, Interpolation::SineOut))
                            .with_area(self.wheel_area),
                    );
                    match revealed.1 {
                        Sector::Number(bet) => {
                            if let Some((area, _)) = self.hits.iter().find(|(_, b)| *b == bet) {
                                self.effects.add_unique_effect(
                                    ("landing", bet.number() as usize),
                                    fx::fade_from_fg(GOLD, (550, Interpolation::SineOut))
                                        .with_area(*area),
                                );
                            }
                        }
                        Sector::Multiplier(_) => {
                            for (area, bet) in &self.hits {
                                if self.table.stakes.contains_key(bet) {
                                    self.effects.add_unique_effect(
                                        ("multiplier", bet.number() as usize),
                                        // Keep titles, borders and stage palette intact.
                                        // Only the chip row acknowledges the multiplier.
                                        fx::fade_from_fg(GOLD, (550, Interpolation::SineOut))
                                            .with_area(Rect::new(
                                                area.x + 1,
                                                area.y + 1,
                                                area.width.saturating_sub(2),
                                                1,
                                            )),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
impl TerminalGame for App {
    fn tick(&mut self, e: Duration) {
        if !self.quote_inspector.is_open() {
            App::tick(self, e);
        }
    }
    fn render(&mut self, f: &mut Frame, e: Duration) {
        if self.quote_inspector.is_open() {
            let preview = self.highlighted_quote();
            self.quote_inspector
                .render_table(f, &preview, self.wallet.as_ref(), &economy::rules());
            return;
        }
        self.sync_balance();
        ui::render(f, self);
        self.animate_sector_reveal();
        if !self.payout_shown && self.table.stakes.is_empty() && !self.table.results.is_empty() {
            self.payout_shown = true;
            if !self.reduced_motion {
                for result in self.table.results.iter().filter(|r| r.gross > 0) {
                    if let Some((area, _)) = self.hits.iter().find(|(_, b)| *b == result.bet) {
                        self.effects.add_unique_effect(
                            ("payout", result.bet.number() as usize),
                            fx::fade_from_fg(GOLD, (550, Interpolation::SineOut)).with_area(*area),
                        );
                    }
                }
            }
        }
        let area = f.area();
        self.effects.process_effects(e.into(), f.buffer_mut(), area);
        if self.results.open {
            let rows = self.result_rows();
            if let Some(balances) = self.completed_balances {
                crate::results::render_overlay_with_balances(
                    f,
                    self.completed,
                    &rows,
                    self.results.selected,
                    "DREAM CATCHER",
                    balances,
                );
            } else {
                crate::results::render_overlay(
                    f,
                    self.completed,
                    &rows,
                    self.results.selected,
                    "DREAM CATCHER",
                );
            }
        }
    }
    fn key(&mut self, k: KeyEvent) {
        self.handle_key(k)
    }
    fn presentation_paused(&self) -> bool {
        self.quote_inspector.is_open()
    }
    fn mouse(&mut self, e: MouseEvent) {
        if !self.busy()
            && !self.quote_inspector.is_open()
            && self.bet_menu.is_none()
            && self.chip_menu.is_none()
            && !self.help
            && !self.results.open
            && e.kind == MouseEventKind::Down(MouseButton::Left)
        {
            if let Some((_, b)) = self
                .hits
                .iter()
                .find(|(r, _)| r.contains((e.column, e.row).into()))
            {
                self.place(*b);
            }
        }
    }
    fn resized(&mut self) {
        self.hits.clear();
        self.effects = EffectManager::default();
    }
    fn quitting(&self) -> bool {
        self.quitting
    }
    fn menu_requested(&self) -> bool {
        self.menu_requested
    }
    fn take_menu_request(&mut self) -> bool {
        std::mem::take(&mut self.menu_requested)
    }
}
