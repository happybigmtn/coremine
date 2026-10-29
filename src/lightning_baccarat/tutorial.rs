//! Inert worked illustrations from retained ordinary demo receipts.
use crate::presentation::{figure, panel, text, BG, FELT, GOLD, MUTED, WHITE};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Style, Stylize},
    widgets::{
        canvas::{Canvas, Circle, Line},
        Block, Paragraph, Wrap,
    },
    Frame,
};
use std::time::Duration;

#[derive(Clone, Copy)]
enum Page {
    Cost,
    Select,
    Win,
    Lose,
}

pub enum GuideAction {
    Stay,
    Close,
    Notes,
}

/// The guide owns only its page and illustration clock, never a live table.
pub struct Guide {
    page: Page,
    elapsed: Duration,
}

impl Default for Guide {
    fn default() -> Self {
        Self {
            page: Page::Cost,
            elapsed: Duration::ZERO,
        }
    }
}

impl Guide {
    pub fn tick(&mut self, elapsed: Duration) {
        self.elapsed = (self.elapsed + elapsed).min(Duration::from_millis(1400));
    }

    pub fn handle(&mut self, key: KeyEvent) -> GuideAction {
        if key.kind != KeyEventKind::Press
            || key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return GuideAction::Stay;
        }
        let page = match key.code {
            KeyCode::Esc => return GuideAction::Close,
            KeyCode::Char('e') => return GuideAction::Notes,
            KeyCode::Char('r' | '?') => Page::Cost,
            KeyCode::Enter | KeyCode::Char(' ' | 'j' | 'l') | KeyCode::Right | KeyCode::Down => {
                match self.page {
                    Page::Cost => Page::Select,
                    Page::Select => Page::Win,
                    Page::Win => Page::Lose,
                    Page::Lose => return GuideAction::Close,
                }
            }
            KeyCode::Backspace | KeyCode::Char('h' | 'k') | KeyCode::Left | KeyCode::Up => {
                match self.page {
                    Page::Cost | Page::Select => Page::Cost,
                    Page::Win => Page::Select,
                    Page::Lose => Page::Win,
                }
            }
            _ => return GuideAction::Stay,
        };
        self.page = page;
        self.elapsed = Duration::ZERO;
        GuideAction::Stay
    }

    pub fn render(&self, frame: &mut Frame, reduced_motion: bool) {
        let area = frame.area();
        frame.render_widget(Block::default().style(Style::default().bg(BG)), area);
        if area.width < 64 || area.height < 22 {
            frame.render_widget(
                text(
                    "LIGHTNING GUIDE · resize to 64×22\nEsc skip · ? replay",
                    GOLD,
                ),
                area,
            );
            return;
        }
        let width = area.width.saturating_sub(2).min(94);
        let height = area.height.saturating_sub(2).min(27);
        let area = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let block = panel("LIGHTNING BACCARAT · HOW IT WORKS");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let rows = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(7),
            Constraint::Length(6),
            Constraint::Length(2),
        ])
        .split(inner);
        let (number, title, copy) = self.content();
        let context = match self.page {
            Page::Cost => format!("AUTHORED {}", super::rules::MODEL.id),
            Page::Select | Page::Win | Page::Lose => {
                "Worked examples · your hand stays paused".into()
            }
        };
        frame.render_widget(
            text(format!("{number} / 4   {title}\n{context}"), GOLD),
            rows[0],
        );
        let progress = if reduced_motion {
            1.0
        } else {
            (self.elapsed.as_secs_f64() / 0.7).min(1.0)
        };
        self.scene(frame, rows[1], progress);
        frame.render_widget(text(copy, WHITE).wrap(Wrap { trim: true }), rows[2]);
        frame.render_widget(
            text(
                "Space/Enter next · ←/h back · Esc skip\n? replay · e evidence notes · q quit",
                MUTED,
            ),
            rows[3],
        );
    }

    fn content(&self) -> (usize, &'static str, &'static str) {
        match self.page {
            Page::Cost => (1, "EVERY TARGET ADDS A 20% FEE",
                "One 1 chip pays 1 CMLOC stake + 0.20 CMLOC mandatory fee.\nFive 1 targets cost 5 stake + 1 fee = 6 CMLOC.\nPlayer, Banker, Tie and both Pairs can share a book.\nb, target mnemonic, Enter places; Space commits."),
            Page::Select => (2, "SELECTED CARDS BELONG TO THIS ROUND",
                "This recorded round selected four card identities.\nA match needs the same rank AND suit.\nK♣ carries 8×; it raises Banker's potential when dealt.\nPotential is not payment. New rounds select anew."),
            Page::Win => (3, "THE WINNING BANKER RETURNED 8.95 CMLOC",
                "Recorded Banker won with K♣ at 8×.\n8 profit + 0.95 returned principal = 8.95 CMLOC.\nBanker net: 8.95 − 1 stake − 0.20 fee = +7.75 CMLOC.\nOther four 1 wagers lost: whole-book net +2.95 CMLOC.\nWallet (CMLOC): 995.95 → 989.95 paid → 998.90 settled."),
            Page::Lose => (4, "A LOSING MATCH STILL RETURNS ZERO",
                "Separate round: A♠3× and Q♠4× gave Player 12×.\nPlayer lost. Its matched wager returned 0 CMLOC.\nUnmatched Banker won and returned 1.95 CMLOC.\nWhole-book net: 1.95 − 6 paid = −4.05 CMLOC.\nThese are inert recorded examples. ? replays."),
        }
    }

    fn scene(&self, frame: &mut Frame, area: Rect, progress: f64) {
        frame.render_widget(Block::default().style(Style::default().bg(FELT)), area);
        let row = Rect::new(area.x, area.y, area.width, 6.min(area.height));
        let positions = Layout::horizontal([Constraint::Ratio(1, 3); 3]).split(row);
        let shift = ((1.0 - progress).powi(2) * 3.0).round() as u16;
        match self.page {
            Page::Cost => {
                chip(frame, positions[0], ("STAKE", 100), WHITE, shift);
                chip(frame, positions[1], ("20% FEE", 20), GOLD, shift);
                chip(frame, positions[2], ("PAID", 120), GOLD, 0);
                operators(frame, row, "+", "=");
            }
            Page::Select => {
                let columns = Layout::horizontal([Constraint::Ratio(1, 4); 4]).split(row);
                for (i, (rank, suit, multiplier)) in [(8, 3, 3), (13, 3, 8), (6, 1, 3), (1, 3, 3)]
                    .into_iter()
                    .enumerate()
                {
                    crate::lightning_baccarat::ui::selection_card(
                        frame,
                        columns[i],
                        (crate::baccarat::rules::Card { rank, suit }, multiplier),
                        "SELECTED",
                        None,
                    );
                }
            }
            Page::Win => {
                crate::lightning_baccarat::ui::selection_card(
                    frame,
                    positions[0],
                    (crate::baccarat::rules::Card { rank: 13, suit: 3 }, 8),
                    "B WIN",
                    None,
                );
                lightning(frame, positions[1], progress);
                token(
                    frame,
                    positions[2],
                    "ACTUAL RETURN",
                    "8.95 CMLOC",
                    "net +7.75 CMLOC",
                );
            }
            Page::Lose => {
                for (i, (rank, multiplier)) in [(1, 3), (12, 4)].into_iter().enumerate() {
                    crate::lightning_baccarat::ui::selection_card(
                        frame,
                        positions[i],
                        (crate::baccarat::rules::Card { rank, suit: 0 }, multiplier),
                        "P LOST",
                        None,
                    );
                }
                token(
                    frame,
                    positions[2],
                    "12× POTENTIAL",
                    "0 CMLOC",
                    "Player lost",
                );
            }
        }
    }
}

fn chip(
    frame: &mut Frame,
    area: Rect,
    (label, amount): (&str, i64),
    color: ratatui::style::Color,
    shift: u16,
) {
    frame.render_widget(
        text(label, color).alignment(Alignment::Center),
        Rect::new(area.x, area.y, area.width, 1),
    );
    let width = 13.min(area.width.saturating_sub(2));
    let x = area.x + (area.width - width) / 2;
    let rect = Rect::new(
        x.saturating_sub(shift),
        area.y + 1,
        width,
        5.min(area.height - 1),
    );
    frame.render_widget(
        Canvas::default()
            .background_color(FELT)
            .x_bounds([-1.4, 1.4])
            .y_bounds([-1.2, 1.2])
            .paint(move |ctx| {
                for radius in [1.0, 0.78] {
                    ctx.draw(&Circle {
                        x: 0.0,
                        y: 0.0,
                        radius,
                        color,
                    });
                }
                for index in 0..8 {
                    let angle = index as f64 * std::f64::consts::FRAC_PI_4;
                    ctx.draw(&Line {
                        x1: angle.cos() * 0.8,
                        y1: angle.sin() * 0.8,
                        x2: angle.cos(),
                        y2: angle.sin(),
                        color: WHITE,
                    });
                }
                let amount = figure(amount);
                ctx.print(-0.11 * amount.len() as f64, 0.0, amount.fg(color).bold());
            }),
        rect,
    );
}

fn token(frame: &mut Frame, area: Rect, label: &str, value: &str, note: &str) {
    let lines = format!("{label}\n\n{value}\n\n{note}");
    frame.render_widget(text(lines, GOLD).alignment(Alignment::Center), area);
}

fn operators(frame: &mut Frame, area: Rect, left: &str, right: &str) {
    for (fraction, symbol) in [(1, left), (2, right)] {
        frame.render_widget(
            text(symbol, GOLD),
            Rect::new(area.x + area.width * fraction / 3 - 1, area.y + 3, 1, 1),
        );
    }
}

fn lightning(frame: &mut Frame, area: Rect, progress: f64) {
    let length = ((area.width.saturating_sub(3)) as f64 * progress) as usize;
    let beam = format!("{}▶", "━".repeat(length));
    frame.render_widget(
        Paragraph::new(format!("BANKER WINS\n\n{beam}\n\n8× profit"))
            .alignment(Alignment::Center)
            .style(Style::default().fg(GOLD)),
        area,
    );
}

/// Evidence notes are a separate pause screen, never a live outcome projection.
pub fn notes(frame: &mut Frame) {
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(BG)), area);
    let copy = "b p Enter: Player. b b Enter: Banker. b t Enter: Tie.\nb pp Enter / b bp Enter: Pairs. i: chips. Space: deal/skip.\nEvery chip pays stake +20% fee. v: exact wager receipts.\n? guide · Esc/e closes notes. Your hand stays paused.\n\nObserved Commission A / source b59d235b: three mixed\nbooks; ordinary Banker, winning K♣8×, losing Player12×.\nThe guide combines separate recorded examples.\n\nHelp/static only: Pair first-two scope, Tie both hands,\ncompound products and late-shoe Pair restrictions.\nOPEN ordinary Player/Tie/Pair wins, multiple winning\nstrikes, cap allocation, clipped limits and full cadence.\nLocal selection probabilities are synthetic.\n\nNo PaperRNG, EDGE economics or production authority.";
    frame.render_widget(
        text(copy, WHITE)
            .wrap(Wrap { trim: true })
            .block(panel("KEYBOARD & EVIDENCE")),
        area,
    );
}
