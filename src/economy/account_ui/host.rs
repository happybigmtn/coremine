//! Bound native host: rendering stays read-only; explicit intents use owner commands.
use crate::economy::account_ui::{
    self, AccountIntent, AccountPanel, AccountSnapshot, AccountUiError, StripContext,
};
use crate::economy::{
    account_provider,
    adapter::Wallet,
    hash::Digest,
    owner::Economy,
    units::{AccountId, Cents, EventId, Seq},
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{layout::Rect, widgets::Paragraph, Frame};

#[derive(Default)]
pub struct AccountHost {
    panel: AccountPanel,
    snapshot: Option<AccountSnapshot>,
    source: Option<SnapshotSource>,
    masked: Option<AccountSnapshot>,
    error_open: bool,
    presented: Option<SnapshotSource>,
    message: String,
}

#[derive(Clone)]
struct SnapshotSource {
    wallet: Wallet,
    head: Option<(Seq, EventId, Digest)>,
}

impl SnapshotSource {
    fn matches(&self, wallet: &Wallet, owner: &Economy) -> Result<bool, AccountUiError> {
        let cached_owner = self.wallet.economy();
        let same_owner = std::ptr::eq(
            std::ptr::from_ref(&*cached_owner),
            std::ptr::from_ref(owner),
        );
        Ok(same_owner && self.wallet.account() == wallet.account() && self.head == head(owner)?)
    }
}

impl AccountHost {
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.panel.is_open() || self.error_open
    }

    pub fn refresh(&mut self, wallet: &Wallet) {
        let result = self.read(wallet);
        match result {
            Ok((snapshot, source)) => {
                self.snapshot = Some(snapshot);
                self.source = Some(source);
            }
            Err(error) => {
                self.snapshot = None;
                self.source = None;
                self.masked = None;
                self.presented = None;
                self.message = format!("Account unavailable: {error}");
            }
        }
    }

    fn read(&self, wallet: &Wallet) -> Result<(AccountSnapshot, SnapshotSource), AccountUiError> {
        let owner = wallet.economy();
        // This guard runs even at an unchanged head: uncertain durable writes forbid reads.
        let now = owner.observation_time()?;
        let snapshot = match (&self.snapshot, &self.source) {
            (Some(snapshot), Some(source)) if source.matches(wallet, &owner)? => {
                snapshot.refresh_observation(&owner, now)?
            }
            (Some(_), Some(_) | None) | (None, _) => {
                account_provider::read(&owner, wallet.account())?
            }
        };
        let source = SnapshotSource {
            wallet: wallet.clone(),
            head: head(&owner)?,
        };
        Ok((snapshot, source))
    }

    /// Holds the pre-draw account prefix until the game projects its credit phase.
    pub fn hide_credit(&mut self, wallet: &Wallet) {
        self.refresh(wallet);
        self.masked = self.snapshot.clone();
    }

    pub fn reveal_credit(&mut self) {
        self.masked = None;
    }

    pub fn key(&mut self, key: KeyEvent, wallet: &Wallet) -> bool {
        if !self.intercepts(key) {
            return false;
        }
        if key.kind != KeyEventKind::Press || !key.modifiers.is_empty() {
            return true;
        }
        if key.code == KeyCode::Esc {
            self.error_open = false;
            self.panel.close();
            return true;
        }
        self.ensure_snapshot(wallet);
        let Some(snapshot) = self.masked.as_ref().or(self.snapshot.as_ref()) else {
            self.error_open = !self.error_open;
            return true;
        };
        if let Some(intent) = self.panel.key(key, snapshot) {
            self.execute(wallet, intent);
        }
        true
    }

    fn intercepts(&self, key: KeyEvent) -> bool {
        !host_key(key) && (self.is_open() || key.code == KeyCode::F(2))
    }

    fn ensure_snapshot(&mut self, wallet: &Wallet) {
        if self.snapshot.is_none() {
            self.refresh(wallet);
        }
    }

    fn execute(&mut self, wallet: &Wallet, intent: AccountIntent) {
        if self.masked.is_some() {
            self.message = "Claim disabled until the pending round's credit reveal".into();
            return;
        }
        let Some(presented) = self.presented.take() else {
            self.message = "Account changed; review the refreshed view before claiming".into();
            return;
        };
        self.message = match claim(wallet, intent, &presented) {
            Ok(()) => "Claim credited to COREMINE".into(),
            Err(message) => message,
        };
        self.refresh(wallet);
    }

    pub fn render_strip(
        &self,
        frame: &mut Frame,
        area: Rect,
        context: &StripContext,
        chips: Cents,
    ) {
        if let Some(mut snapshot) = self.masked.as_ref().or(self.snapshot.as_ref()).cloned() {
            if self.masked.is_some() {
                snapshot.available = chips;
            }
            account_ui::render_strip(frame, area, &snapshot, context);
        } else {
            frame.render_widget(Paragraph::new("Account unavailable · F2"), area);
        }
    }

    pub fn render_panel(&mut self, frame: &mut Frame, chips: Cents) {
        let area = frame.area();
        self.presented = None;
        if let Some(mut snapshot) = self.masked.as_ref().or(self.snapshot.as_ref()).cloned() {
            if self.masked.is_some() {
                snapshot.available = chips;
            }
            if !self.panel.render_supported(frame, area, &snapshot) {
                return;
            }
            self.presented = if self.masked.is_none() {
                self.source.clone()
            } else {
                None
            };
        } else {
            frame.render_widget(Paragraph::new(self.message.as_str()), area);
        }
        let notice = if self.masked.is_some() {
            "Credit pending reveal · pre-draw account prefix · claims disabled"
        } else {
            &self.message
        };
        if !notice.is_empty() && area.height > 0 {
            frame.render_widget(
                Paragraph::new(notice),
                Rect::new(area.x, area.bottom() - 1, area.width, 1),
            );
        }
    }
}

fn head(owner: &Economy) -> Result<Option<(Seq, EventId, Digest)>, AccountUiError> {
    Ok(owner
        .history()?
        .last()
        .map(|row| (row.seq, row.event_id.clone(), row.payload_hash)))
}

fn host_key(key: KeyEvent) -> bool {
    key.code == KeyCode::F(1)
        || key.code == KeyCode::Char('q')
        || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
}

fn claim(wallet: &Wallet, intent: AccountIntent, presented: &SnapshotSource) -> Result<(), String> {
    {
        let owner = wallet.economy();
        owner
            .observation_time()
            .map_err(|error| format!("Claim refused: {error}"))?;
        if !presented
            .matches(wallet, &owner)
            .map_err(|error| format!("Claim refused: {error}"))?
        {
            return Err("Account changed; review the refreshed view before claiming".into());
        }
    }
    let mut owner = wallet.economy_mut();
    let (account, seq) = intent_identity(intent);
    if account != wallet.account() || seq != owner.journal().head().map(|(seq, _)| seq) {
        return Err("Account changed; review the refreshed view before claiming".into());
    }
    match intent {
        AccountIntent::ClaimDistributions { amount, .. } => owner.claim(account, amount),
        AccountIntent::PullQueue { tranche, .. } => owner.pull(account, tranche).map(|_| ()),
    }
    .map_err(|error| format!("Claim refused: {error}"))
}

fn intent_identity(intent: AccountIntent) -> (AccountId, Option<Seq>) {
    match intent {
        AccountIntent::ClaimDistributions { account, seq, .. }
        | AccountIntent::PullQueue { account, seq, .. } => (account, seq),
    }
}
