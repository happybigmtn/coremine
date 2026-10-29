//! Context-sensitive keyboard menus. Games supply entries and eligibility;
//! this module never changes a wager, balance, or game state.
use crate::presentation::{money, panel, CHIP_CENTS, FELT_LIGHT, GOLD, MUTED, PANEL, WHITE};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
    Frame,
};

#[derive(Clone, Debug)]
pub struct MenuEntry<T: Copy> {
    pub value: T,
    pub label: String,
    pub mnemonic: String,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
}

impl<T: Copy> MenuEntry<T> {
    pub fn new(value: T, label: impl Into<String>, mnemonic: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            mnemonic: mnemonic.into(),
            enabled: true,
            disabled_reason: None,
        }
    }

    pub fn disabled(mut self, reason: impl Into<String>) -> Self {
        self.enabled = false;
        self.disabled_reason = Some(reason.into());
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction<T: Copy> {
    None,
    Highlight(T),
    Select(T),
    Cancel,
}

/// Plain Vim directions preserve event kind and modifiers. Call only after
/// routing command/text contexts; those contexts own their literal shortcuts.
pub fn normalize_navigation_key(mut key: KeyEvent) -> KeyEvent {
    if key.modifiers.is_empty() {
        key.code = match key.code {
            KeyCode::Char('h') => KeyCode::Left,
            KeyCode::Char('j') => KeyCode::Down,
            KeyCode::Char('k') => KeyCode::Up,
            KeyCode::Char('l') => KeyCode::Right,
            other => other,
        };
    }
    key
}

#[derive(Clone, Debug)]
pub struct KeyboardMenu<T: Copy> {
    entries: Vec<MenuEntry<T>>,
    selected: usize,
    input: String,
}

/// Default local denominations; other captured configurations supply a roster.
/// The menu grammar is shared; each game validates its own stake.
pub fn chip_menu() -> KeyboardMenu<usize> {
    chip_menu_for_at(&CHIP_CENTS, 0)
}

/// Open chip selection with the client's current preset already focused.
pub fn chip_menu_at(index: usize) -> KeyboardMenu<usize> {
    chip_menu_for_at(&CHIP_CENTS, index)
}

/// Shared interaction grammar with a denomination roster supplied by the game.
pub fn chip_menu_for_at(amounts: &[i64], index: usize) -> KeyboardMenu<usize> {
    KeyboardMenu::new(
        amounts
            .iter()
            .enumerate()
            .map(|(i, amount)| MenuEntry::new(i, money(*amount), (i + 1).to_string()))
            .collect(),
    )
    .with_selected_index(index)
}

impl<T: Copy> KeyboardMenu<T> {
    /// Mnemonics are case-insensitive. Each context should supply unique ones;
    /// exact matches take precedence over longer mnemonics with that prefix.
    pub fn new(mut entries: Vec<MenuEntry<T>>) -> Self {
        for entry in &mut entries {
            entry.mnemonic = entry.mnemonic.trim().to_ascii_lowercase();
        }
        Self {
            entries,
            selected: 0,
            input: String::new(),
        }
    }

    pub fn entries(&self) -> &[MenuEntry<T>] {
        &self.entries
    }

    /// Opening a menu preserves its context's current selection. Out-of-range
    /// indices clamp safely, including when the current state has no options.
    pub fn with_selected_index(mut self, index: usize) -> Self {
        self.set_selected_index(index);
        self
    }
    pub fn set_selected_index(&mut self, index: usize) {
        self.selected = index.min(self.entries.len().saturating_sub(1));
        self.input.clear();
    }

    pub fn selected(&self) -> Option<&MenuEntry<T>> {
        self.entries.get(self.selected)
    }

    /// Projects a live refusal on a cloned menu while preserving existing table gates.
    #[must_use]
    pub fn with_selected_refusal(mut self, reason: Option<String>) -> Self {
        if let (Some(reason), Some(entry)) = (reason, self.entries.get_mut(self.selected)) {
            entry.enabled = false;
            entry.disabled_reason = Some(reason);
        }
        self
    }

    pub fn selected_index(&self) -> Option<usize> {
        (!self.entries.is_empty()).then_some(self.selected)
    }

    pub fn input(&self) -> &str {
        &self.input
    }

    /// Typing only highlights. Enter is the sole confirmation action, and
    /// disabled entries remain inspectable without being selectable.
    pub fn handle(&mut self, key: KeyEvent) -> MenuAction<T> {
        if key.kind == KeyEventKind::Release
            || (key.kind == KeyEventKind::Repeat && key.code == KeyCode::Enter)
            || key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return MenuAction::None;
        }
        // A valid mnemonic (including a pending multi-letter prefix) wins.
        // Otherwise Vim keys move through the list without confirming it.
        let key = if let KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l')) = key.code {
            let pending = format!("{}{c}", self.input);
            if self.match_index(&pending).is_some() || self.match_index(&c.to_string()).is_some() {
                key
            } else {
                normalize_navigation_key(key)
            }
        } else {
            key
        };
        match key.code {
            KeyCode::Esc => MenuAction::Cancel,
            KeyCode::Enter => self
                .selected()
                .filter(|entry| entry.enabled)
                .map_or(MenuAction::None, |entry| MenuAction::Select(entry.value)),
            KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => self.step(-1),
            KeyCode::Down | KeyCode::Right | KeyCode::Tab => self.step(1),
            KeyCode::Up | KeyCode::Left | KeyCode::BackTab => self.step(-1),
            KeyCode::PageDown => self.step(10),
            KeyCode::PageUp => self.step(-10),
            KeyCode::Home => self.highlight_index(0),
            KeyCode::End => self.highlight_index(self.entries.len().saturating_sub(1)),
            KeyCode::Backspace => {
                self.input.pop();
                if self.input.is_empty() {
                    MenuAction::None
                } else {
                    self.match_input()
                }
            }
            KeyCode::Char(c) if !c.is_control() && !c.is_whitespace() => {
                self.input.push(c.to_ascii_lowercase());
                if self.match_index(&self.input).is_none() {
                    // A fresh shortcut can follow a completed or mistaken one
                    // without requiring users to clear the previous prefix.
                    self.input.clear();
                    self.input.push(c.to_ascii_lowercase());
                    if self.match_index(&self.input).is_none() {
                        self.input.clear();
                        return MenuAction::None;
                    }
                }
                self.match_input()
            }
            _ => MenuAction::None,
        }
    }

    fn match_index(&self, prefix: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.mnemonic == prefix)
            .or_else(|| {
                self.entries
                    .iter()
                    .position(|entry| entry.mnemonic.starts_with(prefix))
            })
    }

    fn match_input(&mut self) -> MenuAction<T> {
        match self.match_index(&self.input) {
            Some(index) => {
                self.selected = index;
                MenuAction::Highlight(self.entries[index].value)
            }
            None => MenuAction::None,
        }
    }

    fn highlight_index(&mut self, index: usize) -> MenuAction<T> {
        self.input.clear();
        if self.entries.is_empty() {
            return MenuAction::None;
        }
        self.selected = index.min(self.entries.len() - 1);
        MenuAction::Highlight(self.entries[self.selected].value)
    }

    fn step(&mut self, amount: isize) -> MenuAction<T> {
        if self.entries.is_empty() {
            return MenuAction::None;
        }
        let index =
            (self.selected as isize + amount).rem_euclid(self.entries.len() as isize) as usize;
        self.highlight_index(index)
    }
}

/// Draw an opaque menu inside the supplied area. The focused row stays visible
/// as users navigate any number of entries. Preserve the surrounding status and
/// wallet rows even for long wager catalogs; scroll the options instead.
pub fn render_popup<T: Copy>(frame: &mut Frame, area: Rect, title: &str, menu: &KeyboardMenu<T>) {
    render_popup_with_rows(frame, area, title, menu, &[]);
}

/// A wager menu may add read-only quote rows above its existing footer.
pub fn render_popup_with_rows<T: Copy>(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    menu: &KeyboardMenu<T>,
    quote_rows: &[Line<'_>],
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let width = 72.min(area.width.saturating_sub(2).max(1));
    let height = (menu
        .entries()
        .len()
        .saturating_add(6_usize.saturating_add(quote_rows.len()))
        .min(u16::MAX as usize) as u16)
        .min(area.height.saturating_sub(8).max(1));
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    render_menu_with_rows(frame, rect, title, menu, quote_rows);
}

pub fn render_menu<T: Copy>(frame: &mut Frame, area: Rect, title: &str, menu: &KeyboardMenu<T>) {
    render_menu_with_rows(frame, area, title, menu, &[]);
}

/// Renders quote context without giving the menu any financial authority.
pub fn render_menu_with_rows<T: Copy>(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    menu: &KeyboardMenu<T>,
    quote_rows: &[Line<'_>],
) {
    frame.render_widget(Clear, area);
    let block = panel(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let quote_height = u16::try_from(quote_rows.len())
        .unwrap_or(u16::MAX)
        .min(inner.height);
    let footer_height = inner.height.min(3_u16.saturating_add(quote_height));
    let list_height = inner.height.saturating_sub(footer_height) as usize;
    let start = menu.selected.saturating_add(1).saturating_sub(list_height);
    let mnemonic_width = menu
        .entries()
        .iter()
        .map(|entry| entry.mnemonic.chars().count())
        .max()
        .unwrap_or(1)
        .min(8);
    let rows: Vec<Line<'_>> = menu
        .entries()
        .iter()
        .enumerate()
        .skip(start)
        .take(list_height)
        .map(|(index, entry)| {
            let focused = index == menu.selected;
            let style = Style::default()
                .fg(if entry.enabled { WHITE } else { MUTED })
                .bg(if focused { FELT_LIGHT } else { PANEL })
                .add_modifier(if focused {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                });
            Line::from(vec![
                Span::styled(if focused { " › " } else { "   " }, style.fg(GOLD)),
                Span::styled(format!("{:<mnemonic_width$}  ", entry.mnemonic), style),
                Span::styled(if entry.enabled { "" } else { "[unavailable] " }, style),
                Span::styled(entry.label.as_str(), style),
            ])
        })
        .collect();
    frame.render_widget(
        Paragraph::new(if menu.entries().is_empty() {
            vec![Line::from("No options in this state.")]
        } else {
            rows
        }),
        Rect::new(inner.x, inner.y, inner.width, list_height as u16),
    );
    let position = menu.selected_index().map_or_else(
        || "0 / 0".to_owned(),
        |index| format!("{} / {}", index + 1, menu.entries().len()),
    );
    let reason = menu
        .selected()
        .map_or("", |entry| entry.disabled_reason.as_deref().unwrap_or(""));
    let mut footer = quote_rows.to_vec();
    footer.extend([
        Line::from(format!(
            " Shortcut: {}   {position}",
            if menu.input().is_empty() {
                "_"
            } else {
                menu.input()
            }
        ))
        .style(Style::default().fg(GOLD)),
        Line::from(format!(" {reason}")).style(Style::default().fg(MUTED)),
        Line::from(" Type / hjkl / ↑↓ / Tab · Enter confirms · Esc closes")
            .style(Style::default().fg(MUTED)),
    ]);
    frame.render_widget(
        Paragraph::new(footer),
        Rect::new(
            inner.x,
            inner.y + list_height as u16,
            inner.width,
            footer_height,
        ),
    );
}
