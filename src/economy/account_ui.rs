//! Read-only account presentation. Financial commands stay with the economy owner.
use crate::economy::units::Cents;
use ratatui::{layout::Rect, style::Style, widgets::Paragraph, Frame};

#[path = "account_ui/format.rs"]
mod format;

#[path = "account_ui/strip.rs"]
mod strip;

#[path = "account_ui/panel.rs"]
mod panel;
pub use panel::{Accessibility, AccountIntent, AccountPanel};
#[path = "account_ui/snapshot.rs"]
mod snapshot;
pub use snapshot::{AccountSnapshot, AccountUiError, Backstops};
#[path = "account_ui/details.rs"]
mod details;
pub use details::{
    AccountDetails, DistributionPoint, EpochHistory, QueueEta, Returns, ShareChange,
};
#[path = "account_ui/observed.rs"]
mod observed;
pub use observed::{ObservedDetails, ObservedEpoch};
#[path = "account_ui/receipt.rs"]
mod receipt;
pub use receipt::credit as finalized_credit;
#[path = "account_ui/sections.rs"]
mod sections;
pub use sections::AccountSection;
#[path = "account_ui/chart.rs"]
mod chart;
#[path = "account_ui/disclosures.rs"]
mod disclosures;
#[path = "account_ui/history.rs"]
mod history;
#[path = "account_ui/queue.rs"]
mod queue;
#[path = "account_ui/returns.rs"]
mod returns;
#[path = "account_ui/split.rs"]
mod split;

/// Renders the account header without moving economic time.
#[derive(Clone, Debug, Default)]
pub struct StripContext {
    pub last_round: Option<String>,
    pub net: Option<Cents>,
}

pub fn render_strip(
    frame: &mut Frame,
    area: Rect,
    snapshot: &AccountSnapshot,
    context: &StripContext,
) {
    frame.render_widget(
        Paragraph::new(strip::line(snapshot, context, area.width)).style(style()),
        area,
    );
}

fn style() -> Style {
    Style::default()
        .fg(crate::presentation::WHITE)
        .bg(crate::presentation::BG)
}
