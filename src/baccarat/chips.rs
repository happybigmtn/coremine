//! Public, target-local chip choreography. Financial authority remains in App.
use crate::baccarat::{app::App, rules::Bet};
use crate::presentation::{figure, text, GOLD, PANEL, WHITE};
use ratatui::{layout::Rect, style::Stylize, Frame};
use std::time::Duration;
use tachyonfx::{fx, Interpolation};

const COLLECT_MS: u64 = 220;
const ARRIVE_MS: u64 = 180;

enum Chips {
    Reserved(i64),
    Collecting(i64, Duration),
    Returning(i64, i64, Duration),
    Empty,
}

fn projection(app: &App, bet: Bet) -> Chips {
    let reserved = app.table().stakes.get(&bet).copied().unwrap_or(0);
    if reserved == 0 && !app.credit_visible() {
        return Chips::Empty;
    }
    let Some(age) = app.public_result_age() else {
        return Chips::Reserved(reserved);
    };
    let Some(row) = app
        .public_pending_returns()
        .or_else(|| app.credit_visible().then(|| app.result_rows()))
        .and_then(|rows| rows.into_iter().find(|row| row.label == bet.name()))
    else {
        return if reserved > 0 {
            Chips::Reserved(reserved)
        } else {
            Chips::Empty
        };
    };
    // A credited receipt can still have public chips being collected. Their
    // visibility never means a second active wager or a second wallet credit.
    if app.credit_visible() && age >= Duration::from_millis(3100) {
        return Chips::Empty;
    }
    let stake = row.stake;
    if row.gross == 0 {
        if !app.reduced_motion && age < Duration::from_millis(COLLECT_MS) {
            return Chips::Collecting(stake, age);
        }
        return Chips::Empty;
    }
    Chips::Returning(stake, row.net.max(0), age)
}

fn amount(cents: i64) -> String {
    if cents >= 100000 && cents % 100000 == 0 {
        return format!("{}k", cents / 100000);
    }
    let value = figure(cents);
    value
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn tokens(chips: &Chips) -> (String, String) {
    match chips {
        Chips::Reserved(stake) | Chips::Collecting(stake, _) => {
            (format!("●{}", figure(*stake)), String::new())
        }
        Chips::Returning(stake, profit, _) => (
            format!("●{}", amount(*stake)),
            if *profit > 0 {
                format!(" ◉+{}", amount(*profit))
            } else {
                String::new()
            },
        ),
        Chips::Empty => (String::new(), String::new()),
    }
}

/// Render principal and public profit without changing the reserved book.
/// Motion stays inside the current target and is reconstructed after resize.
pub(super) fn render(frame: &mut Frame, app: &App, bet: Bet, area: Rect) -> Option<Rect> {
    let chips = projection(app, bet);
    let (mut principal, mut profit) = tokens(&chips);
    if principal.is_empty() {
        return None;
    }
    if principal.chars().count() + profit.chars().count() > usize::from(area.width) {
        principal = "●".into();
        profit = if profit.is_empty() {
            String::new()
        } else {
            " ◉".into()
        };
    }
    let token_width = (principal.chars().count() + profit.chars().count()) as u16;
    let spare = area.width.saturating_sub(token_width);
    let mut x = area.x + spare / 2;
    if let Chips::Collecting(_, age) = chips {
        x += ((age.as_millis() / 75) as u16).min(spare - spare / 2);
    }
    let principal_rect = Rect::new(x, area.y, principal.chars().count() as u16, 1);
    frame.render_widget(text(principal, GOLD).bold(), principal_rect);
    let travel = if let Chips::Returning(_, _, age) = chips {
        if app.reduced_motion {
            0
        } else {
            (2u16.saturating_sub((age.as_millis() / 60) as u16)).min(spare - spare / 2)
        }
    } else {
        0
    };
    let profit_rect = Rect::new(
        principal_rect.right() + travel,
        area.y,
        profit.chars().count() as u16,
        1,
    );
    frame.render_widget(text(profit, GOLD).bold(), profit_rect);
    if !app.reduced_motion {
        decorate(frame, &chips, principal_rect, profit_rect);
    }
    Some(principal_rect)
}

fn decorate(frame: &mut Frame, chips: &Chips, principal: Rect, profit: Rect) {
    match chips {
        Chips::Collecting(_, age) => {
            let mut effect = fx::fade_to_fg(PANEL, (COLLECT_MS as u32, Interpolation::SineIn));
            effect.process((*age).into(), frame.buffer_mut(), principal);
        }
        Chips::Returning(_, _, age) if !profit.is_empty() => {
            let mut effect = fx::fade_from_fg(WHITE, (ARRIVE_MS as u32, Interpolation::SineOut));
            effect.process((*age).into(), frame.buffer_mut(), profit);
        }
        Chips::Reserved(_) | Chips::Returning(_, _, _) | Chips::Empty => {}
    }
}
