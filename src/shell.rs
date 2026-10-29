//! Shared terminal lifecycle and event clock. No Craps rules or money authority.
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyEvent, KeyEventKind, MouseEvent,
    },
    execute,
};
use ratatui::{DefaultTerminal, Frame};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);
pub trait TerminalGame {
    fn tick(&mut self, elapsed: Duration);
    fn render(&mut self, frame: &mut Frame, elapsed: Duration);
    fn key(&mut self, key: KeyEvent);
    fn mouse(&mut self, mouse: MouseEvent);
    fn resized(&mut self);
    fn quitting(&self) -> bool;
    fn presentation_paused(&self) -> bool {
        false
    }
    fn menu_requested(&self) -> bool {
        false
    }
    fn take_menu_request(&mut self) -> bool {
        false
    }
}
pub fn run(game: &mut impl TerminalGame) -> io::Result<()> {
    let interrupted = Arc::new(AtomicBool::new(false));
    let signal_ids = [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM]
        .into_iter()
        .map(|signal| signal_hook::flag::register(signal, interrupted.clone()))
        .collect::<io::Result<Vec<_>>>()?;
    let mut terminal = ratatui::init();
    let result = (|| {
        execute!(io::stdout(), EnableMouseCapture)?;
        event_loop(&mut terminal, game, &interrupted)
    })();
    let cleanup = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    for id in signal_ids {
        signal_hook::low_level::unregister(id);
    }
    result.and(cleanup)
}
fn event_loop(
    terminal: &mut DefaultTerminal,
    game: &mut impl TerminalGame,
    interrupted: &AtomicBool,
) -> io::Result<()> {
    let mut previous = Instant::now();
    let mut last_render = previous;
    loop {
        let now = Instant::now();
        let elapsed = now.duration_since(previous);
        previous = now;
        game.tick(elapsed);
        let render_elapsed = now.duration_since(last_render);
        last_render = now;
        terminal.draw(|f| game.render(f, render_elapsed))?;
        if game.quitting() || interrupted.load(Ordering::Relaxed) {
            break;
        }
        // Include drawing in the frame budget. Late frames resume immediately;
        // input can wake this wait early and retains its own monotonic timestamp.
        if event::poll(FRAME_INTERVAL.saturating_sub(now.elapsed()))? {
            // Consume a bounded burst in arrival order before drawing again.
            // A mnemonic+Enter sequence must not wait for a full table redraw
            // between every character. Bound the batch so rendering, clocks
            // and signal handling remain responsive under sustained input.
            for _ in 0..64 {
                let event = event::read()?;
                let event_at = Instant::now();
                let elapsed = event_at.duration_since(previous);
                let dispatch_elapsed = if matches!(event, Event::Mouse(_)) {
                    // Mouse coordinates depend on the last rendered scene.
                    // Earlier queued keys may have opened/closed a modal or
                    // changed layouts. Rebuild hit regions after advancing
                    // the existing clock, before interpreting the click.
                    game.tick(elapsed);
                    terminal.draw(|f| game.render(f, event_at.duration_since(last_render)))?;
                    last_render = event_at;
                    Duration::ZERO
                } else {
                    elapsed
                };
                if dispatch_timed_event(game, dispatch_elapsed, event) {
                    last_render = event_at;
                }
                previous = event_at;
                if game.quitting()
                    || interrupted.load(Ordering::Relaxed)
                    || !event::poll(Duration::ZERO)?
                {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// Charge the interval preceding an input to its existing session/modal state.
/// Changing focus must never charge an already elapsed pause to the resumed game.
pub fn dispatch_timed_event(game: &mut impl TerminalGame, elapsed: Duration, event: Event) -> bool {
    let was_paused = game.presentation_paused();
    game.tick(elapsed);
    match event {
        Event::Key(key) if key.kind != KeyEventKind::Release => game.key(key),
        Event::Mouse(mouse) => game.mouse(mouse),
        Event::Resize(..) => game.resized(),
        _ => {}
    }
    was_paused || game.presentation_paused()
}
