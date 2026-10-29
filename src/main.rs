use craps_terminal::{
    casino::CasinoApp,
    craps::app::App,
    craps::demo::Bet,
    economy::{
        clock::SystemClock,
        owner::{economy_log_path, Economy},
        quote::policy::{PolicyVersion, Profile},
        units::AtomicPerChip,
    },
    shell::TerminalGame,
};
use ratatui::{backend::TestBackend, style::Color, Terminal};
use std::{
    io::{self, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut seed = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos() as u64;
    let mut reduced = false;
    let mut snapshot = None;
    let mut replay = None;
    let mut game = None;
    let preference_path = craps_terminal::preferences::path();
    let mut theme = preference_path
        .as_deref()
        .and_then(craps_terminal::preferences::load)
        .unwrap_or_default();
    let mut size = (132u16, 40u16);
    let mut scene = String::from("betting");
    let mut at_ms = 0u64;
    let mut mine = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--list-games" => {
                println!("{}", serde_json::to_string(craps_terminal::casino::IMPLEMENTED_GAME_IDS)?);
                return Ok(());
            }
            "--seed" => seed = args.next().ok_or("--seed needs a number")?.parse()?,
            "--at-ms" => { at_ms = args.next().ok_or("--at-ms needs a presentation offset")?.parse()?; if at_ms > 60000 { return Err("--at-ms must be at most 60000".into()); } },
            "--game" => game = Some(args.next().ok_or("--game needs a catalog ID")?),
            "--theme" => theme = craps_terminal::presentation::Theme::from_id(&args.next().ok_or("--theme needs casino, retro or midnight")?).ok_or("Unknown theme; use casino, retro or midnight")?,
            "--reduced-motion" => reduced = true,
            "--mine" => mine = Some(std::path::PathBuf::from(args.next().ok_or("--mine needs a mine profile file")?)),
            "--replay" => {
                replay = Some(PathBuf::from(
                    args.next().ok_or("--replay needs a projection file")?,
                ))
            }
            "--snapshot" => {
                snapshot = Some(PathBuf::from(
                    args.next().ok_or("--snapshot needs a file path")?,
                ))
            }
            "--size" => {
                let text = args.next().ok_or("--size needs WIDTHxHEIGHT")?;
                let (w, h) = text.split_once('x').ok_or("--size needs WIDTHxHEIGHT")?;
                size = (w.parse()?, h.parse()?);
                if size.0 > 300 || size.1 > 150 || size.0 == 0 || size.1 == 0 {
                    return Err("Snapshot size must be 1..300 by 1..150".into());
                }
            }
            "--scene" => {
                scene = args
                    .next()
                    .ok_or("--scene needs betting, point, win, seven-out, easy, learn, selector, bet-menu or chip-menu")?
            }
            "-h" | "--help" => {
                println!("evolution-terminal: offline first-person game studies\n\ncargo run --locked --offline\n\n--game ID            {} (default: game selector)\n--list-games         JSON IDs enabled in this binary\n--seed N             reproducible local outcomes\n--replay FILE.json   labeled ordinary-capture review; recorded outcome, no RNG fallback\n--theme STYLE        casino | retro | midnight (F3 opens chooser)\n--reduced-motion     immediate reveal and settlement\n--snapshot FILE.svg  render the real ratatui buffer without a TTY\n--size WIDTHxHEIGHT  snapshot cells (default 132x40)\n--scene SCENE        betting | point | contracts | deal | win | seven-out | easy | learn | selector | bet-menu | chip-menu\n--at-ms N            synthetic deal snapshot offset, 0..60000\n--mine FILE          mine profile for the F7 Mine view (Coremine worker, wallet)\n\nb bet menu · mnemonic then Enter places · i chip menu · F1 games · F3 themes · F7 mine · q exit\nOne local CHIPS wallet across every table, journaled to $EVOLUTION_ECONOMY_LOG (default ~/.local/share/evolution-terminal/economy.jsonl). EDGE economics proceeds alongside the reference clients (docs/ECONOMY.md); onchain follows docs/ONCHAIN.md.", craps_terminal::casino::IMPLEMENTED_GAME_IDS.join(" | "));
                return Ok(());
            }
            _ => return Err(format!("Unknown option {arg}").into()),
        }
    }
    let mut app = CasinoApp::with_economy(seed, reduced, open_economy(snapshot.is_none())?);
    if let Some(path) = &mine {
        // A bad profile is shown in the Mine view rather than refusing the casino.
        app = app.with_mine(match craps_terminal::mine::MineProfile::load(path) {
            Ok(profile) => {
                craps_terminal::mine::MineView::new(craps_terminal::mine::Mine::open(profile))
            }
            Err(refusal) => craps_terminal::mine::MineView::unavailable(format!(
                "The mine profile is refused: {refusal}."
            )),
        });
    }
    app.theme = theme;
    if let Some(path) = &replay {
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let captured_game = value
            .get("game_id")
            .and_then(|v| v.as_str())
            .ok_or("Capture fixture needs its explicit game_id")?
            .to_owned();
        if game.as_deref().is_some_and(|id| id != captured_game) {
            return Err("--game conflicts with the capture's game_id".into());
        }
        match captured_game.as_str() {
            "craps" => app.craps = App::capture_replay(serde_json::from_value(value)?, reduced)?,
            "baccarat" => {
                app.baccarat = craps_terminal::baccarat::app::App::capture_replay(
                    serde_json::from_value(value)?,
                    reduced,
                )?
            }
            "lightning-baccarat" => {
                app.lightning_baccarat =
                    craps_terminal::lightning_baccarat::app::App::capture_replay(
                        serde_json::from_value(value)?,
                        reduced,
                    )?
            }
            "blackjack" => {
                app.blackjack = craps_terminal::blackjack::app::App::capture_replay(
                    serde_json::from_value(value)?,
                    reduced,
                )?
            }
            "xxxtreme-lightning-roulette" => {
                app.xxxtreme_lightning_roulette =
                    craps_terminal::xxxtreme_lightning_roulette::App::capture_replay(
                        serde_json::from_value(value)?,
                        reduced,
                    )?
            }
            "american-roulette" => {
                app.american_roulette = craps_terminal::american_roulette::App::capture_replay(
                    serde_json::from_value(value)?,
                    reduced,
                )?
            }
            "golden-wealth-baccarat" => {
                app.golden_wealth_baccarat =
                    craps_terminal::golden_wealth_baccarat::app::App::capture_replay(
                        serde_json::from_value(value)?,
                        reduced,
                    )?
            }
            "lightning-blackjack" => {
                app.lightning_blackjack =
                    craps_terminal::lightning_blackjack::app::App::capture_replay(
                        serde_json::from_value(value)?,
                        reduced,
                    )?;
            }
            "dream-catcher" => {
                app.dream_catcher = craps_terminal::dream_catcher::App::capture_replay(
                    serde_json::from_value(value)?,
                    reduced,
                )?;
            }
            "dragon-tiger" => {
                app.dragon_tiger = craps_terminal::dragon_tiger::app::App::capture_replay(
                    serde_json::from_value(value)?,
                    reduced,
                )?;
            }
            "mega-ball" => {
                app.mega_ball = craps_terminal::mega_ball::app::App::capture_replay(
                    serde_json::from_value(value)?,
                    reduced,
                )?;
            }
            _ => return Err("Unsupported capture game_id".into()),
        }
        app.select_game(&captured_game)?;
    }
    if let Some(id) = &game {
        app.select_game(id)?;
    }
    if let Some(path) = snapshot {
        if game.is_none() && replay.is_none() && scene != "selector" {
            app.select_game("craps")?;
        }
        if scene == "selector" {
            app.menu_visible = true;
        } else {
            if app.active_game_id() == Some("craps") && replay.is_none() {
                fixture(
                    &mut app.craps,
                    if matches!(scene.as_str(), "bet-menu" | "chip-menu" | "deal") {
                        "betting"
                    } else {
                        &scene
                    },
                )?;
            }
            match scene.as_str() {
                "deal" => {
                    match app.active_game_id() {
                        Some("baccarat") => {
                            app.baccarat
                                .place(craps_terminal::baccarat::rules::Bet::Player);
                            app.baccarat.start_deal(false);
                        }
                        Some("craps") => app.craps.start_roll(),
                        Some("lightning-baccarat") => {
                            app.lightning_baccarat
                                .place(craps_terminal::lightning_baccarat::rules::Bet::Player);
                            app.lightning_baccarat.start_deal(false);
                        }
                        Some("blackjack") => {
                            app.blackjack
                                .place(2, craps_terminal::blackjack::rules::Bet::Main);
                            app.blackjack.start_deal();
                        }
                        Some("xxxtreme-lightning-roulette") => {
                            app.xxxtreme_lightning_roulette.place(
                                craps_terminal::xxxtreme_lightning_roulette::rules::Bet::Straight(
                                    17,
                                ),
                            );
                            app.xxxtreme_lightning_roulette.start_spin();
                        }
                        Some("american-roulette") => {
                            app.american_roulette.place(
                                craps_terminal::american_roulette::rules::Bet::Straight(
                                    craps_terminal::american_roulette::rules::Pocket::DoubleZero,
                                ),
                            );
                            app.american_roulette.start_spin();
                        }
                        Some("golden-wealth-baccarat") => {
                            app.golden_wealth_baccarat
                                .place(craps_terminal::golden_wealth_baccarat::rules::Bet::Player);
                            app.golden_wealth_baccarat.start_deal(false);
                        }
                        Some("lightning-blackjack") => {
                            app.lightning_blackjack.place(100);
                            app.lightning_blackjack.start_deal();
                        }
                        Some("dream-catcher") => {
                            app.dream_catcher
                                .place(craps_terminal::dream_catcher::rules::Bet::One);
                            app.dream_catcher.start_spin();
                        }
                        Some("dragon-tiger") => {
                            app.dragon_tiger
                                .place(craps_terminal::dragon_tiger::rules::Bet::Dragon);
                            app.dragon_tiger.start_deal(false);
                        }
                        Some("mega-ball") => {
                            // One 1-cent card: the book admission accepts at K = 500k.
                            app.mega_ball.select_stake(0);
                            app.mega_ball.buy(1);
                            app.mega_ball.start();
                        }
                        _ => {}
                    }
                    app.tick(std::time::Duration::from_millis(at_ms));
                }
                "bet-menu" => app.key(crossterm::event::KeyEvent::new(
                    crossterm::event::KeyCode::Char('b'),
                    crossterm::event::KeyModifiers::NONE,
                )),
                "chip-menu" => app.key(crossterm::event::KeyEvent::new(
                    crossterm::event::KeyCode::Char('i'),
                    crossterm::event::KeyModifiers::NONE,
                )),
                _ => {}
            }
        }
        snapshot_svg(&mut app, size, &path)?;
        println!("Rendered {} × {} to {}", size.0, size.1, path.display());
        return Ok(());
    }
    craps_terminal::shell::run(&mut app)?;
    if app.theme_committed || app.theme != theme {
        if let Some(path) = preference_path {
            craps_terminal::preferences::save(&path, app.theme)?;
        }
    }
    Ok(())
}
/// The one economy every table shares (D80): the durable log for a play session, an
/// in-memory journal for a snapshot so rendering never writes to the player's log. A new
/// economy is a COREMINE instance and runs EDGE-2; an existing log keeps its own version.
fn open_economy(durable: bool) -> Result<Economy, Box<dyn std::error::Error>> {
    let path = durable
        .then(|| economy_log_path(|name| std::env::var_os(name)))
        .flatten();
    let Some(path) = path else {
        return Ok(Economy::genesis_under(
            PolicyVersion::COREMINE,
            Profile::Testnet,
            AtomicPerChip::CENTS,
            SystemClock,
        )?);
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(Economy::open_under(
        &path,
        PolicyVersion::COREMINE,
        AtomicPerChip::CENTS,
        SystemClock,
    )?)
}
fn fixture(app: &mut App, scene: &str) -> Result<(), String> {
    app.table.place(Bet::Pass, 1000)?;
    app.table.place(Bet::Field, 500)?;
    app.table.place(Bet::Hard(6), 500)?;
    app.table.place(Bet::Win(8), 1200)?;
    match scene {
        "betting" => {}
        "point" | "contracts" => {
            app.table.roll([3, 3])?;
            let id = app
                .table
                .wagers()
                .iter()
                .find(|w| w.bet == Bet::Pass)
                .unwrap()
                .id;
            app.table.odds(id, 1000)?;
            app.table.place(Bet::Come, 500)?;
            app.selected = Bet::Come;
            if scene == "contracts" {
                app.table.roll([2, 2])?;
                let id = app
                    .table
                    .wagers()
                    .iter()
                    .find(|w| w.bet == Bet::Come)
                    .unwrap()
                    .id;
                app.table.odds(id, 250)?;
            }
        }
        "win" => {
            app.table.roll([3, 3])?;
            app.table.roll([3, 3])?;
        }
        "seven-out" => {
            app.table.roll([3, 3])?;
            app.table.roll([3, 4])?;
        }
        "easy" => {
            app.table = Default::default();
            app.easy = true;
            app.selected = Bet::Win(6);
            app.table.place(Bet::Win(6), 600)?;
            app.table.place(Bet::Field, 500)?;
        }
        "learn" => {
            app.overlay = craps_terminal::craps::app::Overlay::Learn;
            app.selected = Bet::Hard(6);
            app.tutorial_total = 6;
            app.tutorial_hard = true;
        }
        _ => return Err("Unknown snapshot scene".into()),
    }
    Ok(())
}
fn snapshot_svg(
    app: &mut impl TerminalGame,
    size: (u16, u16),
    path: &std::path::Path,
) -> io::Result<()> {
    let mut term = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
    term.draw(|f| app.render(f, std::time::Duration::ZERO))
        .unwrap();
    let b = term.backend().buffer();
    let mut out = std::fs::File::create(path)?;
    writeln!(out,"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\"><rect width=\"100%\" height=\"100%\" fill=\"#0c1214\"/><g font-family=\"DejaVu Sans Mono,monospace\" font-size=\"14\">",size.0 as usize*9,size.1 as usize*18,size.0 as usize*9,size.1 as usize*18)?;
    for y in 0..size.1 {
        for x in 0..size.0 {
            let c = &b[(x, y)];
            let bg = color_hex(c.bg);
            let fg = color_hex(c.fg);
            writeln!(
                out,
                "<rect x=\"{}\" y=\"{}\" width=\"9\" height=\"18\" fill=\"{}\"/>",
                x as usize * 9,
                y as usize * 18,
                bg
            )?;
            if c.symbol() != " " {
                let symbol = c
                    .symbol()
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                writeln!(
                    out,
                    "<text x=\"{}\" y=\"{}\" fill=\"{}\">{}</text>",
                    x as usize * 9,
                    y as usize * 18 + 14,
                    fg,
                    symbol
                )?;
            }
        }
    }
    writeln!(out, "</g></svg>")?;
    let mut text = String::new();
    for y in 0..size.1 {
        for x in 0..size.0 {
            text.push_str(b[(x, y)].symbol());
        }
        text.push('\n');
    }
    std::fs::write(path.with_extension("txt"), text)?;
    Ok(())
}
fn color_hex(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Reset => "#0c1214".into(),
        Color::White => "#ffffff".into(),
        Color::Black => "#000000".into(),
        _ => "#dabab0".into(),
    }
}
