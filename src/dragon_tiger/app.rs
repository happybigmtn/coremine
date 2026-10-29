mod continuation;

use super::{
    economy,
    rules::{settle_book, Bet, Outcome, Round, Table, CHIPS},
};
use crate::{
    baccarat::rules::Card,
    economy::{
        adapter::{refusal_text, NativeBalances, Payable, Play, PreviewError, Wallet},
        quote::types::Quote,
        units::BookId,
    },
    navigation::{KeyboardMenu, MenuAction, MenuEntry},
    presentation::{money, WHITE},
    results::{ResultKind, ResultRow, ResultView},
    shell::TerminalGame,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::{layout::Rect, Frame};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Duration};
use tachyonfx::{fx, Effect, EffectManager, Interpolation};
// Readable terminal pacing follows the captured reveal order. These rounded
// design durations are not an exact source-animation timing claim.
pub const DRAGON_FACE_MS: u64 = 3000;
pub const TIGER_FACE_MS: u64 = 4900;
pub const SETTLEMENT_MS: u64 = 6500;
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CapturedReceipt {
    pub bet: Bet,
    pub stake_cents: i64,
    pub gross_cents: i64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CaptureFixture {
    pub schema_version: u8,
    pub game_id: String,
    pub observation_mode: String,
    pub fixture_id: String,
    pub initial_balance_cents: i64,
    pub initial_round: u64,
    pub initial_cards_dealt: usize,
    pub book: BTreeMap<Bet, i64>,
    pub round: Round,
    pub outcome: Outcome,
    pub after_place_balance_cents: i64,
    pub gross_cents: i64,
    pub settled_balance_cents: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_build: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_script_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub receipts: Vec<CapturedReceipt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub followup_rounds: Vec<CaptureFixture>,
}
impl CaptureFixture {
    /// # Errors
    /// Returns an error for inconsistent capture identity, book, outcome or balances.
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.schema_version, 1..=3)
            || self.game_id != "dragon-tiger"
            || self.observation_mode != "normal-demo"
        {
            return Err("Unsupported Dragon Tiger capture identity".into());
        }
        let settlements = settle_book(&self.book, self.round)?;
        if matches!(self.schema_version, 2 | 3) {
            if self.source_build.as_deref().is_none_or(str::is_empty)
                || self.source_script_sha256.as_deref().is_none_or(|sha| {
                    sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit())
                })
                || self.receipts.len() != settlements.len()
            {
                return Err("Captured Dragon Tiger source/receipt identity is missing".into());
            }
            let mut seen = std::collections::BTreeSet::new();
            for receipt in &self.receipts {
                if !seen.insert(receipt.bet)
                    || !settlements.iter().any(|s| {
                        s.bet == receipt.bet
                            && s.stake == receipt.stake_cents
                            && s.gross == receipt.gross_cents
                    })
                {
                    return Err("Captured Dragon Tiger per-wager receipt differs".into());
                }
            }
        } else if !self.receipts.is_empty()
            || self.source_build.is_some()
            || self.source_script_sha256.is_some()
        {
            return Err("Source-bound receipts require Dragon Tiger schema 2".into());
        }
        let gross: i64 = settlements.iter().map(|s| s.gross).sum();
        let debit: i64 = self.book.values().sum();
        if self.initial_balance_cents < debit
            || self.outcome != self.round.outcome()
            || self.initial_balance_cents - debit != self.after_place_balance_cents
            || gross != self.gross_cents
            || self.after_place_balance_cents.checked_add(gross) != Some(self.settled_balance_cents)
            || self.initial_round.checked_add(1).is_none()
            || self.initial_cards_dealt.checked_add(2).is_none()
        {
            return Err("Captured Dragon Tiger accounting/result does not reconcile".into());
        }
        if self.schema_version == 3 {
            if self.followup_rounds.is_empty() {
                return Err("Captured Dragon Tiger journey requires followup rounds".into());
            }
            let mut previous = self;
            for next in &self.followup_rounds {
                if next.schema_version != 2 {
                    return Err("Followup Dragon Tiger rounds require flat schema 2".into());
                }
                next.validate()?;
                if next.initial_balance_cents != previous.settled_balance_cents
                    || next.initial_round != previous.initial_round + 1
                    || next.initial_cards_dealt != previous.initial_cards_dealt + 2
                    || next.source_build != self.source_build
                    || next.source_script_sha256 != self.source_script_sha256
                {
                    return Err("Captured Dragon Tiger journey continuity differs".into());
                }
                previous = next;
            }
        } else if !self.followup_rounds.is_empty() {
            return Err("Followup rounds require Dragon Tiger schema 3".into());
        }
        Ok(())
    }
}
struct Pending {
    round: Round,
    elapsed: Duration,
}
#[derive(Default)]
struct Lifecycle {
    quitting: bool,
    recovering: bool,
}

pub struct App {
    pub(super) quote_inspector: crate::economy::quote_ui::Inspector,
    pub table: Table,
    pub selected: Bet,
    pub chip: usize,
    pub menu: Option<KeyboardMenu<Bet>>,
    pub chip_menu: Option<KeyboardMenu<usize>>,
    pub message: String,
    pub reduced_motion: bool,
    pub menu_requested: bool,
    pub help: bool,
    pub results: ResultView,
    pub effects: EffectManager<&'static str>,
    pub(super) chip_cues: BTreeMap<Bet, Effect>,
    pub stage_area: Rect,
    pub(super) face_areas: [Rect; 2],
    pub(super) last_faces: usize,
    pending: Option<Pending>,
    replay: Option<CaptureFixture>,
    replay_cursor: usize,
    /// The status-line text of the last refusal, shown in red while it is the message.
    pub refusal: Option<String>,
    wallet: Option<Wallet>,
    /// CHIPS the economy paid at the draw, hidden from the view until the reveal settles.
    hidden: i64,
    payable: Option<Payable>,
    lifecycle: Lifecycle,
    drawn_book: Option<BookId>,
    receipt_balances: Option<NativeBalances>,
}
impl App {
    #[must_use]
    pub fn new(seed: u64, reduced: bool) -> Self {
        Self {
            quote_inspector: crate::economy::quote_ui::Inspector::default(),
            table: Table::new(seed),
            selected: Bet::Dragon,
            chip: 1,
            menu: None,
            chip_menu: None,
            message: "b → d → Enter · b add another bet · Space deal".into(),
            reduced_motion: reduced,
            menu_requested: false,
            help: false,
            results: ResultView::default(),
            effects: EffectManager::default(),
            chip_cues: BTreeMap::new(),
            stage_area: Rect::default(),
            face_areas: [Rect::default(); 2],
            last_faces: 0,
            pending: None,
            replay: None,
            replay_cursor: 0,
            refusal: None,
            wallet: None,
            hidden: 0,
            payable: None,
            lifecycle: Lifecycle::default(),
            drawn_book: None,
            receipt_balances: None,
        }
    }
    /// Seats this table at the casino's wallet: its balance becomes a view of the player's
    /// available CHIPS minus this table's reservations, and Space commits through the economy.
    #[must_use]
    pub fn with_wallet(mut self, wallet: Wallet) -> Self {
        self.wallet = Some(wallet);
        self.recover_dragon_book();
        self.restore_free_progress();
        self.sync_balance();
        self
    }
    /// Refreshes the balance view from the wallet. While a dealt round is unrevealed the
    /// CHIPS paid at the draw stay hidden, so the view shows the wallet after acceptance.
    fn sync_balance(&mut self) {
        let Some(wallet) = &self.wallet else {
            return;
        };
        if self.pending.is_some() {
            if let Some(balances) = self.receipt_balances {
                self.table.balance = balances.before_credit.0;
                return;
            }
        }
        let held = if self.pending.is_some() {
            self.hidden
        } else if self.lifecycle.recovering {
            0
        } else {
            self.table.active()
        };
        self.table.balance = wallet.available().0 - held;
    }
    fn refuse(&mut self, text: String) {
        let text = crate::presentation::restate_amounts(&text);
        self.message.clone_from(&text);
        self.refusal = Some(text);
    }
    pub(super) fn quote_rows(&self) -> crate::economy::quote_ui::QuoteRows {
        let bet = self
            .menu
            .as_ref()
            .and_then(|menu| menu.selected())
            .map_or(self.selected, |entry| entry.value);
        crate::economy::quote_ui::QuoteRows::new(
            &self.preview_quote(bet, CHIPS[self.chip]),
            self.wallet.as_ref(),
        )
    }

    pub(super) fn candidate_refusal(&self) -> Option<String> {
        let entry = self.menu.as_ref()?.selected()?;
        if !entry.enabled {
            return None;
        }
        let projected = self.table.preview_place(entry.value, CHIPS[self.chip]);
        crate::economy::quote_ui::candidate_refusal(
            self.wallet.as_ref(),
            projected.map(|book| economy::request(&book, self.table.next_coup_shoe())),
            &economy::rules(),
        )
    }

    /// The quote of `bet` at `chip` cents alone on the current shoe, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or the wager fails the table rules or cannot be priced.
    pub fn preview_quote(&self, bet: Bet, chip: i64) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = economy::request([(&bet, &chip)], self.table.next_coup_shoe());
        Ok(wallet.preview(&request, &economy::rules())?)
    }
    /// The quote of the whole book on the table, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, the book is empty, or it cannot be priced.
    pub fn preview_book(&self) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = economy::request(&self.table.book, self.table.next_coup_shoe());
        Ok(wallet.preview(&request, &economy::rules())?)
    }
    /// # Errors
    /// Returns an error if the captured journey fails validation.
    pub fn capture_replay(fixture: CaptureFixture, reduced: bool) -> Result<Self, String> {
        fixture.validate()?;
        let mut a = Self::new(0, reduced);
        a.table.balance = fixture.initial_balance_cents;
        a.table.rounds = fixture.initial_round;
        a.table.cards_dealt = fixture.initial_cards_dealt;
        a.message = if fixture.schema_version == 3 {
            "CAPTURE JOURNEY · original book, Space DEAL · Space REBET restores".into()
        } else {
            "CAPTURE REPLAY · place the original four-target book, then Space".into()
        };
        a.replay = Some(fixture);
        Ok(a)
    }
    #[must_use]
    pub fn replay_mode(&self) -> bool {
        self.replay.is_some()
    }
    #[must_use]
    pub fn primary_action(&self) -> &'static str {
        if self.busy() {
            "SKIP"
        } else if self.table.book.is_empty() && !self.table.last_book.is_empty() {
            "REBET"
        } else {
            "DEAL"
        }
    }
    #[must_use]
    pub fn result_rows(&self) -> Vec<ResultRow> {
        self.table
            .settlements
            .iter()
            .map(|s| ResultRow {
                label: s.bet.name().into(),
                stake: s.stake,
                fee: 0,
                gross: s.gross,
                net: s.net,
                kind: if s.half_return {
                    ResultKind::HalfReturn
                } else if s.gross > 0 {
                    ResultKind::Win
                } else {
                    ResultKind::Loss
                },
                matched_multiplier: None,
            })
            .collect()
    }
    #[must_use]
    pub fn public_pending_returns(&self) -> Option<Vec<super::rules::Settlement>> {
        if !self.busy() {
            return None;
        }
        let round = Round {
            dragon: self.public_card(0)?,
            tiger: self.public_card(1)?,
        };
        settle_book(&self.table.book, round).ok()
    }
    #[must_use]
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.lifecycle.recovering
    }
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.pending
            .as_ref()
            .map_or(Duration::from_millis(SETTLEMENT_MS), |p| p.elapsed)
    }
    fn round(&self) -> Option<Round> {
        self.pending
            .as_ref()
            .map(|p| p.round)
            .or_else(|| self.table.history.last().copied())
    }
    #[must_use]
    pub fn dealt(&self) -> bool {
        self.round().is_some() && (!self.busy() || self.elapsed() >= Duration::from_millis(400))
    }
    #[must_use]
    pub fn public_card(&self, side: usize) -> Option<Card> {
        if side > 1 {
            return None;
        }
        let r = self.round()?;
        if self.busy()
            && self.elapsed()
                < Duration::from_millis(if side == 0 {
                    DRAGON_FACE_MS
                } else {
                    TIGER_FACE_MS
                })
        {
            return None;
        }
        Some(if side == 0 { r.dragon } else { r.tiger })
    }
    #[must_use]
    pub fn public_outcome(&self) -> Option<Outcome> {
        Some(
            Round {
                dragon: self.public_card(0)?,
                tiger: self.public_card(1)?,
            }
            .outcome(),
        )
    }
    #[must_use]
    pub fn phase(&self) -> &'static str {
        if !self.busy() {
            "BETTING OPEN"
        } else if self.public_card(1).is_some() {
            "RESULT · BETTING LOCKED"
        } else if self.public_card(0).is_some() {
            "DRAGON REVEALED · TIGER FACE DOWN"
        } else {
            "DEAL / REVEAL · BETTING LOCKED"
        }
    }
    pub fn place(&mut self, bet: Bet) {
        if self.busy() {
            return;
        }
        self.selected = bet;
        let result = self.table.place(bet, CHIPS[self.chip]);
        let accepted = result.is_ok();
        self.message = match result {
            Ok(()) => format!(
                "{} +{} · active {} · b add another bet · Space deal",
                bet.name(),
                money(CHIPS[self.chip]),
                money(self.table.active())
            ),
            Err(e) => e,
        };
        if accepted && !self.reduced_motion {
            self.chip_cues
                .insert(bet, fx::fade_from_fg(WHITE, (250, Interpolation::SineOut)));
        }
    }
    fn open_bets(&mut self) {
        let entries = Bet::ALL
            .iter()
            .map(|&bet| {
                let entry = MenuEntry::new(
                    bet,
                    format!(
                        "{} · {} placed · {}",
                        bet.name(),
                        money(self.table.book.get(&bet).copied().unwrap_or(0)),
                        bet.ratio()
                    ),
                    bet.mnemonic(),
                );
                match self.table.eligibility(bet, CHIPS[self.chip]) {
                    Ok(()) => entry,
                    Err(e) => entry.disabled(crate::presentation::restate_amounts(&e)),
                }
            })
            .collect();
        self.menu = Some(
            KeyboardMenu::new(entries).with_selected_index(
                Bet::ALL
                    .iter()
                    .position(|b| *b == self.selected)
                    .unwrap_or(0),
            ),
        );
    }
    /// Space (or `f` for a free hand): readies the round (reshuffling an exhausted shoe before
    /// the quote), then at a wallet validates, quotes, accepts, deals, settles and finalizes
    /// the book in this call. The reveal only projects.
    pub fn start_deal(&mut self, free: bool) {
        self.sync_balance();
        if self.pending.is_some() {
            return;
        }
        if self.settle_payable() {
            return;
        }
        if self.lifecycle.recovering {
            self.recover_dragon_book();
            return;
        }
        if !free && self.table.book.is_empty() {
            self.message = "Place a bet first · f free hand".into();
            return;
        }
        if free && !self.table.book.is_empty() {
            self.message = "Clear wagers before a free hand".into();
            return;
        }
        let dealt = if self.replay.is_some() {
            self.replay_round(free)
        } else {
            self.live_round(free)
        };
        let Some(round) = dealt else {
            return;
        };
        self.begin_round(round);
    }
    /// The next captured round, when the book and debit match the capture; draws no chance
    /// and emits nothing.
    fn replay_round(&mut self, free: bool) -> Option<Round> {
        let root = self.replay.as_ref()?;
        let next = if self.replay_cursor == 0 {
            Some(root)
        } else {
            root.followup_rounds.get(self.replay_cursor - 1)
        };
        let Some(f) = next else {
            self.message = if root.followup_rounds.is_empty() {
                "Single captured round complete · repeat / undo remain available".into()
            } else {
                "Captured journey complete · no further outcome · repeat / undo available".into()
            };
            return None;
        };
        if free
            || self.table.book != f.book
            || self.table.balance != f.after_place_balance_cents
            || self.table.rounds != f.initial_round
            || self.table.cards_dealt != f.initial_cards_dealt
        {
            self.message = "Replay requires its original mixed book and debit".into();
            return None;
        }
        let round = f.round;
        self.replay_cursor += 1;
        self.table.cards_dealt += 2;
        Some(round)
    }
    /// Readies the round, then deals it: free, standalone, or committed through the wallet.
    fn live_round(&mut self, free: bool) -> Option<Round> {
        if let Some(wallet) = self.wallet.clone() {
            return if free {
                self.play_free(&wallet)
            } else {
                self.play(&wallet)
            };
        }
        let deal = match self.table.prepare_round() {
            Ok(deal) => deal,
            Err(error) => {
                self.message = error;
                return None;
            }
        };
        self.receipt_balances = None;
        Some(self.table.deal_round(deal))
    }
    /// Stages before quoting; only an acknowledged accepted right installs its shoe.
    fn play(&mut self, wallet: &Wallet) -> Option<Round> {
        let prepared = match self.table.prepare_continuation() {
            Ok(prepared) => prepared,
            Err(error) => {
                self.refuse(error.to_string());
                return None;
            }
        };
        let request = economy::request(&self.table.book, prepared.quote_shoe());
        match wallet.play_recoverable_dragon(request, prepared) {
            Ok(Play::Settled {
                book,
                outcome,
                payout,
                ..
            }) => {
                let round = self.install_accepted(&outcome)?;
                self.drawn_book = Some(book);
                self.hidden = payout.paid_now.0;
                if !self.read_receipt_balances(wallet, book) {
                    return None;
                }
                self.lifecycle.recovering = false;
                self.refusal = None;
                Some(round)
            }
            Ok(Play::Unsettled { outcome, payable }) => {
                let round = self.install_accepted(&outcome)?;
                self.drawn_book = Some(payable.book);
                self.hidden = 0;
                self.receipt_balances = None;
                self.payable = Some(payable);
                self.lifecycle.recovering = true;
                Some(round)
            }
            Ok(Play::Refused(reason)) => {
                self.refuse(refusal_text(reason));
                None
            }
            Err(error) => {
                self.lifecycle.recovering = true;
                self.refuse(format!(
                    "Economy error: {error} · recovery required before dealing"
                ));
                None
            }
        }
    }
    /// Retrying an acknowledged accepted book never deals or projects its round twice.
    fn settle_payable(&mut self) -> bool {
        self.retry_dragon_payable()
    }
    pub fn finish(&mut self) {
        if let Some(p) = self.pending.take() {
            match self.table.settle(p.round) {
                Ok(()) => {
                    let gross: i64 = self.table.settlements.iter().map(|s| s.gross).sum();
                    let net: i64 = self.table.settlements.iter().map(|s| s.net).sum();
                    self.message = format!(
                        "{:?} · returned {} · net {} · b bet · r repeat · controls restored",
                        p.round.outcome(),
                        money(gross),
                        money(net)
                    );
                    if let Some(text) = self.payable.as_ref().map(Payable::text) {
                        self.refuse(text);
                    }
                    self.hidden = 0;
                    self.finish_receipt_projection();
                }
                Err(e) => {
                    self.message = e;
                    self.pending = Some(p);
                }
            }
            self.sync_balance();
        }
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
        let Some(menu) = &mut self.menu else {
            return false;
        };
        match menu.handle(key) {
            MenuAction::Highlight(b) => self.selected = b,
            MenuAction::Select(b) => {
                self.menu = None;
                self.place(b);
            }
            MenuAction::Cancel => self.menu = None,
            MenuAction::None => {}
        }
        true
    }
    fn route_key(&mut self, key: KeyEvent) {
        let key = self.navigation_key(key);
        if self.handle_system_key(key) {
            return;
        }
        if self.results.handle(key, self.table.settlements.len()) {
            return;
        }
        if self.handle_chip_menu(key) {
            return;
        }
        if self.handle_bet_menu(key) {
            return;
        }
        if self.handle_help_key(key) {
            return;
        }
        if self.handle_pending_key(key) {
            return;
        }
        self.handle_open_key(key);
    }
    fn navigation_key(&self, key: KeyEvent) -> KeyEvent {
        if self.menu.is_none() && self.chip_menu.is_none() && !self.help {
            crate::navigation::normalize_navigation_key(key)
        } else {
            key
        }
    }
    fn handle_system_key(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release
            || (key.kind == KeyEventKind::Repeat
                && matches!(key.code, KeyCode::Enter | KeyCode::Char(' ')))
        {
            return true;
        }
        if key.code == KeyCode::Char('q')
            || (key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c'))
        {
            self.lifecycle.quitting = true;
            return true;
        }
        self.handle_recovery_key(key)
    }
    fn handle_chip_menu(&mut self, key: KeyEvent) -> bool {
        if let Some(menu) = &mut self.chip_menu {
            match menu.handle(key) {
                MenuAction::Select(i) => {
                    self.chip = i;
                    self.chip_menu = None;
                }
                MenuAction::Cancel => self.chip_menu = None,
                MenuAction::Highlight(_) | MenuAction::None => {}
            }
            return true;
        }
        false
    }
    fn handle_help_key(&mut self, key: KeyEvent) -> bool {
        if self.help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?')) {
                self.help = false;
            }
            return true;
        }
        false
    }
    fn handle_open_key(&mut self, key: KeyEvent) {
        if self.handle_view_key(key) {
            return;
        }
        if self.handle_placement_key(key.code) {
            return;
        }
        if self.handle_book_key(key.code) {
            return;
        }
        match key.code {
            KeyCode::Char(' ') => self.activate_primary(),
            KeyCode::Char('f') => self.start_deal(true),
            _ => {}
        }
    }
    fn handle_view_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Char('v') if key.kind != KeyEventKind::Repeat => self.results.open(),
            KeyCode::Esc => self.menu_requested = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Left | KeyCode::Up | KeyCode::Right | KeyCode::Down | KeyCode::Tab => {
                self.move_focus(key.code);
            }
            _ => return false,
        }
        true
    }
    fn handle_placement_key(&mut self, key: KeyCode) -> bool {
        match key {
            KeyCode::Char('b') => self.open_bets(),
            KeyCode::Char('i') => {
                self.chip_menu = Some(crate::navigation::chip_menu_for_at(&CHIPS, self.chip));
            }
            KeyCode::Char(c @ '1'..='7') => {
                self.chip = c as usize - '1' as usize;
            }
            KeyCode::Enter => self.place(self.selected),
            _ => return false,
        }
        true
    }
    fn activate_primary(&mut self) {
        if self.payable.is_none() && self.primary_action() == "REBET" {
            self.repeat_book();
        } else {
            self.start_deal(false);
        }
    }
    fn handle_book_key(&mut self, key: KeyCode) -> bool {
        match key {
            KeyCode::Char('u') => {
                self.table.undo();
                self.chip_cues.clear();
                self.message = format!("Undo complete · Space {}", self.primary_action());
            }
            KeyCode::Char('x') => {
                self.table.clear();
                self.chip_cues.clear();
                self.message = format!("Betting book cleared · Space {}", self.primary_action());
            }
            KeyCode::Char('r') => self.repeat_book(),
            KeyCode::Char('d') => self.double_book(),
            KeyCode::Backspace => self.remove_selected_chip(),
            _ => return false,
        }
        true
    }
    fn double_book(&mut self) {
        self.message = match self.table.double() {
            Ok(()) => {
                self.cue_book();
                "Complete book doubled · Space deal".into()
            }
            Err(e) => e,
        };
    }
    fn remove_selected_chip(&mut self) {
        if let Err(e) = self.table.remove(self.selected, CHIPS[self.chip]) {
            self.message = e;
        } else {
            self.chip_cues.remove(&self.selected);
        }
    }
    fn move_focus(&mut self, key: KeyCode) {
        self.selected = match key {
            KeyCode::Left => self.focus_left(),
            KeyCode::Right => self.focus_right(),
            KeyCode::Up => Bet::Tie,
            KeyCode::Down => Bet::SuitedTie,
            _ => {
                let index = Bet::ALL
                    .iter()
                    .position(|b| *b == self.selected)
                    .unwrap_or(0);
                Bet::ALL[(index + 1) % Bet::ALL.len()]
            }
        };
    }
    fn focus_left(&self) -> Bet {
        match self.selected {
            Bet::Tiger => Bet::Tie,
            Bet::Tie | Bet::SuitedTie | Bet::Dragon => Bet::Dragon,
        }
    }
    fn focus_right(&self) -> Bet {
        match self.selected {
            Bet::Dragon => Bet::Tie,
            Bet::Tie | Bet::SuitedTie | Bet::Tiger => Bet::Tiger,
        }
    }
    fn cue_book(&mut self) {
        if !self.reduced_motion {
            for bet in self.table.book.keys() {
                self.chip_cues
                    .insert(*bet, fx::fade_from_fg(WHITE, (250, Interpolation::SineOut)));
            }
        }
    }
    fn repeat_book(&mut self) {
        self.message = match self.table.repeat() {
            Ok(()) => {
                self.cue_book();
                "Full four-target book repeated · Space deal".into()
            }
            Err(e) => e,
        };
    }
}
impl TerminalGame for App {
    fn tick(&mut self, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            return;
        }
        if let Some(p) = &mut self.pending {
            p.elapsed += elapsed;
            if p.elapsed >= Duration::from_millis(SETTLEMENT_MS) {
                self.finish();
            }
        }
        self.sync_balance();
    }
    fn render(&mut self, frame: &mut Frame, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            let bet = self
                .menu
                .as_ref()
                .and_then(|menu| menu.selected())
                .map_or(self.selected, |entry| entry.value);
            let preview = self.preview_quote(bet, CHIPS[self.chip]);
            self.quote_inspector.render_table(
                frame,
                &preview,
                self.wallet.as_ref(),
                &economy::rules(),
            );
            return;
        }
        self.sync_balance();
        super::ui::render_with_elapsed(frame, self, elapsed);
        let area = frame.area();
        self.effects
            .process_effects(elapsed.into(), frame.buffer_mut(), area);
        if self.results.open {
            crate::results::render_overlay(
                frame,
                self.table.completed,
                &self.result_rows(),
                self.results.selected,
                "DRAGON TIGER",
            );
        }
    }
    fn key(&mut self, key: KeyEvent) {
        self.handle_key(key);
    }
    fn presentation_paused(&self) -> bool {
        self.quote_inspector.is_open()
    }
    fn mouse(&mut self, _: MouseEvent) {}
    fn resized(&mut self) {
        self.results.clear_effects();
        self.effects = EffectManager::default();
        self.chip_cues.clear();
        self.face_areas = [Rect::default(); 2];
    }
    fn quitting(&self) -> bool {
        self.lifecycle.quitting
    }
    fn menu_requested(&self) -> bool {
        self.menu_requested
    }
    fn take_menu_request(&mut self) -> bool {
        std::mem::take(&mut self.menu_requested)
    }
}
