use super::{RunPolicy, UiError};
use crate::economy::units::Cents;
use crossterm::event::KeyCode;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Field {
    #[default]
    Length,
    Schedule,
    StopLoss,
    TakeProfit,
    Confirm,
}
impl Field {
    pub(super) fn next(self, reverse: bool) -> Self {
        let fields = [
            Self::Length,
            Self::Schedule,
            Self::StopLoss,
            Self::TakeProfit,
            Self::Confirm,
        ];
        fields[(self as usize + if reverse { 4 } else { 1 }) % fields.len()]
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Length => "Length (1..100)",
            Self::Schedule => "Multiples (one flat value or L comma-separated values)",
            Self::StopLoss => "SL (positive hundredths; blank off)",
            Self::TakeProfit => "TP (positive hundredths; blank off)",
            Self::Confirm => "Confirm (Enter emits policy intent only)",
        }
    }
}

pub(super) struct Draft {
    length: String,
    schedule: String,
    sl: String,
    tp: String,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            length: "10".into(),
            schedule: "1".into(),
            sl: String::new(),
            tp: String::new(),
        }
    }
}
impl Draft {
    pub(super) fn policy(&self) -> Result<RunPolicy, UiError> {
        let length = self.length.parse::<usize>().map_err(|_| UiError::Length)?;
        if !(1..=100).contains(&length) {
            return Err(UiError::Length);
        }
        let multiples = self.multiples(length)?;
        Ok(RunPolicy::new(multiples, stop(&self.sl)?, stop(&self.tp)?)?)
    }
    fn multiples(&self, length: usize) -> Result<Vec<u32>, UiError> {
        let values = self
            .schedule
            .split(',')
            .map(str::parse::<u32>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| UiError::Schedule)?;
        if values.contains(&0) {
            return Err(UiError::Schedule);
        }
        match values.len() {
            1 => Ok(vec![values[0]; length]),
            n if n == length => Ok(values),
            _ => Err(UiError::Schedule),
        }
    }
    fn text(&mut self, field: Field) -> Option<&mut String> {
        match field {
            Field::Length => Some(&mut self.length),
            Field::Schedule => Some(&mut self.schedule),
            Field::StopLoss => Some(&mut self.sl),
            Field::TakeProfit => Some(&mut self.tp),
            Field::Confirm => None,
        }
    }
    pub(super) fn edit(&mut self, field: Field, code: KeyCode) -> Result<bool, UiError> {
        let Some(text) = self.text(field) else {
            return Ok(false);
        };
        match code {
            KeyCode::Delete => text.clear(),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Char(ch) if ch.is_ascii_digit() || ",.-".contains(ch) => {
                if text.len() >= 2048 {
                    return Err(UiError::InputLimit);
                }
                text.push(ch);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    pub(super) fn rows(&self, selected: Field) -> Vec<String> {
        let schedule = if self.schedule.contains(',') {
            format!("explicit [{}]", self.schedule)
        } else {
            format!("flat x{}", self.schedule)
        };
        vec![
            format!("Editing: {}", selected.label()),
            format!("Length: {} · Schedule: {schedule}", self.length),
            format!(
                "SL: {} · TP: {} · stops before NEXT round",
                stop_text(&self.sl),
                stop_text(&self.tp)
            ),
            "Tab/Shift+Tab field · digits/comma type · Del clears · Backspace erases".into(),
        ]
    }
}
fn stop(text: &str) -> Result<Option<Cents>, UiError> {
    if text.is_empty() {
        return Ok(None);
    }
    let value = text.parse::<i64>().map_err(|_| UiError::Stop)?;
    if value <= 0 {
        return Err(UiError::Stop);
    }
    Ok(Some(Cents(value)))
}
fn stop_text(text: &str) -> String {
    match stop(text) {
        Ok(Some(value)) => super::numbers::money(value),
        Ok(None) => "off".into(),
        Err(_) => format!("invalid [{text}]"),
    }
}
