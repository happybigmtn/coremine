//! Multi-game host: sessions and visual clocks stay independent. F1 pauses the
//! local presentation and opens the same shared keyboard menu used for betting.
use crate::{
    american_roulette, baccarat, blackjack,
    craps::app,
    dragon_tiger, dream_catcher,
    economy::{
        adapter::Wallet,
        clock::SystemClock,
        owner::{Economy, EconomyError},
    },
    golden_wealth_baccarat, lightning_baccarat, lightning_blackjack, mega_ball,
    mine::MineView,
    navigation::{KeyboardMenu, MenuAction, MenuEntry},
    presentation,
    shell::TerminalGame,
    xxxtreme_lightning_roulette,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::{style::Style, widgets::Block, Frame};
use serde::Deserialize;
use std::time::Duration;

#[derive(Clone, Debug, Deserialize)]
pub struct CatalogEntry {
    pub game_id: String,
    pub title: String,
}
#[derive(Deserialize)]
struct Catalog {
    games: Vec<CatalogEntry>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Game {
    Craps,
    Baccarat,
    LightningBaccarat,
    Blackjack,
    XxxtremeLightningRoulette,
    AmericanRoulette,
    GoldenWealthBaccarat,
    LightningBlackjack,
    DreamCatcher,
    DragonTiger,
    MegaBall,
}
pub const IMPLEMENTED_GAME_IDS: &[&str] = &[
    "craps",
    "baccarat",
    "lightning-baccarat",
    "blackjack",
    "xxxtreme-lightning-roulette",
    "american-roulette",
    "golden-wealth-baccarat",
    "lightning-blackjack",
    "dream-catcher",
    "dragon-tiger",
    "mega-ball",
];
/// Explicit independent engine seeds, in the legacy constructor's fixed game order.
///
/// Craps, Baccarat, Lightning Baccarat, Blackjack, `XXXtreme`, American Roulette,
/// Golden Wealth, Lightning Blackjack, Dream Catcher, Dragon Tiger and Mega Ball.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GameSeeds([u64; 11]);

impl GameSeeds {
    #[must_use]
    pub fn new(seeds: [u64; 11]) -> Self {
        Self(seeds)
    }
}

mod run_controls;

pub struct CasinoApp {
    pub craps: app::App,
    pub baccarat: baccarat::app::App,
    pub lightning_baccarat: lightning_baccarat::app::App,
    pub blackjack: blackjack::app::App,
    pub xxxtreme_lightning_roulette: xxxtreme_lightning_roulette::App,
    pub american_roulette: american_roulette::App,
    pub golden_wealth_baccarat: golden_wealth_baccarat::app::App,
    pub lightning_blackjack: lightning_blackjack::app::App,
    pub dream_catcher: dream_catcher::App,
    pub dragon_tiger: dragon_tiger::app::App,
    pub mega_ball: mega_ball::app::App,
    pub catalog: Vec<CatalogEntry>,
    pub selector: KeyboardMenu<usize>,
    pub menu_visible: bool,
    pub theme: presentation::Theme,
    pub theme_committed: bool,
    pub theme_menu: Option<KeyboardMenu<presentation::Theme>>,
    active: Option<Game>,
    quitting: bool,
    wallet: Wallet,
    runs: run_controls::Controls,
    mine: MineView,
    mine_visible: bool,
}
impl CasinoApp {
    /// A casino on an in-memory economy read from the system clock.
    ///
    /// # Errors
    ///
    /// The economy's genesis is refused.
    pub fn new(seed: u64, reduced: bool) -> Result<Self, EconomyError> {
        Ok(Self::with_economy(
            seed,
            reduced,
            Economy::genesis(SystemClock)?,
        ))
    }
    /// A casino whose tables share the one wallet `economy` owns (D80): the binary passes
    /// the durable log on the system clock, tests an in-memory journal and a scripted clock.
    pub fn with_economy(seed: u64, reduced: bool, economy: Economy) -> Self {
        let seeds =
            GameSeeds::new([0_u64, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map(|n| seed.wrapping_add(n)));
        Self::with_wallet_and_seeds(Wallet::new(economy), seeds, reduced)
    }

    /// A host bound to an existing account, with an independent seed for each engine.
    ///
    /// # Panics
    /// If the embedded game catalog is invalid, which the catalog checks reject.
    #[must_use]
    pub fn with_wallet_and_seeds(wallet: Wallet, seeds: GameSeeds, reduced: bool) -> Self {
        let catalog: Catalog = serde_json::from_str(include_str!("../games/catalog.json"))
            .expect("checked project game catalog");
        let entries = catalog
            .games
            .iter()
            .enumerate()
            .map(|(i, game)| {
                let entry = MenuEntry::new(i, game.title.clone(), (i + 1).to_string());
                if IMPLEMENTED_GAME_IDS.contains(&game.game_id.as_str()) {
                    entry
                } else {
                    entry.disabled("Capture and client pending")
                }
            })
            .collect();
        Self {
            craps: app::App::new(seeds.0[0], reduced).with_wallet(wallet.clone()),
            baccarat: baccarat::app::App::new(seeds.0[1], reduced).with_wallet(wallet.clone()),
            lightning_baccarat: lightning_baccarat::app::App::new(seeds.0[2], reduced)
                .with_wallet(wallet.clone()),
            blackjack: blackjack::app::App::new(seeds.0[3], reduced).with_wallet(wallet.clone()),
            xxxtreme_lightning_roulette: xxxtreme_lightning_roulette::App::new(seeds.0[4], reduced)
                .with_wallet(wallet.clone()),
            american_roulette: american_roulette::App::new(seeds.0[5], reduced)
                .with_wallet(wallet.clone()),
            golden_wealth_baccarat: golden_wealth_baccarat::app::App::new(seeds.0[6], reduced)
                .with_wallet(wallet.clone()),
            lightning_blackjack: lightning_blackjack::app::App::new(seeds.0[7], reduced)
                .with_wallet(wallet.clone()),
            dream_catcher: dream_catcher::App::new(seeds.0[8], reduced).with_wallet(wallet.clone()),
            dragon_tiger: dragon_tiger::app::App::new(seeds.0[9], reduced)
                .with_wallet(wallet.clone()),
            mega_ball: mega_ball::app::App::new(seeds.0[10], reduced).with_wallet(wallet.clone()),
            catalog: catalog.games,
            selector: KeyboardMenu::new(entries),
            menu_visible: true,
            theme: presentation::Theme::default(),
            theme_committed: false,
            theme_menu: None,
            active: None,
            quitting: false,
            wallet,
            runs: run_controls::Controls::default(),
            mine: MineView::unavailable("No mine profile."),
            mine_visible: false,
        }
    }
    /// The host with a Mine view over the player's worker (F7; CM-09, moved off F6 by CM-80).
    #[must_use]
    pub fn with_mine(mut self, mine: MineView) -> Self {
        self.mine = mine;
        self
    }
    /// The player's one wallet, shared by every wired table.
    pub fn wallet(&self) -> &Wallet {
        &self.wallet
    }
    pub fn select_game(&mut self, id: &str) -> Result<(), String> {
        self.cancel_run()?;
        self.active = Some(self.choose_game(id)?);
        if let Some(index) = self.catalog.iter().position(|entry| entry.game_id == id) {
            self.selector.set_selected_index(index);
        }
        self.menu_visible = false;
        Ok(())
    }
    fn choose_game(&mut self, id: &str) -> Result<Game, String> {
        Ok(match id {
            "craps" => Game::Craps,
            "baccarat" => {
                self.baccarat.menu_requested = false;
                Game::Baccarat
            }
            "lightning-baccarat" => {
                self.lightning_baccarat.take_menu_request();
                Game::LightningBaccarat
            }
            "blackjack" => {
                self.blackjack.take_menu_request();
                Game::Blackjack
            }
            "golden-wealth-baccarat" => {
                self.golden_wealth_baccarat.take_menu_request();
                Game::GoldenWealthBaccarat
            }
            "lightning-blackjack" => {
                self.lightning_blackjack.take_menu_request();
                Game::LightningBlackjack
            }
            _ => return self.choose_draw_or_remaining(id),
        })
    }

    fn choose_draw_or_remaining(&mut self, id: &str) -> Result<Game, String> {
        Ok(match id {
            "xxxtreme-lightning-roulette" => {
                self.xxxtreme_lightning_roulette.take_menu_request();
                Game::XxxtremeLightningRoulette
            }
            "american-roulette" => {
                self.american_roulette.take_menu_request();
                Game::AmericanRoulette
            }

            "dream-catcher" => {
                self.dream_catcher.take_menu_request();
                Game::DreamCatcher
            }
            "dragon-tiger" => {
                self.dragon_tiger.take_menu_request();
                Game::DragonTiger
            }
            "mega-ball" => {
                self.mega_ball.take_menu_request();
                Game::MegaBall
            }
            _ => return Err(format!("{id} client is not implemented")),
        })
    }

    pub fn active_game_id(&self) -> Option<&'static str> {
        self.active.map(|g| match g {
            Game::Craps => "craps",
            Game::Baccarat => "baccarat",
            Game::LightningBaccarat => "lightning-baccarat",
            Game::Blackjack => "blackjack",
            Game::XxxtremeLightningRoulette => "xxxtreme-lightning-roulette",
            Game::AmericanRoulette => "american-roulette",
            Game::GoldenWealthBaccarat => "golden-wealth-baccarat",
            Game::LightningBlackjack => "lightning-blackjack",
            Game::DreamCatcher => "dream-catcher",
            Game::DragonTiger => "dragon-tiger",
            Game::MegaBall => "mega-ball",
        })
    }
    fn active_session(&mut self) -> Option<&mut dyn TerminalGame> {
        match self.active {
            Some(Game::Craps) => Some(&mut self.craps),
            Some(Game::Baccarat) => Some(&mut self.baccarat),
            Some(Game::LightningBaccarat) => Some(&mut self.lightning_baccarat),
            Some(Game::Blackjack) => Some(&mut self.blackjack),
            Some(Game::XxxtremeLightningRoulette) => Some(&mut self.xxxtreme_lightning_roulette),
            Some(Game::AmericanRoulette) => Some(&mut self.american_roulette),
            Some(Game::GoldenWealthBaccarat) => Some(&mut self.golden_wealth_baccarat),
            Some(Game::LightningBlackjack) => Some(&mut self.lightning_blackjack),
            Some(Game::DreamCatcher) => Some(&mut self.dream_catcher),
            Some(Game::DragonTiger) => Some(&mut self.dragon_tiger),
            Some(Game::MegaBall) => Some(&mut self.mega_ball),
            None => None,
        }
    }
}
impl TerminalGame for CasinoApp {
    fn presentation_paused(&self) -> bool {
        self.menu_visible
            || self.theme_menu.is_some()
            || self.runs.composer.is_open()
            || self.run_inspection_open()
            || self.mine_visible
    }
    fn tick(&mut self, elapsed: Duration) {
        self.mine.tick(elapsed, self.mine_visible);
        if self.presentation_paused() {
            return;
        }
        if let Some(game) = self.active_session() {
            game.tick(elapsed);
        }
        self.advance_run();
    }
    fn render(&mut self, frame: &mut Frame, elapsed: Duration) {
        let elapsed = if self.theme_menu.is_some() || self.runs.composer.is_open() {
            Duration::ZERO
        } else {
            elapsed
        };
        if self.mine_visible {
            self.mine.render(frame, frame.area());
        } else if self.menu_visible {
            let area = frame.area();
            frame.render_widget(
                Block::default().style(Style::default().bg(presentation::BG)),
                area,
            );
            crate::navigation::render_popup(
                frame,
                area,
                "EVOLUTION · TABLES · F1 resume · F3 themes · F7 mine",
                &self.selector,
            );
        } else {
            if let Some(game) = self.active_session() {
                game.render(frame, elapsed);
            }
        }
        if let Some(menu) = &self.theme_menu {
            crate::navigation::render_popup(
                frame,
                frame.area(),
                "THEME · same palette across all games",
                menu,
            );
        }
        presentation::render_global_controls(frame);
        self.render_runs(frame);
        self.theme.apply(frame);
    }
    fn key(&mut self, key: KeyEvent) {
        if ignored_host_key(key) {
            return;
        }
        if key.code == KeyCode::Char('q')
            || key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.quitting = true;
            return;
        }
        // An open Mine view takes every key before the Run controls, so F6 inside it never
        // opens the composer underneath (F6 is main's Run composer, F7 the Mine view).
        if self.mine_visible {
            self.mine_visible = self.mine.key(key);
            return;
        }
        if self.run_key(key) {
            return;
        }
        if let Some(menu) = &mut self.theme_menu {
            match menu.handle(key) {
                MenuAction::Select(theme) => {
                    self.theme = theme;
                    self.theme_committed = true;
                    self.theme_menu = None;
                }
                MenuAction::Cancel => self.theme_menu = None,
                _ => {}
            }
            return;
        }
        if key.code == KeyCode::F(3) {
            self.theme_menu = Some(
                KeyboardMenu::new(
                    presentation::Theme::ALL
                        .into_iter()
                        .enumerate()
                        .map(|(i, t)| MenuEntry::new(t, t.name(), (i + 1).to_string()))
                        .collect(),
                )
                .with_selected_index(
                    presentation::Theme::ALL
                        .iter()
                        .position(|t| *t == self.theme)
                        .unwrap_or(0),
                ),
            );
            return;
        }
        if key.code == KeyCode::F(7) {
            self.mine_visible = true;
            self.mine.opened();
            return;
        }
        if key.code == KeyCode::F(1) {
            if self.active.is_some() {
                self.menu_visible = !self.menu_visible;
            }
            return;
        }
        if self.menu_visible || self.theme_menu.is_some() {
            if key.code == KeyCode::Char('q')
                || key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
            {
                self.quitting = true;
                return;
            }
            match self.selector.handle(key) {
                MenuAction::Select(i) => {
                    let id = self.catalog[i].game_id.clone();
                    let _ = self.select_game(&id);
                }
                MenuAction::Cancel if self.active.is_some() => self.menu_visible = false,
                _ => {}
            }
        } else {
            if let Some(game) = self.active_session() {
                game.key(key);
                if game.take_menu_request() {
                    self.menu_visible = true;
                }
            }
        }
    }
    fn mouse(&mut self, event: MouseEvent) {
        if self.runs.game.is_some() || self.runs.composer.is_open() {
            return;
        }
        if self.menu_visible || self.theme_menu.is_some() || self.mine_visible {
            return;
        }
        if let Some(game) = self.active_session() {
            game.mouse(event);
        }
    }
    fn resized(&mut self) {
        self.craps.resized();
        self.baccarat.resized();
        self.lightning_baccarat.resized();
        self.blackjack.resized();
        self.xxxtreme_lightning_roulette.resized();
        self.american_roulette.resized();
        self.golden_wealth_baccarat.resized();
        self.lightning_blackjack.resized();
        self.dream_catcher.resized();
        self.dragon_tiger.resized();
        self.mega_ball.resized();
    }
    fn quitting(&self) -> bool {
        self.quitting
            || self.craps.quitting()
            || self.baccarat.quitting()
            || self.lightning_baccarat.quitting()
            || self.blackjack.quitting()
            || self.xxxtreme_lightning_roulette.quitting()
            || self.american_roulette.quitting()
            || self.golden_wealth_baccarat.quitting()
            || self.lightning_blackjack.quitting()
            || self.dream_catcher.quitting()
            || self.dragon_tiger.quitting()
            || self.mega_ball.quitting()
    }
}

fn ignored_host_key(key: KeyEvent) -> bool {
    use crossterm::event::KeyEventKind;
    match key.kind {
        KeyEventKind::Release => true,
        KeyEventKind::Repeat => [KeyCode::Enter, KeyCode::F(1), KeyCode::F(3)].contains(&key.code),
        KeyEventKind::Press => false,
    }
}
