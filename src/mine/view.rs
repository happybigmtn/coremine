//! The keyboard Mine view: the wallet, its COREMINE balance and the worker's state, with
//! Start, Resume, Stop and Status as a shared keyboard menu (mnemonic, then Enter).
use super::{amount, Mine, MineCommand, WorkerReport, WorkerState};
use crate::{
    navigation::{render_menu, KeyboardMenu, MenuAction, MenuEntry},
    presentation::{panel, BG, GOLD, MUTED, RED, WHITE},
};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
    Frame,
};
use std::time::Duration;

/// How often an open view reads the worker's status and the wallet's balance.
const READ_EVERY: Duration = Duration::from_secs(5);
const TITLE: &str = "COREMINE · MINE · F7 or Esc closes";
const LABEL: usize = 10;

pub struct MineView {
    mine: Option<Mine>,
    unavailable: String,
    menu: KeyboardMenu<MineCommand>,
    since_read: Duration,
    refusal: Option<String>,
}

impl MineView {
    #[must_use]
    pub fn new(mine: Mine) -> Self {
        Self::build(Some(mine), String::new())
    }

    /// A view with no worker to drive, saying why.
    #[must_use]
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::build(None, reason.into())
    }

    fn build(mine: Option<Mine>, unavailable: String) -> Self {
        let mut view = Self {
            mine,
            unavailable,
            menu: KeyboardMenu::new(Vec::new()),
            since_read: Duration::ZERO,
            refusal: None,
        };
        view.menu = view.build_menu(0);
        view
    }

    /// The view was opened: read the worker and the balance now.
    pub fn opened(&mut self) {
        self.since_read = Duration::ZERO;
        self.read();
    }

    /// Requests a `status` read; a refusal (the run cannot be routed) is shown.
    fn read(&mut self) {
        let Some(mine) = &mut self.mine else { return };
        if let Err(refusal) = mine.request(MineCommand::Status) {
            self.refusal = Some(format!(
                "{}: {} · {}",
                MineCommand::Status.action(),
                refusal.reason,
                refusal.detail
            ));
        }
    }

    /// Collects finished commands; while `visible`, reads again every few seconds.
    pub fn tick(&mut self, elapsed: Duration, visible: bool) {
        let Some(mine) = &mut self.mine else { return };
        mine.poll();
        if visible {
            self.since_read += elapsed;
            if self.since_read >= READ_EVERY {
                self.since_read = Duration::ZERO;
                self.read();
            }
        }
        self.refresh_menu();
    }

    /// Rebuilds the menu's eligibility from the worker's state, keeping the highlight, and
    /// the typed shortcut while nothing changed.
    fn refresh_menu(&mut self) {
        let menu = self.build_menu(self.menu.selected_index().unwrap_or(0));
        let gates = |menu: &KeyboardMenu<MineCommand>| -> Vec<Option<String>> {
            menu.entries()
                .iter()
                .map(|e| e.disabled_reason.clone())
                .collect()
        };
        if gates(&menu) != gates(&self.menu) {
            self.menu = menu;
        }
    }

    /// Handles a key; false when the view asks to close.
    pub fn key(&mut self, key: KeyEvent) -> bool {
        if matches!(key.code, KeyCode::Esc | KeyCode::F(7)) {
            return false;
        }
        if let (MenuAction::Select(command), Some(mine)) = (self.menu.handle(key), &mut self.mine) {
            self.refusal = mine.request(command).err().map(|refusal| {
                format!(
                    "{}: {} · {}",
                    command.action(),
                    refusal.reason,
                    refusal.detail
                )
            });
            self.refresh_menu();
        }
        true
    }

    fn build_menu(&self, selected: usize) -> KeyboardMenu<MineCommand> {
        let Some(mine) = &self.mine else {
            return KeyboardMenu::new(Vec::new());
        };
        let running = mine.started_alive()
            || mine
                .status()
                .is_some_and(|status| status.state == WorkerState::Running);
        let stopping = mine.pending() == Some(MineCommand::Stop);
        let gate = |entry: MenuEntry<MineCommand>| {
            if stopping {
                entry.disabled("A stop is running")
            } else if running {
                entry.disabled("The worker is running; Stop ends it")
            } else {
                entry
            }
        };
        let no_state = mine
            .status()
            .is_some_and(|status| status.reason.as_deref() == Some("no_worker_state"));
        let resume = MenuEntry::new(MineCommand::Resume, "Resume mining where it stopped", "r");
        KeyboardMenu::new(vec![
            gate(MenuEntry::new(
                MineCommand::Start,
                "Start mining to this wallet",
                "s",
            )),
            if no_state && !running && !stopping {
                resume.disabled("No worker state yet; Start creates it")
            } else {
                gate(resume)
            },
            MenuEntry::new(MineCommand::Stop, "Stop the worker", "x"),
            MenuEntry::new(MineCommand::Status, "Read the worker's status now", "t"),
        ])
        .with_selected_index(selected)
    }

    pub fn render(&self, frame: &mut Frame, area: Rect) {
        frame.render_widget(Block::default().style(Style::default().bg(BG)), area);
        if area.width < 8 || area.height < 4 {
            return;
        }
        let lines = self.mine.as_ref().map_or_else(
            || {
                vec![
                    Line::from(self.unavailable.clone()).style(Style::default().fg(WHITE)),
                    Line::from(""),
                    Line::from("Start the terminal with --mine FILE, a mine profile naming the")
                        .style(Style::default().fg(MUTED)),
                    Line::from("pinned Coremine checkout, the worker config and your wallet.")
                        .style(Style::default().fg(MUTED)),
                ]
            },
            |mine| self.lines(mine),
        );
        let info = u16::try_from(lines.len()).unwrap_or(u16::MAX);
        let menu_height = if self.mine.is_some() {
            u16::try_from(self.menu.entries().len()).unwrap_or(0) + 5
        } else {
            0
        };
        let width = area.width.min(96);
        let height = area.height.min(info + menu_height + 2);
        let rect = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        frame.render_widget(Clear, rect);
        let block = panel(TITLE);
        let inner = block.inner(rect);
        frame.render_widget(block, rect);
        let info = info.min(inner.height);
        frame.render_widget(
            Paragraph::new(lines),
            Rect::new(inner.x, inner.y, inner.width, info),
        );
        let rest = inner.height.saturating_sub(info);
        if self.mine.is_some() && rest > 0 {
            render_menu(
                frame,
                Rect::new(inner.x, inner.y + info, inner.width, rest),
                "WORKER",
                &self.menu,
            );
        }
    }

    fn lines(&self, mine: &Mine) -> Vec<Line<'static>> {
        let symbol = mine.profile().symbol.clone();
        let row = |label: &str, value: String, color| {
            Line::from(vec![
                Span::styled(format!("{label:<LABEL$}"), Style::default().fg(MUTED)),
                Span::styled(value, Style::default().fg(color)),
            ])
        };
        let balance = match mine.balance() {
            None => row("Balance", "reading…".to_owned(), MUTED),
            Some(Ok(balance)) => Line::from(vec![
                Span::styled(format!("{:<LABEL$}", "Balance"), Style::default().fg(MUTED)),
                Span::styled(
                    amount(balance.atomic, balance.decimals, &symbol),
                    Style::default().fg(GOLD).add_modifier(Modifier::BOLD),
                ),
                Span::styled(" · finalized", Style::default().fg(MUTED)),
            ]),
            Some(Err(detail)) => row("Balance", format!("unavailable · {detail}"), RED),
        };
        let status = mine.status();
        let mut lines = vec![
            row("Wallet", mine.profile().wallet.clone(), WHITE),
            balance,
            row("Worker", worker_line(mine), WHITE),
            row("Layout", layout_line(mine), MUTED),
        ];
        if let Some(status) = status.filter(|s| s.epochs_collected.is_some()) {
            let decimals = mine
                .balance()
                .and_then(|b| b.as_ref().ok())
                .map_or(6, |b| b.decimals);
            let mined = status.reward_tokens.map_or_else(
                || "unavailable".to_owned(),
                |tokens| amount(tokens, decimals, &symbol),
            );
            lines.push(row(
                "Epochs",
                format!(
                    "{} collected · {} expired · mined {mined}",
                    status.epochs_collected.unwrap_or(0),
                    status.epochs_expired.unwrap_or(0)
                ),
                WHITE,
            ));
        }
        if let Some(lamports) = status.and_then(|s| s.budget_left_lamports) {
            let funded = match status.and_then(|s| s.new_epoch_funded) {
                Some(true) => " · next epoch funded",
                Some(false) => " · next epoch not funded",
                None => "",
            };
            lines.push(row(
                "Fees",
                format!("{} left{funded}", amount(lamports, 9, "SOL")),
                WHITE,
            ));
        }
        if let Some(refusal) = &self.refusal {
            lines.push(row("Refused", refusal.clone(), RED));
        } else if let Some((command, report)) = mine.latest() {
            lines.push(row("Last", outcome(command.action(), report), WHITE));
        }
        let (tag, commit) = mine.pinned();
        lines.push(row(
            "Pinned",
            format!("Coremine {tag} · {}", &commit[..commit.len().min(9)]),
            MUTED,
        ));
        lines.push(
            Line::from("Keys stay with the worker: only its preflight reads them.")
                .style(Style::default().fg(MUTED)),
        );
        lines.push(
            Line::from("A started worker keeps mining after you quit; Stop ends it.")
                .style(Style::default().fg(MUTED)),
        );
        lines
    }
}

fn worker_line(mine: &Mine) -> String {
    if mine.pending() == Some(MineCommand::Stop) {
        return "stopping…".to_owned();
    }
    match mine.status() {
        Some(status) if status.state == WorkerState::Running => {
            status.current_epoch.as_ref().map_or_else(
                || "running".to_owned(),
                |epoch| format!("running · epoch {epoch}"),
            )
        }
        _ if mine.started_alive() => "starting…".to_owned(),
        None => "reading…".to_owned(),
        Some(status) if status.reason.as_deref() == Some("no_worker_state") => {
            "not started".to_owned()
        }
        Some(status) => outcome_words(status),
    }
}

/// The layout the run's commands go to, and the profile's when a recorded run differs.
fn layout_line(mine: &Mine) -> String {
    let selected = mine.profile().layout;
    match mine.run_layout() {
        Some(run) if run != selected => format!(
            "{} (this run's) · profile selects {}",
            run.word(),
            selected.word()
        ),
        _ => selected.word().to_owned(),
    }
}

fn outcome_words(report: &WorkerReport) -> String {
    let mut words = report.state.word().to_owned();
    if let Some(reason) = &report.reason {
        words.push_str(" · ");
        words.push_str(reason);
    }
    words
}

fn outcome(action: &str, report: &WorkerReport) -> String {
    let mut words = format!("{action}: {}", outcome_words(report));
    if let Some(detail) = &report.detail {
        words.push_str(" · ");
        words.push_str(detail);
    }
    words
}
