//! Session-local, inert Golden examples; never reads or advances a live outcome.
use crate::presentation::{panel, text, BG, GOLD, MUTED, RED, WHITE};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Paragraph, Wrap},
    Frame,
};

#[derive(Default)]
pub struct Guide {
    page: usize,
}
pub(super) enum Action {
    Stay,
    Close,
    Notes,
}
impl Guide {
    pub(super) fn handle(&mut self, key: KeyEvent) -> Action {
        if key.kind != KeyEventKind::Press
            || key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return Action::Stay;
        }
        match key.code {
            KeyCode::Esc => return Action::Close,
            KeyCode::Char('e') => return Action::Notes,
            KeyCode::Char('?') => self.page = 0,
            KeyCode::Left | KeyCode::Up | KeyCode::Backspace | KeyCode::Char('h' | 'k') => {
                self.page = self.page.saturating_sub(1)
            }
            KeyCode::Right | KeyCode::Down | KeyCode::Enter | KeyCode::Char(' ' | 'j' | 'l') => {
                if self.page == 2 {
                    return Action::Close;
                }
                self.page += 1;
            }
            _ => {}
        }
        Action::Stay
    }
    pub(super) fn render(&self, frame: &mut Frame) {
        let full = frame.area();
        frame.render_widget(Block::default().style(Style::default().bg(BG)), full);
        if full.width < 64 || full.height < 22 {
            frame.render_widget(
                text("GOLDEN GUIDE · resize to 64×22\nEsc skip · ? replay", GOLD),
                full,
            );
            return;
        }
        let width = full.width.saturating_sub(4).min(96);
        let height = 20.min(full.height - 2);
        let area = Rect::new(
            full.x + (full.width - width) / 2,
            full.y + (full.height - height) / 2,
            width,
            height,
        );
        let block = panel("GOLDEN WEALTH · HOW IT WORKS");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let (title,copy)=match self.page {
            0 => ("THE CHIP AND ITS FEE", "b → b → Enter adds 1 CMLOC to Banker and a 0.20 fee.\nYou pay 1.20 CMLOC; only the 1 is hand principal.\ni opens chips; 1–7 picks a denomination without debit.\nUse b again for another target. Space deals the book.\nFive captured 1 wagers cost 5 principal + 1 fees (CMLOC)."),
            1 => ("FIVE GOLDEN CARDS, THEN YOUR HAND", "Five rank-and-suit identities are selected each round.\nTheir exact matching hand cards multiply potentials.\nA match on the losing hand pays nothing.\nThe rack stays visible while hand cards reveal.\nGolden selection and local random odds stay distinct."),
            _ => ("MATCHED DOES NOT MEAN PAID", "Observed Banker 1 CMLOC with 3× returned 3.95 CMLOC total.\nAfter 1 principal + 0.20 fee, Banker net is +2.75 CMLOC.\nPlayer J♥ matched 2× but lost: returned 0, net -1.20 CMLOC.\nAll five captured 1 bets: paid 6, returned 3.95 CMLOC;\nwhole-book net -2.05 CMLOC. r repeats wagers and their fees."),
        };
        frame.render_widget(
            text(
                format!(
                    "{} / 3  {title}\nWorked example · live hand paused",
                    self.page + 1
                ),
                GOLD,
            ),
            Rect::new(inner.x, inner.y, inner.width, 2),
        );
        let scene = Rect::new(inner.x, inner.y + 3, inner.width, 5);
        match self.page {
            0 => {
                let labels = [
                    ("BANKER CHIP", "◉ 1"),
                    ("MANDATORY FEE", "0.20 CMLOC"),
                    ("TOTAL PAID", "1.20 CMLOC"),
                ];
                for (i, (label, value)) in labels.iter().enumerate() {
                    let w = scene.width / 3;
                    let x = scene.x + i as u16 * w;
                    frame.render_widget(
                        Paragraph::new(format!("{label}\n\n{value}"))
                            .centered()
                            .style(Style::default().fg(GOLD).bg(Color::Rgb(65, 23, 29))),
                        Rect::new(x, scene.y, w, 4),
                    );
                }
            }
            1 => {
                for (i, label) in ["6♦ ×3", "6♥ ×3", "8♥ ×3", "Q♥ ×3", "J♥ ×2"]
                    .iter()
                    .enumerate()
                {
                    let w = scene.width / 5;
                    frame.render_widget(
                        Paragraph::new(format!("\n{label}\nSELECTED"))
                            .centered()
                            .style(Style::default().fg(RED).bg(GOLD)),
                        Rect::new(scene.x + i as u16 * w, scene.y, w, 4),
                    );
                }
            }
            _ => {
                let half = scene.width / 2;
                for (i, label) in [
                    "PLAYER J♥ · 2×\n\nLOST · 0 CMLOC returned",
                    "BANKER 6♦ · 3×\n\nWIN · 3.95 CMLOC returned",
                ]
                .iter()
                .enumerate()
                {
                    frame.render_widget(
                        Paragraph::new(*label)
                            .centered()
                            .style(Style::default().fg(RED).bg(WHITE)),
                        Rect::new(scene.x + i as u16 * half, scene.y, half, 4),
                    );
                }
            }
        }
        frame.render_widget(
            text(copy, WHITE).wrap(Wrap { trim: true }),
            Rect::new(inner.x, inner.y + 9, inner.width, 6),
        );
        frame.render_widget(
            text(
                "Enter/Space/→/j next · ←/h back · Esc skip\n? restart · e keyboard notes · q quit",
                MUTED,
            ),
            Rect::new(inner.x, inner.bottom() - 2, inner.width, 2),
        );
    }
}
