//! The house view from economy state, for a fixed journal: genesis and a scripted sequence
//! of American Roulette books played through the wallet across closed hours, then read
//! through the terminal `App` seated at that wallet. Every figure the terminal shows (the F5 quote inspector's house rows, the F2
//! account view's band and its backstops) appears in the view unchanged, and the figures the
//! terminal does not show yet agree with the ledger's own projections and with ECONOMY §3.4's
//! rules.
use craps_terminal::{
    american_roulette::{
        app::App,
        economy as roulette,
        rules::{Bet, Pocket, Round},
    },
    economy::{
        account_ui::AccountSnapshot,
        adapter::{Play, Wallet},
        clock::{ScriptedClock, UnixTime},
        journal::events::HouseBand,
        owner::Economy,
        units::Cents,
    },
    presentation::money,
    shell::TerminalGame,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use edge_table_server::house_view::{Band, HouseView};
use ratatui::{backend::TestBackend, Terminal};
use std::{collections::BTreeMap, time::Duration};

const ORIGIN: i64 = 1_792_108_800;

fn key(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn screen(app: &mut App) -> String {
    let (width, height) = (200, 120);
    let mut terminal =
        Terminal::new(TestBackend::new(width, height)).unwrap_or_else(|e| unreachable!("{e}"));
    terminal
        .draw(|frame| TerminalGame::render(app, frame, Duration::ZERO))
        .unwrap_or_else(|e| unreachable!("{e}"));
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// One book (target, stake in cents) and the pocket the scripted draw gives it.
type Scripted = (&'static [(Bet, i64)], Pocket);

/// The fixed journal: three hours of books, each hour then closed, and a fourth book in the
/// open hour. The pockets are scripted, so the journal is the same on every run.
const BOOKS: [Scripted; 4] = [
    (
        &[(Bet::Red, 500), (Bet::Straight(Pocket::Number(17)), 100)],
        Pocket::Number(17),
    ),
    (
        &[
            (Bet::Dozen(2), 2_500),
            (Bet::Straight(Pocket::Number(0)), 50),
        ],
        Pocket::DoubleZero,
    ),
    (
        &[
            (Bet::Column(3), 500),
            (Bet::Five, 100),
            (Bet::Split([Pocket::Number(0), Pocket::DoubleZero]), 50),
        ],
        Pocket::Number(0),
    ),
    (&[(Bet::Red, 500)], Pocket::Number(2)),
];

fn journal() -> (App, Wallet, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(ORIGIN));
    let wallet = Wallet::new(
        Economy::genesis(clock.clone()).unwrap_or_else(|e| unreachable!("genesis: {e}")),
    );
    for (hour, (book, pocket)) in BOOKS.iter().enumerate() {
        let stakes: BTreeMap<Bet, i64> = book.iter().copied().collect();
        let round = Round { number: *pocket };
        let gross: i64 = stakes
            .iter()
            .map(|(bet, stake)| stake * i64::from(round.return_multiple(*bet)))
            .sum();
        let play = wallet
            .play(roulette::request(&stakes), &roulette::rules(), || {
                ((), Cents(gross))
            })
            .unwrap_or_else(|e| unreachable!("book {hour}: {e}"));
        assert!(matches!(play, Play::Settled { .. }), "book {hour} settled");
        if hour < 3 {
            clock.advance(3_600);
            wallet
                .tick()
                .unwrap_or_else(|e| unreachable!("hour {hour}: {e}"));
        }
    }
    let app = App::new(38, true).with_wallet(wallet.clone());
    (app, wallet, clock)
}

fn view(wallet: &Wallet) -> HouseView {
    HouseView::from_economy(&wallet.economy()).unwrap_or_else(|e| unreachable!("{e}"))
}

#[test]
fn the_f5_house_rows_show_the_views_figures() {
    let (mut app, wallet, _) = journal();
    let view = view(&wallet);
    app.selected = Bet::Red;
    key(&mut app, KeyCode::F(5));
    let rendered = screen(&mut app);
    let m = view.policy.multiplier_hundredths;
    for row in [
        format!("κ = {} · m = {}.{:02}", view.policy.kappa, m / 100, m % 100),
        format!("Band: {}", view.band.label()),
        format!("Queue debt: {}", money(view.custody.queue_debt)),
        format!("Queue fund: {}", money(view.custody.queue_fund)),
        format!("Notes left: {}", money(view.custody.note_room)),
        format!("Standby room: {}", money(view.custody.standby_room)),
        format!("Treasury spare: {}", money(view.custody.treasury_spare)),
    ] {
        assert!(rendered.contains(&row), "F5 lacks {row:?}:\n{rendered}");
    }
}

#[test]
fn the_account_view_band_and_backstops_are_the_views() {
    let (mut app, wallet, _) = journal();
    let view = view(&wallet);
    let economy = wallet.economy();
    let snapshot =
        AccountSnapshot::read(&economy, economy.player()).unwrap_or_else(|e| unreachable!("{e}"));
    let band = match snapshot.band {
        HouseBand::Stalled => Band::Stalled,
        HouseBand::Queued => Band::Queued,
        HouseBand::Underwater => Band::Underwater,
        HouseBand::Rebuilding => Band::Rebuilding,
        HouseBand::BuildingBuffer => Band::BuildingBuffer,
        HouseBand::Healthy => Band::Healthy,
    };
    assert_eq!(view.band, band);
    assert_eq!(view.custody.queue_fund, snapshot.backstops.fund.0);
    assert_eq!(view.custody.treasury, snapshot.backstops.treasury.0);
    assert_eq!(
        view.custody.treasury_spare,
        snapshot.backstops.treasury_spare.0
    );
    assert_eq!(view.custody.note_room, snapshot.backstops.note_room.0);
    assert_eq!(view.custody.standby_room, snapshot.backstops.standby_room.0);
    assert_eq!(view.policy.multiplier_hundredths, snapshot.multiplier.0);
    drop(economy);
    key(&mut app, KeyCode::F(2));
    let rendered = screen(&mut app);
    let heading = format!("ACCOUNT · {}", view.band.label().to_uppercase());
    assert!(
        rendered.contains(&heading),
        "F2 lacks {heading:?}:\n{rendered}"
    );
}

#[test]
fn capacity_buffer_and_custody_reconcile_with_the_ledger() {
    let (_app, wallet, _) = journal();
    let view = view(&wallet);
    let economy = wallet.economy();
    let state = economy.state();
    let cents = |c: Result<Cents, _>| c.map_or_else(|e| unreachable!("{e:?}"), |c: Cents| c.0);
    assert_eq!(view.capacity.k, cents(state.capacity()));
    assert_eq!(view.capacity.k_min, 2_500_000, "K_min is 25,000 CHIP");
    assert!(view.capacity.k >= view.capacity.k_min);
    assert_eq!(
        view.capacity.hour_start,
        state.exposure.hour_start_capacity.0
    );
    assert_eq!(view.capacity.anchor, state.model.anchor.0);
    assert_eq!(view.buffer.equity, cents(state.equity()));
    assert_eq!(view.buffer.floor, cents(state.floor()));
    assert_eq!(
        view.buffer.floor,
        view.buffer.achieved + view.buffer.retained,
        "the floor is A + R"
    );
    assert_eq!(
        view.buffer.target,
        view.buffer
            .buffer
            .max(u128::try_from(view.buffer.donated_floor).unwrap_or(0)),
        "T = max(K0, B)"
    );
    assert_eq!(view.custody.queue_debt, cents(state.queue_debt()));
    // Invariant 1 on the view's own figures: nothing is held twice or lost.
    let c = &view.custody;
    assert_eq!(
        c.external_in - c.external_out,
        c.participants_available
            + c.participants_locked
            + c.house_cash
            + c.treasury
            + c.queue_fund
            + c.holder_pool
            + c.queue_paid_unclaimed
    );
    assert!(c.participants_available > 0 && c.house_cash > 0);
    assert_eq!(
        view.as_of,
        economy.journal().head().map_or(0, |(seq, _)| seq.0)
    );
}

#[test]
fn limits_are_the_admission_rooms_of_economy_section_3_4() {
    let (_app, wallet, _) = journal();
    let view = view(&wallet);
    let k = view.capacity.k;
    assert_eq!(view.limits.book_max_profit, k / 50, "A1: K/50 per book");
    assert_eq!(view.limits.house_room, k - view.limits.house_open, "A4");
    let roulette = view
        .limits
        .tables
        .iter()
        .find(|t| t.game == "american-roulette")
        .unwrap_or_else(|| unreachable!("the roulette table is listed"));
    assert_eq!(view.limits.tables.len(), 11, "every table");
    assert!(roulette.hour_accepted > 0, "the open hour accepted a book");
    assert_eq!(
        roulette.hour_room,
        view.capacity.hour_start / 10 - roulette.hour_accepted,
        "A2: K at the hour's start / 10 per table per hour"
    );
    assert_eq!(roulette.open, 0, "every book settled");
    assert_eq!(roulette.open_room, k / 10 - roulette.open, "A3");
    let total: i64 = view.limits.tables.iter().map(|t| t.open).sum();
    assert_eq!(view.limits.house_open, total);
}

#[test]
fn the_view_serializes_for_the_dashboard() {
    let (_app, wallet, _) = journal();
    let view = view(&wallet);
    let json = serde_json::to_value(&view).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(
        json["band"], "rebuilding",
        "the fixed journal leaves equity below the floor"
    );
    let back: HouseView = serde_json::from_value(json).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(back, view);
}

#[test]
fn a_coremine_instance_shows_its_own_registers_k_min() {
    use craps_terminal::economy::{
        quote::policy::{PolicyVersion, Profile},
        units::AtomicPerChip,
    };
    // CM-13: EDGE-2's resized register has K_min = 16,500 COREMINE (ECONOMY §3.13).
    let economy = Economy::genesis_under(
        PolicyVersion::COREMINE,
        Profile::Testnet,
        AtomicPerChip::CENTS,
        ScriptedClock::at(UnixTime(ORIGIN)),
    )
    .unwrap_or_else(|e| unreachable!("genesis: {e}"));
    let view = HouseView::from_economy(&economy).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(view.capacity.k_min, 1_650_000);
    assert_eq!(view.capacity.k, 32_900_000, "K = K0 at genesis");
}
