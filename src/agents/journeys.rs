//! Demand emits keys and observes screens. All chance and settlement stay in the tables.
use super::{
    observe::observe,
    population::Archetype,
    runner::{Runner, Session, GAMES},
    AgentError,
};
use crate::economy::units::{Cents, Multiplier};
use rand::Rng;

pub(super) fn hour(
    runner: &mut Runner,
    index: usize,
    hour: u16,
    time: i64,
) -> Result<(), AgentError> {
    let session = &mut runner.sessions[index];
    let arch = session.identity.archetype;
    let Some(mut game) = planned_game(session, index, hour) else {
        return Ok(());
    };
    let seen = observe(&mut session.app)?;
    if seen.available < Cents(100) {
        return Ok(());
    }
    if arch == Archetype::BoostChaser && seen.posted_multiplier > Multiplier::ONE {
        game = 5;
    }
    if seen.locked > Cents::ZERO {
        let current_game = session.current_game;
        return finish(runner, index, current_game, time);
    }
    select(runner, index, game, time)?;
    let chip = chip(game, arch);
    keys(runner, index, time, &["i", chip, "enter"])?;
    compose(runner, index, time, game, arch)?;
    keys(runner, index, time, &["space"])?;
    if arch == Archetype::LongPending && game == 0 {
        return Ok(());
    }
    finish(runner, index, game, time)
}
fn planned_game(session: &mut Session, index: usize, hour: u16) -> Option<usize> {
    let arch = session.identity.archetype;
    if arch == Archetype::Inactive || (arch == Archetype::LateEntrant && hour < 24) {
        return None;
    }
    // Coverage journeys are declared demand, not forced outcomes or extra identities.
    let coverage = hour == 0 && index < 11;
    if !coverage && !active(arch, hour, session.policy.random_range(0..100_u8)) {
        return None;
    }
    Some(if coverage {
        index
    } else if arch == Archetype::Human {
        usize::from(hour / 6) % 11
    } else {
        choose(arch, session.policy.random_range(0..11))
    })
}
fn chip(game: usize, arch: Archetype) -> &'static str {
    // The literal menu grammar retains each table's public minimum.
    if game == 1 || game == 3 {
        "2"
    } else if matches!(arch, Archetype::HighRoller | Archetype::Whale) {
        "4"
    } else {
        "1"
    }
}

fn active(arch: Archetype, hour: u16, roll: u8) -> bool {
    match arch {
        Archetype::Human => hour.is_multiple_of(6),
        Archetype::Grinder => roll < 30,
        Archetype::Casual | Archetype::HighRoller | Archetype::Whale => roll < 12,
        Archetype::CrapsContract | Archetype::BoostChaser | Archetype::LongPending => roll < 25,
        Archetype::Inactive => false,
        Archetype::LongShot
        | Archetype::SideBetFan
        | Archetype::LateEntrant
        | Archetype::CoveredBook
        | Archetype::Hedger
        | Archetype::Splitter => roll < 20,
        Archetype::Sniper => hour % 24 == 23,
    }
}
fn choose(arch: Archetype, random: usize) -> usize {
    match arch {
        Archetype::CrapsContract | Archetype::LongPending | Archetype::Hedger => 0,
        Archetype::BoostChaser => 7,
        Archetype::LongShot | Archetype::CoveredBook => 5,
        Archetype::SideBetFan => 1,
        Archetype::Human
        | Archetype::Casual
        | Archetype::Grinder
        | Archetype::HighRoller
        | Archetype::Inactive
        | Archetype::Whale
        | Archetype::LateEntrant
        | Archetype::Splitter
        | Archetype::Sniper => random,
    }
}
fn mnemonic(game: usize, arch: Archetype) -> &'static str {
    match game {
        0 | 1 | 2 | 6 => "p",
        3 | 7 => "m",
        5 if arch == Archetype::LongShot => "17",
        8 => "1",
        9 => "d",
        10 => "o",
        _ => "r",
    }
}
fn select(r: &mut Runner, index: usize, game: usize, time: i64) -> Result<(), AgentError> {
    let session = &mut r.sessions[index];
    let catalog = session
        .app
        .catalog
        .iter()
        .position(|e| e.game_id == GAMES[game])
        .ok_or_else(|| AgentError::Config("game missing from catalog".into()))?
        + 1;
    let opened = session.opened;
    session.opened = true;
    session.current_game = game;
    if opened {
        r.dispatch(Some(index), time, Some("f1"), 0)?;
    }
    for c in catalog.to_string().chars() {
        r.dispatch(Some(index), time, Some(&c.to_string()), 0)?;
    }
    r.dispatch(Some(index), time, Some("enter"), 0)?;
    // Boosted first-play guidance is closed with its documented Escape key.
    let text = observe(&mut r.sessions[index].app)?
        .screen
        .to_ascii_lowercase();
    if text.contains("esc close") || text.contains("esc skip") || text.contains("first-play") {
        r.dispatch(Some(index), time, Some("escape"), 0)?;
    }
    Ok(())
}
fn finish(r: &mut Runner, index: usize, game: usize, time: i64) -> Result<(), AgentError> {
    // Fixed public presentation ticks, with bounded human decisions from visible controls.
    for step in 0..32 {
        r.dispatch(Some(index), time, None, 10_000)?;
        let observation = observe(&mut r.sessions[index].app)?;
        let text = observation.screen.to_ascii_lowercase();
        if observation.locked == Cents::ZERO {
            break;
        }
        decisions(r, index, game, time, &text)?;
        if game != 0 && step >= 7 {
            break;
        }
        if text.contains("space continue") || text.contains("space reveal") {
            r.dispatch(Some(index), time, Some("space"), 0)?;
        }
    }
    Ok(())
}
fn decisions(
    r: &mut Runner,
    index: usize,
    game: usize,
    time: i64,
    text: &str,
) -> Result<(), AgentError> {
    if game == 0 {
        r.dispatch(Some(index), time, Some("space"), 0)?;
    }
    if game == 3 || game == 7 {
        if text.contains("insurance") && text.contains("decline") {
            keys(r, index, time, &["b", "n", "enter"])?;
        }
        if text.contains("stand") {
            keys(r, index, time, &["b", "s", "enter"])?;
        }
    }
    Ok(())
}

fn keys(r: &mut Runner, index: usize, time: i64, keys: &[&str]) -> Result<(), AgentError> {
    for key in keys {
        r.dispatch(Some(index), time, Some(key), 0)?;
    }
    Ok(())
}

fn compose(
    r: &mut Runner,
    index: usize,
    time: i64,
    game: usize,
    arch: Archetype,
) -> Result<(), AgentError> {
    let targets = targets(game, arch);
    for target in targets {
        keys(r, index, time, &["b"])?;
        for c in target.chars() {
            r.dispatch(Some(index), time, Some(&c.to_string()), 0)?;
        }
        keys(r, index, time, &["enter"])?;
    }
    Ok(())
}

// Pure exhaustive preference mapping; keyboard composition is handled separately.
fn targets(game: usize, arch: Archetype) -> Vec<&'static str> {
    match arch {
        Archetype::SideBetFan if game == 1 => vec!["p", "p", "pp"],
        Archetype::CoveredBook if game == 5 => vec!["r", "b", "0", "00"],
        Archetype::Hedger if game == 0 => vec!["p", "dp"],
        Archetype::Splitter => vec![mnemonic(game, arch), mnemonic(game, arch)],
        Archetype::Human
        | Archetype::Casual
        | Archetype::Grinder
        | Archetype::HighRoller
        | Archetype::LongShot
        | Archetype::SideBetFan
        | Archetype::CrapsContract
        | Archetype::BoostChaser
        | Archetype::Inactive
        | Archetype::Whale
        | Archetype::LateEntrant
        | Archetype::CoveredBook
        | Archetype::Hedger
        | Archetype::Sniper
        | Archetype::LongPending => vec![mnemonic(game, arch)],
    }
}
