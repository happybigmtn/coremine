#[path = "app/continuation.rs"]
mod continuation;
use super::{
    economy,
    rules::{payout, Bet, Hand, Submission, Table, CHIPS},
    ui,
};
use crate::{
    economy::{
        adapter::{Payable, PreviewError, Wallet},
        quote::{types::Quote, validate::InvalidBook, QuoteError},
    },
    navigation::{KeyboardMenu, MenuAction, MenuEntry},
    presentation::{BG, GOLD},
    results::{ResultKind, ResultRow, ResultView},
    shell::TerminalGame,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::{layout::Rect, Frame};
use std::{collections::BTreeMap, time::Duration};
use tachyonfx::{fx, Effect, EffectManager, Interpolation, Motion};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    Bet(Bet),
    Chip(usize),
    Table(usize),
}
pub struct Reveal {
    pub hand: Hand,
    pub elapsed: Duration,
    pub settled: bool,
}
pub struct App {
    pub(super) quote_inspector: crate::economy::quote_ui::Inspector,
    pub tables: Vec<Table>,
    pub table_index: usize,
    pub joined: [bool; 12],
    pub selected: Bet,
    pub chip: usize,
    pub menu: Option<KeyboardMenu<MenuTarget>>,
    pub chip_menu: Option<KeyboardMenu<usize>>,
    pub help: bool,
    pub results: ResultView,
    pub reduced_motion: bool,
    pub reveal: Option<Reveal>,
    pub message: String,
    pub quitting: bool,
    pub menu_requested: bool,
    pub effects: EffectManager<&'static str>,
    pub motion_area: Rect,
    pub bet_area: Rect,
    pub(super) protected_board_areas: Vec<Rect>,
    pub free_hand: bool,
    pub replay: Option<super::capture::CaptureFixture>,
    replay_used: bool,
    pub big_road: bool,
    pub submission: Option<(usize, Submission)>,
    pub(super) presented_faces: usize,
    pub(super) chip_cues: BTreeMap<(usize, Bet), Effect>,
    card_collection: Option<crate::rendering::Motion>,
    undo_books: Vec<(i64, Vec<BTreeMap<Bet, i64>>)>,
    /// The status-line text of the last refusal, shown in red while it is the message.
    pub refusal: Option<String>,
    wallet: Option<Wallet>,
    /// CHIPS the economy paid at the draw, hidden from the view until the reveal credits.
    hidden: i64,
    payable: Option<Payable>,
    recovery: continuation::Recovery,
    projected_books: BTreeMap<usize, crate::economy::units::BookId>,
}
impl App {
    pub fn new(seed: u64, reduced_motion: bool) -> Self {
        Self {
            quote_inspector: crate::economy::quote_ui::Inspector::default(),
            tables: (0..12)
                .map(|i| {
                    let mut t = Table::new(seed.wrapping_add(i));
                    t.no_commission = i >= 6;
                    t
                })
                .collect(),
            table_index: 0,
            joined: [
                true, false, false, false, false, false, false, false, false, false, false, false,
            ],
            selected: Bet::Player,
            chip: 1,
            menu: None,
            chip_menu: None,
            help: false,
            results: ResultView::default(),
            reduced_motion,
            reveal: None,
            message: "b → p → Enter places Player · b adds another bet · Space deals".into(),
            quitting: false,
            menu_requested: false,
            effects: EffectManager::default(),
            motion_area: Rect::default(),
            bet_area: Rect::default(),
            protected_board_areas: vec![],
            free_hand: false,
            replay: None,
            replay_used: false,
            big_road: true,
            submission: None,
            presented_faces: 0,
            chip_cues: BTreeMap::new(),
            card_collection: None,
            undo_books: vec![],
            refusal: None,
            wallet: None,
            hidden: 0,
            payable: None,
            recovery: continuation::Recovery::Ready,
            projected_books: BTreeMap::new(),
        }
    }
    /// Seats this game at the casino's wallet: every shoe's balance becomes a view of the
    /// player's available CHIPS minus the reservations on all twelve shoes, and Space commits
    /// through the economy.
    #[must_use]
    pub fn with_wallet(mut self, wallet: Wallet) -> Self {
        self.wallet = Some(wallet);
        self.recover_baccarat();
        self.sync_balance();
        self
    }
    fn refuse(&mut self, text: String) {
        let text = crate::presentation::restate_amounts(&text);
        self.message.clone_from(&text);
        self.refusal = Some(text);
    }
    fn highlighted_bet(&self) -> Bet {
        match self
            .menu
            .as_ref()
            .and_then(|menu| menu.selected())
            .map(|entry| entry.value)
        {
            Some(MenuTarget::Bet(bet)) => bet,
            Some(MenuTarget::Chip(_) | MenuTarget::Table(_)) | None => self.selected,
        }
    }
    fn highlighted_quote(&self) -> Result<Quote, PreviewError> {
        let bet = self.highlighted_bet();
        let native = self
            .table()
            .quote(bet, CHIPS[self.chip])
            .map_err(|reason| QuoteError::InvalidBook(InvalidBook::Rule(reason)))?;
        self.preview_quote(bet, native.effective)
    }
    pub(super) fn placement_label(&self) -> String {
        self.table()
            .quote(self.highlighted_bet(), CHIPS[self.chip])
            .map_or_else(
                |_| format!("chip {}", super::rules::money(CHIPS[self.chip])),
                |quote| {
                    format!(
                        "adds {} · chip {}",
                        super::rules::money(quote.effective),
                        super::rules::money(CHIPS[self.chip])
                    )
                },
            )
    }
    pub(super) fn quote_rows(&self) -> crate::economy::quote_ui::QuoteRows {
        crate::economy::quote_ui::QuoteRows::new(&self.highlighted_quote(), self.wallet.as_ref())
    }
    pub(super) fn candidate_refusal(&self) -> Option<String> {
        let entry = self.menu.as_ref()?.selected()?;
        if !entry.enabled {
            return None;
        }
        let MenuTarget::Bet(bet) = entry.value else {
            return None;
        };
        let mut candidate = self.table().clone();
        let projected = candidate.quote(bet, CHIPS[self.chip]).and_then(|quote| {
            candidate.place(bet, CHIPS[self.chip])?;
            Ok(quote.total >= quote.minimum)
        });
        if matches!(projected, Ok(false)) {
            return None; // Native composition below the deal minimum remains available.
        }
        let request = projected.and_then(|_| {
            candidate.submit()?;
            Ok(economy::request(
                &candidate.stakes,
                candidate.next_coup_shoe(),
                candidate.no_commission,
            ))
        });
        crate::economy::quote_ui::candidate_refusal(
            self.wallet.as_ref(),
            request,
            &economy::rules(&candidate),
        )
    }
    /// The quote of `bet` at `chip` cents alone on the current shoe, without committing it.
    ///
    /// # Errors
    ///
    /// The game holds no wallet, or the wager fails the table rules or cannot be priced.
    pub fn preview_quote(&self, bet: Bet, chip: i64) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let table = self.table();
        let request =
            economy::request([(&bet, &chip)], table.next_coup_shoe(), table.no_commission);
        Ok(wallet.preview(&request, &economy::rules(table))?)
    }
    /// The quote of the book the current shoe would submit, without committing it.
    ///
    /// # Errors
    ///
    /// The game holds no wallet, the book is empty, or it cannot be priced.
    pub fn preview_book(&self) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let mut candidate = self.table().clone();
        candidate
            .submit()
            .map_err(|error| QuoteError::InvalidBook(InvalidBook::Rule(error)))?;
        let request = economy::request(
            &candidate.stakes,
            candidate.next_coup_shoe(),
            candidate.no_commission,
        );
        Ok(wallet.preview(&request, &economy::rules(&candidate))?)
    }
    pub fn capture_replay(
        fixture: super::capture::CaptureFixture,
        reduced: bool,
    ) -> Result<Self, String> {
        fixture.validate()?;
        let mut a = Self::new(0, reduced);
        a.table_index = fixture.table()?.index();
        a.joined.fill(false);
        a.joined[a.table_index] = true;
        a.table_mut().balance = fixture.initial_balance_cents;
        a.table_mut().round_number = fixture.initial_round_number;
        if let Some(policy) = &fixture.betting_policy {
            a.table_mut().policy = policy.clone();
        }
        if let Some(remaining) = fixture.shoe_cards_before {
            a.table_mut().shoe_remaining = remaining;
        }
        a.sync_balance();
        let initial_chip = fixture.initial_chip()?;
        a.chip = CHIPS
            .iter()
            .position(|c| *c == initial_chip)
            .ok_or("Captured chip denomination unavailable")?;
        a.message = if fixture.schema_version == 1 {
            "CAPTURE REPLAY · b → p → Enter, then Space for recorded cards".into()
        } else {
            "CAPTURE REPLAY · place the recorded wager book, then Space".into()
        };
        a.replay = Some(fixture);
        Ok(a)
    }
    pub fn table(&self) -> &Table {
        &self.tables[self.table_index]
    }
    pub fn table_mut(&mut self) -> &mut Table {
        &mut self.tables[self.table_index]
    }
    pub fn result_rows(&self) -> Vec<ResultRow> {
        self.table()
            .settlements
            .iter()
            .map(|s| ResultRow {
                label: s.bet.name().into(),
                stake: s.stake,
                fee: 0,
                gross: s.gross,
                net: s.net,
                kind: if s.push {
                    ResultKind::Return
                } else if s.gross > 0 {
                    ResultKind::Win
                } else {
                    ResultKind::Loss
                },
                matched_multiplier: None,
            })
            .collect()
    }
    pub fn busy(&self) -> bool {
        self.reveal.is_some()
    }
    /// Return the presentation age only after the last card is public.
    /// This clock does not settle wagers or authorize wallet credit.
    pub fn public_result_age(&self) -> Option<Duration> {
        let reveal = self.reveal.as_ref()?;
        let count = reveal.hand.player.len() + reveal.hand.banker.len();
        if self.revealed_cards() < count {
            return None;
        }
        let boundary = Duration::from_millis(super::timing::public_at(count));
        Some(reveal.elapsed.saturating_sub(boundary))
    }
    /// Public return preview starts only after every card is visible. It never
    /// creates a receipt or credits the wallet before settlement.
    pub fn public_pending_returns(&self) -> Option<Vec<ResultRow>> {
        let reveal = self.reveal.as_ref()?;
        if reveal.settled
            || self.revealed_cards() < reveal.hand.player.len() + reveal.hand.banker.len()
        {
            return None;
        }
        Some(
            self.table()
                .stakes
                .iter()
                .map(|(&bet, &stake)| {
                    let ((numerator, denominator), push) =
                        payout(bet, &reveal.hand, self.table().no_commission);
                    let gross = if numerator > 0 {
                        stake + stake * numerator / denominator
                    } else if push {
                        stake
                    } else {
                        0
                    };
                    ResultRow {
                        label: bet.name().into(),
                        stake,
                        fee: 0,
                        gross,
                        net: gross - stake,
                        kind: if push {
                            ResultKind::Return
                        } else if gross > 0 {
                            ResultKind::Win
                        } else {
                            ResultKind::Loss
                        },
                        matched_multiplier: None,
                    }
                })
                .collect(),
        )
    }
    /// Refreshes every shoe's balance. At a wallet it is the view: available CHIPS minus
    /// every reservation, with the dealt book's stakes already debited and its payment hidden
    /// until the reveal credits it. Standalone, the shoes share the current shoe's balance.
    fn sync_balance(&mut self) {
        let balance = match &self.wallet {
            Some(wallet) => {
                let dealing = self
                    .reveal
                    .as_ref()
                    .is_some_and(|r| !r.settled)
                    .then_some(self.table_index);
                let reserved: i64 = (0..self.tables.len())
                    .filter(|&i| Some(i) != dealing)
                    .map(|i| self.tables[i].active())
                    .sum();
                let hidden = if dealing.is_some() { self.hidden } else { 0 };
                wallet.available().0 - reserved - hidden
            }
            None => self.table().balance,
        };
        for t in &mut self.tables {
            t.balance = balance;
        }
    }
    fn record_edit(&mut self) {
        if self.undo_books.len() >= 128 {
            self.undo_books.remove(0);
        }
        self.undo_books.push((
            self.table().balance,
            self.tables.iter().map(|t| t.stakes.clone()).collect(),
        ));
    }
    fn undo_edit(&mut self) {
        self.chip_cues.clear();
        if let Some((balance, books)) = self.undo_books.pop() {
            for (t, book) in self.tables.iter_mut().zip(books) {
                t.balance = balance;
                t.stakes = book;
            }
            self.submission = None;
        }
    }
    pub fn place(&mut self, bet: Bet) {
        if self.busy() || self.recovery == continuation::Recovery::Required {
            return;
        }
        self.selected = bet;
        let amount = CHIPS[self.chip];
        let quote = self.table().quote(bet, amount);
        if quote.is_ok() {
            self.record_edit();
        }
        let result = quote.and_then(|quote| {
            self.table_mut().place(bet, amount)?;
            Ok(quote)
        });
        let accepted = result.is_ok();
        self.placement_message(bet, result);
        self.sync_balance();
        if accepted {
            self.cue_chip(bet);
        }
    }
    fn placement_message(
        &mut self,
        bet: Bet,
        result: Result<super::rules::PlacementQuote, String>,
    ) {
        self.message = match result {
            Ok(q) => {
                self.submission = None;
                if q.effective != q.requested {
                    format!(
                        "Requested {} · reserved {} · {}{}",
                        super::rules::money(q.requested),
                        super::rules::money(q.effective),
                        bet.name(),
                        if q.total < q.minimum {
                            " · preview only"
                        } else {
                            ""
                        }
                    )
                } else if q.total < q.minimum {
                    format!(
                        "{} {} preview · minimum {} at Deal",
                        bet.name(),
                        super::rules::money(q.total),
                        super::rules::money(q.minimum)
                    )
                } else {
                    format!(
                        "{} +{} · active {} · b add another bet · Space deal",
                        bet.name(),
                        super::rules::money(q.effective),
                        super::rules::money(self.table().active())
                    )
                }
            }
            Err(e) => e,
        };
    }

    fn cue_chip(&mut self, bet: Bet) {
        if !self.reduced_motion {
            self.chip_cues.insert(
                (self.table_index, bet),
                fx::fade_from_fg(crate::presentation::WHITE, (250, Interpolation::SineOut)),
            );
        }
    }
    fn cue_increases(&mut self, before: &BTreeMap<Bet, i64>) {
        let increased = self
            .table()
            .stakes
            .iter()
            .filter_map(|(&bet, &stake)| {
                (stake > before.get(&bet).copied().unwrap_or(0)).then_some(bet)
            })
            .collect::<Vec<_>>();
        for bet in increased {
            self.cue_chip(bet);
        }
    }
    /// Space (or `f` for a free hand): readies the coup (reshuffling before the quote), then
    /// at a wallet validates, quotes, accepts, deals, settles and finalizes the submitted book
    /// in this call. The reveal only projects.
    pub fn start_deal(&mut self, free: bool) {
        self.sync_balance();
        if self.retry_baccarat() || self.busy() {
            return;
        }
        if !free && self.table().active() == 0 {
            self.message = "Place a bet before dealing; f deals a free hand.".into();
            return;
        }
        if free && self.table().active() != 0 {
            self.message = "Remove active bets before a free hand.".into();
            return;
        }
        let dealt = if self.replay.is_some() {
            self.replay_hand(free)
        } else {
            self.live_hand(free)
        };
        let Some(hand) = dealt else {
            return;
        };
        self.free_hand = free;
        self.chip_cues.clear();
        self.presented_faces = 0;
        self.reveal = Some(Reveal {
            hand,
            elapsed: Duration::ZERO,
            settled: false,
        });
        self.card_collection = None;
        self.message = "Dealing · betting locked until settlement".into();
        self.sync_balance();
        if !self.reduced_motion {
            self.effects.add_unique_effect(
                "deal",
                fx::sweep_in(Motion::LeftToRight, 5, 1, BG, (420, Interpolation::QuadOut))
                    .with_area(self.motion_area),
            );
        }
        if self.reduced_motion {
            self.finish();
        }
    }
    /// The captured hand, when the book, configuration and shoe match the capture; draws no
    /// chance and emits nothing.
    fn replay_hand(&mut self, free: bool) -> Option<Hand> {
        let f = self.replay.as_ref()?;
        if self.replay_used {
            self.message = "Capture replay complete; rebet and undo remain available".into();
            return None;
        }
        if free
            || f.preview_book().ok().as_ref() != Some(&self.table().stakes)
            || f.table().ok().map(|table| table.index()) != Some(self.table_index)
            || f.table().ok().map(|table| table.no_commission()) != Some(self.table().no_commission)
            || f.betting_policy
                .as_ref()
                .is_some_and(|policy| policy != &self.table().policy)
            || self.table().balance != f.after_place.balance_cents
        {
            self.message = "Replay requires the original wager book, configuration and shoe".into();
            return None;
        }
        let hand = f.hand.clone();
        self.submit_locally()?;
        self.replay_used = true;
        Some(hand)
    }
    /// Applies the submission pass to the current shoe without a wallet.
    fn submit_locally(&mut self) -> Option<()> {
        match self.table_mut().submit() {
            Ok(submission) => {
                self.submission = Some((self.table_index, submission));
                self.sync_balance();
                Some(())
            }
            Err(error) => {
                self.message = error;
                None
            }
        }
    }
    /// Readies the coup, then deals it: free, standalone, or committed through the wallet.
    fn live_hand(&mut self, free: bool) -> Option<Hand> {
        if let Some(wallet) = self.wallet.clone() {
            return if free {
                self.durable_free(&wallet)
            } else {
                self.durable_paid(&wallet)
            };
        }
        let coup = match self.table_mut().prepare_coup() {
            Ok(coup) => coup,
            Err(error) => {
                self.message = error;
                return None;
            }
        };
        if free {
            self.submission = None;
            return Some(self.table_mut().deal_coup(coup));
        }
        self.submit_locally()?;
        Some(self.table_mut().deal_coup(coup))
    }
    fn credit_reveal(&mut self) {
        let Some(reveal) = self.reveal.as_mut().filter(|r| !r.settled) else {
            return;
        };
        reveal.settled = true;
        let hand = reveal.hand.clone();
        if let Some(remaining) = self.replay.as_ref().and_then(|f| f.shoe_cards_after) {
            self.table_mut().shoe_remaining = remaining;
            self.table_mut().cards_dealt += hand.player.len() + hand.banker.len();
        }
        self.table_mut().settle(hand);
        self.hidden = 0;
        self.sync_balance();
        self.undo_books.clear();
    }

    /// Public geometry only; its completion never authorizes wallet credit.
    pub fn card_collection_progress(&self) -> Option<f32> {
        self.card_collection.as_ref().map(|m| m.progress())
    }

    pub fn cards_collected(&self) -> bool {
        if let Some(reveal) = &self.reveal {
            let cards = reveal.hand.player.len() + reveal.hand.banker.len();
            return super::timing::collection_at(cards).is_some_and(|start| {
                reveal.elapsed >= Duration::from_millis(start + super::timing::COLLECTION_MS)
            });
        }
        self.table()
            .history
            .last()
            .is_some_and(|h| h.player.len() + h.banker.len() == 5)
    }

    pub fn credit_visible(&self) -> bool {
        self.reveal.as_ref().is_some_and(|r| r.settled)
    }

    pub fn finish(&mut self) {
        self.credit_reveal();
        if self.reveal.take().is_some() {
            self.effects = EffectManager::default();
            if let Some(mut collection) = self.card_collection.take() {
                collection.cancel();
            }
            let gross: i64 = self.table().settlements.iter().map(|s| s.gross).sum();
            let net: i64 = self.table().settlements.iter().map(|s| s.net).sum();
            self.message = format!(
                "{} · returned {} · net {} · betting restored",
                self.table()
                    .history
                    .last()
                    .map(|h| format!("{:?}", h.winner).to_uppercase())
                    .unwrap_or_else(|| "RESULT".into()),
                super::rules::money(gross),
                super::rules::money(net)
            );
            if let Some(text) = self.payable.as_ref().map(Payable::text) {
                self.refuse(text);
            }
            if !self.reduced_motion {
                self.effects.add_unique_effect(
                    "settlement",
                    fx::fade_from_fg(GOLD, (600, Interpolation::SineOut))
                        .with_area(self.motion_area),
                );
            }
        }
    }
    pub fn visible_hand(&self) -> Option<&Hand> {
        self.reveal
            .as_ref()
            .map(|r| &r.hand)
            .or_else(|| self.table().history.last())
    }
    pub fn submission_status(&self) -> Option<String> {
        let (table, s) = self.submission.as_ref()?;
        if *table != self.table_index || s.changes.is_empty() {
            return None;
        }
        let mut targets = s
            .changes
            .iter()
            .take(2)
            .map(|(bet, _, _)| bet.name())
            .collect::<Vec<_>>()
            .join("/");
        if s.changes.len() > 2 {
            targets.push_str(&format!(" +{}", s.changes.len() - 2));
        }
        Some(format!(
            "Deal {} → {} · refund {} · {}",
            super::rules::money(s.preview),
            super::rules::money(s.submitted),
            super::rules::money(s.refund),
            targets
        ))
    }
    pub fn dealt_cards(&self) -> usize {
        self.reveal.as_ref().map_or(6, |r| {
            (0..r.hand.player.len() + r.hand.banker.len())
                .take_while(|&order| {
                    r.elapsed.as_millis() >= super::timing::arrival_at(order).into()
                })
                .count()
        })
    }
    pub fn revealed_cards(&self) -> usize {
        self.reveal.as_ref().map_or(6, |r| {
            (0..r.hand.player.len() + r.hand.banker.len())
                .take_while(|&order| r.elapsed.as_millis() >= super::timing::face_at(order).into())
                .count()
        })
    }
    fn open_bets(&mut self) {
        let entries = Bet::ALL
            .into_iter()
            .filter(|b| *b != Bet::SuperSix || self.table().no_commission)
            .map(|bet| {
                let quote = self.table().quote(bet, CHIPS[self.chip]);
                let preview = quote.as_ref().ok().map_or(String::new(), |q| {
                    if q.effective != q.requested {
                        format!(
                            " · +{} of {}",
                            super::rules::money(q.effective),
                            super::rules::money(q.requested)
                        )
                    } else if q.total < q.minimum {
                        format!(
                            " · +{} preview · min {}",
                            super::rules::money(q.effective),
                            super::rules::money(q.minimum)
                        )
                    } else {
                        String::new()
                    }
                });
                let e = MenuEntry::new(
                    MenuTarget::Bet(bet),
                    format!(
                        "{}{} · {} reserved · {}",
                        bet.name(),
                        preview,
                        super::rules::money(self.table().stakes.get(&bet).copied().unwrap_or(0)),
                        if bet == Bet::Banker && self.table().no_commission {
                            "1:1 · six pays 1:2"
                        } else {
                            bet.ratio()
                        }
                    ),
                    bet.mnemonic(),
                );
                if self.busy() {
                    e.disabled("Hand is resolving")
                } else if let Err(reason) = quote {
                    e.disabled(reason)
                } else {
                    e
                }
            })
            .collect();
        let index = Bet::ALL
            .iter()
            .filter(|b| **b != Bet::SuperSix || self.table().no_commission)
            .position(|b| *b == self.selected)
            .unwrap_or(0);
        self.menu = Some(KeyboardMenu::new(entries).with_selected_index(index));
    }
    fn open_chips(&mut self) {
        self.chip_menu = Some(crate::navigation::chip_menu_at(self.chip));
    }
    fn open_tables(&mut self) {
        let base = if self.table_index >= 6 { 6 } else { 0 };
        self.menu = Some(
            KeyboardMenu::new(
                (base..base + 6)
                    .map(|i| {
                        MenuEntry::new(
                            MenuTarget::Table(i),
                            format!(
                                "Table {} · {}",
                                (b'A' + i as u8) as char,
                                if self.tables[i].no_commission {
                                    "No Commission"
                                } else {
                                    "Commission"
                                }
                            ),
                            ((b'a' + i as u8) as char).to_string(),
                        )
                    })
                    .collect(),
            )
            .with_selected_index(self.table_index - base),
        );
    }
    pub fn handle_key(&mut self, key: KeyEvent) {
        self.sync_balance();
        if self.quote_inspector.handle(key) {
            return;
        }
        self.route_key(key);
        self.sync_balance();
    }
    fn select_menu_target(&mut self, target: MenuTarget) {
        match target {
            MenuTarget::Bet(b) => self.place(b),
            MenuTarget::Chip(i) => self.chip = i,
            MenuTarget::Table(i) => {
                if !self.busy() {
                    self.table_index = i;
                    self.joined[i] = true;
                }
            }
        }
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
            MenuAction::Highlight(MenuTarget::Bet(b)) => self.selected = b,
            MenuAction::Select(target) => {
                self.menu = None;
                self.select_menu_target(target);
            }
            MenuAction::Cancel => self.menu = None,
            _ => {}
        }
        true
    }
    fn route_key(&mut self, key: KeyEvent) {
        let key = if self.menu.is_none() && self.chip_menu.is_none() && !self.help {
            crate::navigation::normalize_navigation_key(key)
        } else {
            key
        };
        if key.kind == KeyEventKind::Release
            || (key.kind == KeyEventKind::Repeat
                && !((self.menu.is_some() || self.chip_menu.is_some())
                    && key.modifiers.is_empty()
                    && matches!(key.code, KeyCode::Char('h' | 'j' | 'k' | 'l')))
                && !matches!(
                    key.code,
                    KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down
                ))
        {
            return;
        }
        if key.code == KeyCode::Char('q')
            || (key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c'))
        {
            self.quitting = true;
            return;
        }
        let count = self.table().settlements.len();
        if self.results.handle(key, count) {
            return;
        }
        if let Some(menu) = self.chip_menu.as_mut() {
            match menu.handle(key) {
                MenuAction::Select(i) => {
                    self.chip = i;
                    self.chip_menu = None;
                }
                MenuAction::Cancel => self.chip_menu = None,
                _ => {}
            }
            return;
        }
        if self.handle_bet_menu(key) {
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
        if self.handle_recovery_or_reveal(key) {
            return;
        }
        match key.code {
            KeyCode::Char('v') if key.kind != KeyEventKind::Repeat => self.results.open(),
            KeyCode::Esc => self.menu_requested = true,
            KeyCode::Char('b') => self.open_bets(),
            KeyCode::Char('i') => self.open_chips(),
            KeyCode::Char('t') => self.open_tables(),
            KeyCode::Char('1'..='7') => {
                if let KeyCode::Char(c) = key.code {
                    self.chip = (c as usize) - ('1' as usize);
                }
            }
            KeyCode::Enter => self.place(self.selected),
            KeyCode::Char(' ') => self.start_deal(false),
            KeyCode::Char('f') => self.start_deal(true),
            KeyCode::Backspace => {
                self.chip_cues.clear();
                let b = self.selected;
                let c = CHIPS[self.chip];
                if self.table().stakes.get(&b).copied().unwrap_or(0) > 0 {
                    self.record_edit();
                }
                if let Err(error) = self.table_mut().remove(b, c) {
                    self.undo_books.pop();
                    self.message = error;
                } else {
                    self.submission = None;
                }
            }
            KeyCode::Char('u') => self.undo_edit(),
            KeyCode::Char('x') => {
                self.chip_cues.clear();
                if self.table().active() > 0 {
                    self.record_edit();
                }
                self.table_mut().clear();
                self.submission = None;
            }
            KeyCode::Char('d') => {
                let before = self.table().active();
                let before_book = self.table().stakes.clone();
                self.record_edit();
                self.message = match self.table_mut().double() {
                    Ok(()) => {
                        self.submission = None;
                        format!(
                            "Double · added {} of requested {}",
                            super::rules::money(self.table().active() - before),
                            super::rules::money(before)
                        )
                    }
                    Err(e) => {
                        self.undo_books.pop();
                        e
                    }
                };
                self.cue_increases(&before_book);
            }
            KeyCode::Char('r') => {
                let before_book = self.table().stakes.clone();
                if !self.undo_books.is_empty() {
                    self.message = "Undo or finish the current edits before repeating".into();
                    return;
                }
                self.record_edit();
                self.message = match self.table_mut().repeat() {
                    Ok(()) => {
                        self.submission = None;
                        "Previous preview wagers repeated".into()
                    }
                    Err(e) => {
                        self.undo_books.pop();
                        e
                    }
                };
                self.cue_increases(&before_book);
            }
            KeyCode::Char('c') => {
                if self.tables.iter().all(|t| t.active() == 0) {
                    self.table_index = if self.table_index >= 6 {
                        self.table_index - 6
                    } else {
                        self.table_index + 6
                    };
                    self.joined[self.table_index] = true;
                    if !self.table().no_commission && self.selected == Bet::SuperSix {
                        self.selected = Bet::Banker;
                    }
                    self.message = "Switched local Commission A–F / No Commission G–L shoes".into();
                } else {
                    self.message = "Clear wagers before switching commission tables".into();
                }
            }
            KeyCode::Char('o') => self.big_road = !self.big_road,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Left | KeyCode::Up | KeyCode::Right | KeyCode::Down | KeyCode::Tab => {
                let available = Bet::ALL
                    .into_iter()
                    .filter(|b| *b != Bet::SuperSix || self.table().no_commission)
                    .collect::<Vec<_>>();
                let i = available
                    .iter()
                    .position(|b| *b == self.selected)
                    .unwrap_or(0);
                let delta = if matches!(key.code, KeyCode::Left | KeyCode::Up) {
                    available.len() - 1
                } else {
                    1
                };
                self.selected = available[(i + delta) % available.len()];
            }
            _ => {}
        }
        self.sync_balance();
    }
}
impl TerminalGame for App {
    fn tick(&mut self, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            return;
        }
        if let Some(reveal) = &mut self.reveal {
            reveal.elapsed += elapsed;
            let cards = reveal.hand.player.len() + reveal.hand.banker.len();
            if let Some(start) = super::timing::collection_at(cards) {
                let start = Duration::from_millis(start);
                if reveal.elapsed >= start {
                    let cue = self.card_collection.get_or_insert_with(|| {
                        crate::rendering::Motion::new(
                            Duration::from_millis(super::timing::COLLECTION_MS),
                            Interpolation::SineOut,
                        )
                    });
                    cue.advance_to(reveal.elapsed.saturating_sub(start));
                }
            }
            let credit = reveal.elapsed >= Duration::from_millis(super::timing::credited_at(cards));
            let ready = reveal.elapsed >= Duration::from_millis(super::timing::restored_at(cards));
            if credit {
                self.credit_reveal();
            }
            if ready {
                self.finish();
            }
        }
        self.sync_balance();
    }
    fn render(&mut self, frame: &mut Frame, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            let preview = self.highlighted_quote();
            self.quote_inspector.render_table(
                frame,
                &preview,
                self.wallet.as_ref(),
                &economy::rules(self.table()),
            );
            return;
        }
        self.sync_balance();
        ui::render_with_elapsed(frame, self, elapsed);
        let area = frame.area();
        // Broad card effects must not erase the exact reserved wager or
        // recolor a public winner banner. Preserve the already-rendered cells,
        // including their target-local cue projection; no effect advances twice.
        let mut protected_cells = vec![];
        for rect in &self.protected_board_areas {
            let rect = rect.intersection(area);
            for y in rect.y..rect.bottom() {
                for x in rect.x..rect.right() {
                    protected_cells.push((x, y, frame.buffer_mut()[(x, y)].clone()));
                }
            }
        }
        self.effects
            .process_effects(elapsed.into(), frame.buffer_mut(), area);
        for (x, y, cell) in protected_cells {
            frame.buffer_mut()[(x, y)] = cell;
        }
        if self.results.open {
            let context = format!(
                "BACCARAT · TABLE {} · {}",
                (b'A' + self.table_index as u8) as char,
                if self.table().no_commission {
                    "No Commission"
                } else {
                    "Commission"
                }
            );
            crate::results::render_overlay(
                frame,
                self.table().completed,
                &self.result_rows(),
                self.results.selected,
                &context,
            );
        }
    }
    fn key(&mut self, key: KeyEvent) {
        self.handle_key(key)
    }
    fn presentation_paused(&self) -> bool {
        self.quote_inspector.is_open()
    }
    fn mouse(&mut self, _mouse: MouseEvent) {}
    fn resized(&mut self) {
        self.protected_board_areas.clear();
        self.chip_cues.clear();
        self.results.clear_effects();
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
