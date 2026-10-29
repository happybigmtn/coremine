//! Source-observed wager topology, independent of cards and settlement authority.
use crate::baccarat::{
    app::App,
    chips,
    rules::{Bet, Winner},
};
use crate::presentation::{panel, text, BG, FELT, GOLD, GREEN, MUTED, RED, WHITE};
use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    style::Style,
    widgets::{Block, Paragraph},
    Frame,
};

fn title(app: &App, bet: Bet, winner: Option<Winner>) -> (String, bool) {
    let Some(winner) = winner else {
        return (bet.name().into(), false);
    };
    let (target, current, previous) = match winner {
        Winner::Player => (Bet::Player, "PLAYER WINS", "LAST PLAYER"),
        Winner::Banker => (Bet::Banker, "BANKER WINS", "LAST BANKER"),
        Winner::Tie => (Bet::Tie, "TIE · PUSH", "LAST TIE"),
    };
    if bet != target {
        return (bet.name().into(), false);
    }
    (if app.busy() { current } else { previous }.into(), true)
}

fn render_target(
    frame: &mut Frame,
    app: &App,
    target: (Bet, Rect),
    winner: Option<Winner>,
) -> Option<((usize, Bet), Rect)> {
    let (bet, area) = target;
    if bet == app.selected {
        frame.render_widget(Block::default().style(Style::default().bg(FELT)), area);
    }
    let (label, winning) = title(app, bet, winner);
    let color = if bet == Bet::Player {
        GREEN
    } else if bet == Bet::Banker {
        RED
    } else {
        WHITE
    };
    let style = if winning {
        Style::default().fg(BG).bg(GOLD).bold()
    } else {
        Style::default().fg(color)
    };
    frame.render_widget(
        Paragraph::new(label)
            .alignment(Alignment::Center)
            .style(style),
        Rect::new(area.x, area.y, area.width, 1),
    );
    let anchor = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), 1);
    if let Some(chip) = chips::render(frame, app, bet, anchor) {
        return Some(((app.table_index, bet), chip));
    }
    let ratio = if bet == Bet::Banker && app.table().no_commission {
        "1:1"
    } else {
        bet.ratio()
    };
    frame.render_widget(text(ratio, MUTED).alignment(Alignment::Center), anchor);
    None
}

/// Draw the captured upper/middle/lower topology with a stable chip cell per bet.
pub(super) fn render(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    winner: Option<Winner>,
) -> Vec<((usize, Bet), Rect)> {
    let inner = if area.height >= 8 {
        let block = panel("BETTING TABLE");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        inner
    } else {
        area
    };
    let rows = Layout::vertical([Constraint::Length(2); 3]).split(inner);
    let upper = Layout::horizontal([Constraint::Percentage(25); 4]).split(rows[0]);
    let thirds = [
        Constraint::Percentage(39),
        Constraint::Percentage(22),
        Constraint::Percentage(39),
    ];
    let middle = Layout::horizontal(thirds).split(rows[1]);
    let lower = Layout::horizontal(thirds).split(rows[2]);
    let targets = [
        (Bet::PerfectPair, upper[0]),
        (Bet::PlayerBonus, upper[1]),
        (Bet::BankerBonus, upper[2]),
        (Bet::EitherPair, upper[3]),
        (Bet::PlayerPair, middle[0]),
        (Bet::SuperSix, middle[1]),
        (Bet::BankerPair, middle[2]),
        (Bet::Player, lower[0]),
        (Bet::Tie, lower[1]),
        (Bet::Banker, lower[2]),
    ];
    let mut chips = Vec::new();
    for (bet, rect) in targets {
        if bet == Bet::SuperSix && !app.table().no_commission {
            continue;
        }
        if let Some(chip) = render_target(frame, app, (bet, rect), winner) {
            chips.push(chip);
        }
        if rect.x > inner.x {
            frame.render_widget(text("│\n│", MUTED), Rect::new(rect.x, rect.y, 1, 2));
        }
    }
    chips
}
