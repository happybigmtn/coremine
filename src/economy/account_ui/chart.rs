//! Ratatui axes with explicit glyph cells: its stock Marker enum has no custom glyph.
use super::{format, AccountSnapshot, EpochHistory};
use crate::economy::units::Cents;
use ratatui::{
    layout::Rect,
    widgets::{Axis, Chart, Paragraph},
    Frame,
};

pub(super) fn render(frame: &mut Frame, area: Rect, snapshot: &AccountSnapshot) {
    let Some(details) = &snapshot.details else {
        unavailable(frame, area);
        return;
    };
    let observed = snapshot.observed.as_ref().map(observed_rows);
    let rows = observed.as_deref().unwrap_or(&details.history);
    let Some((low, high)) = limits(rows) else {
        unavailable(frame, area);
        return;
    };
    frame.render_widget(
        Paragraph::new("HISTORY CHART · · Expected −ΣC · • Actual game P&L · + Distributions"),
        Rect::new(area.x, area.y, area.width, 1),
    );
    frame.render_widget(
        Paragraph::new(format!(
            "Range {} to {} · hundredth-resolution glyphs · t exact text rows",
            format::money(Cents(low)),
            format::money(Cents(high))
        )),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );
    let chart = Rect::new(
        area.x,
        area.y + 2,
        area.width,
        area.height.saturating_sub(3),
    );
    // No financial value passes through floating point, even for locating the glyphs.
    frame.render_widget(
        Chart::new(vec![])
            .x_axis(Axis::default().bounds([0.0, 1.0]).title("Epoch (observed)"))
            .y_axis(Axis::default().bounds([0.0, 1.0])),
        chart,
    );
    let plot = Rect::new(
        chart.x + 2,
        chart.y + 1,
        chart.width.saturating_sub(4),
        chart.height.saturating_sub(3),
    );
    if plot.is_empty() {
        return;
    }
    plot_rows(frame, plot, rows, low, high);
}

fn observed_rows(observed: &super::ObservedDetails) -> Vec<EpochHistory> {
    observed
        .history
        .iter()
        .map(|row| EpochHistory {
            epoch: row.epoch,
            expected: row.expected.and_then(chart_cents),
            actual: Some(row.actual),
            distributions: chart_cents(row.distributions),
            open_expectation: row.open_expected.and_then(chart_cents),
            rebate: None,
        })
        .collect()
}

// Glyph placement alone uses a cent-resolution display; exact text retains the fraction.
fn chart_cents(value: crate::economy::ratio::Ratio) -> Option<Cents> {
    i64::try_from(value.numer() / value.denom()).ok().map(Cents)
}

fn unavailable(frame: &mut Frame, area: Rect) {
    frame.render_widget(
        Paragraph::new("History unavailable · missing values are not zero"),
        area,
    );
}

fn limits(rows: &[EpochHistory]) -> Option<(i64, i64)> {
    let values: Vec<i64> = rows
        .iter()
        .flat_map(|row| [row.expected, row.actual, row.distributions])
        .flatten()
        .map(|value| value.0)
        .collect();
    Some((*values.iter().min()?, *values.iter().max()?))
}

fn plot_rows(frame: &mut Frame, plot: Rect, rows: &[EpochHistory], low: i64, high: i64) {
    let Some(first) = rows.first() else {
        return;
    };
    let Some(last) = rows.last() else {
        return;
    };
    let span = last.epoch.0.saturating_sub(first.epoch.0).max(1);
    for row in rows {
        let x =
            u64::from(row.epoch.0 - first.epoch.0) * u64::from(plot.width - 1) / u64::from(span);
        let x = plot.x + u16::try_from(x).unwrap_or(0);
        for (value, glyph) in [
            (row.expected, "·"),
            (row.actual, "•"),
            (row.distributions, "+"),
        ] {
            if let Some(value) = value {
                point(frame, plot, x, value.0, low, high, glyph);
            }
        }
    }
}

fn point(frame: &mut Frame, plot: Rect, x: u16, value: i64, low: i64, high: i64, glyph: &str) {
    let span = (i128::from(high) - i128::from(low)).max(1);
    let rise = (i128::from(value) - i128::from(low)) * i128::from(plot.height - 1) / span;
    let y = plot.bottom() - 1 - u16::try_from(rise).unwrap_or(0);
    frame.render_widget(Paragraph::new(glyph), Rect::new(x, y, 1, 1));
}
