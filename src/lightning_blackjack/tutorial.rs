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
    Earn,
    Qualify,
    Spend,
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
                    Page::Cost => Page::Earn,
                    Page::Earn => Page::Qualify,
                    Page::Qualify => Page::Spend,
                    Page::Spend => return GuideAction::Close,
                }
            }
            KeyCode::Backspace | KeyCode::Char('h' | 'k') | KeyCode::Left | KeyCode::Up => {
                match self.page {
                    Page::Cost | Page::Earn => Page::Cost,
                    Page::Qualify => Page::Earn,
                    Page::Spend => Page::Qualify,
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
        let block = panel("LIGHTNING BLACKJACK · HOW IT WORKS");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let rows = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(7),
            Constraint::Length(5),
            Constraint::Length(2),
        ])
        .split(inner);
        let (number, title, copy) = self.content();
        let context = match self.page {
            Page::Cost => format!("AUTHORED {}", super::rules::MODEL_ID),
            Page::Earn | Page::Qualify | Page::Spend => {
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
            Page::Cost => (1, "YOUR BET HAS TWO PARTS",
                "Main 1 + mandatory fee 1 = total paid 2 CMLOC.\nThe fee is a cost, separate from hand principal.\nOne player position. No side bets in this configuration."),
            Page::Earn => (2, "WIN NOW, EARN FOR THE NEXT HAND",
                "Observed soft 17 beat a dealer bust: 2 CMLOC returned.\nNet was 0 CMLOC after paying 1 Main + 1 fee.\nThat win earned 2× for up to 1 CMLOC of the NEXT hand.\nScore offers set the next award, not this payout."),
            Page::Qualify => (3, "ONLY PART OF A LARGER BET QUALIFIES",
                "With 2× carried, the limit qualifies up to 1 CMLOC.\nTwo 1 chips make 1 Qualified + 1 Ordinary (CMLOC).\nThe 2 Main adds a 2 fee: total paid 4 CMLOC.\nObserved loss: return 0, net -4 CMLOC, next boost cleared."),
            Page::Spend => (4, "WHAT A QUALIFIED WIN RETURNS",
                "Separate observed hand: a qualified 1 CMLOC won at 2×.\nReturn: 1 principal + 2 profit = 3 CMLOC.\nAfter 1 Main + 1 fee, net was +1 CMLOC.\nThese are recorded examples. ? replays the guide."),
        }
    }

    fn scene(&self, frame: &mut Frame, area: Rect, progress: f64) {
        frame.render_widget(Block::default().style(Style::default().bg(FELT)), area);
        let row = Rect::new(area.x, area.y + 1, area.width, 6.min(area.height));
        let positions = Layout::horizontal([Constraint::Ratio(1, 3); 3]).split(row);
        let shift = ((1.0 - progress).powi(2) * 3.0).round() as u16;
        match self.page {
            Page::Cost => {
                chip(frame, positions[0], ("MAIN", 100), WHITE, shift);
                chip(frame, positions[1], ("LIGHTNING FEE", 100), GOLD, shift);
                chip(frame, positions[2], ("TOTAL COST", 200), GOLD, 0);
                operators(frame, row, "+", "=");
            }
            Page::Earn => {
                chip(frame, positions[0], ("RETURN NOW", 200), WHITE, shift);
                lightning(frame, positions[1], progress);
                token(frame, positions[2], "NEXT HAND", "2×", "up to 1 CMLOC");
            }
            Page::Qualify => {
                chip(frame, positions[0], ("QUALIFIED 2×", 100), GOLD, shift);
                chip(frame, positions[1], ("ORDINARY", 100), WHITE, shift);
                chip(frame, positions[2], ("FEE ON 2", 200), GOLD, 0);
                operators(frame, row, "+", "+");
            }
            Page::Spend => {
                chip(frame, positions[0], ("PRINCIPAL", 100), WHITE, shift);
                chip(frame, positions[1], ("2× PROFIT", 200), GOLD, shift);
                token(frame, positions[2], "RETURNED", "3 CMLOC", "net +1 CMLOC");
                operators(frame, row, "+", "=");
            }
        }
        let caption = match self.page {
            Page::Cost => "MAIN 1  +  FEE 1  =  PAID 2 CMLOC",
            Page::Earn => "THIS HAND: NET 0   ─────▶   NEXT HAND: 2× / 1 CMLOC",
            Page::Qualify => "PRINCIPAL 2  +  FEE 2  =  PAID 4 CMLOC",
            Page::Spend => "RETURN 3  −  MAIN 1  −  FEE 1  =  NET +1 CMLOC",
        };
        if area.height >= 8 {
            frame.render_widget(
                text(caption, GOLD).alignment(Alignment::Center),
                Rect::new(area.x, area.bottom() - 1, area.width, 1),
            );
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
        Paragraph::new(format!("EARNED\n\n{beam}\n\nfor the next hand"))
            .alignment(Alignment::Center)
            .style(Style::default().fg(GOLD)),
        area,
    );
}
