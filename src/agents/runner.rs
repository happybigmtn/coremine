use super::{
    config::RunConfig,
    invariants::Monitor,
    observe::{digest_screen, final_state, screen},
    population::{archetype, Archetype, Identity},
    seeds::{derive_seed, engine_seed, game_domain},
    transcript::{Evidence, InputRecord},
    AgentError,
};
use crate::{
    casino::{CasinoApp, GameSeeds},
    economy::{
        adapter::Wallet,
        clock::{ScriptedClock, UnixTime},
        journal::{events::Envelope, ledger::Genesis},
        owner::{Economy, QualificationSeed, NATIVE_QUALIFICATION_PROTOCOL},
    },
    shell::{dispatch_timed_event, TerminalGame},
};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
use std::time::Duration;

/// Constructor index order is the original `CasinoApp` game seed order, not catalog order.
pub(super) const GAMES: [&str; 11] = [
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
pub(super) struct Session {
    pub app: CasinoApp,
    pub identity: Identity,
    pub policy: StdRng,
    pub opened: bool,
    pub current_game: usize,
}
pub(super) struct Runner {
    pub config: RunConfig,
    pub clock: ScriptedClock,
    pub wallet: Wallet,
    pub sessions: Vec<Session>,
    pub monitor: Monitor,
    pub transcript: Vec<InputRecord>,
    pub next_event: usize,
}
impl Runner {
    pub fn new(config: &RunConfig) -> Result<Self, AgentError> {
        config.validate()?;
        let clock = ScriptedClock::at(UnixTime(config.genesis));
        let seed = QualificationSeed::new(derive_seed(
            config.seed_family,
            config.root_seed,
            "native-chance",
            "qualification",
            "all",
            0,
        ));
        let wallet = Wallet::new(Economy::genesis_qualification(clock.clone(), seed)?);
        let genesis = Genesis::of(wallet.economy().quotes().policy())?;
        let mut sessions = Vec::new();
        for index in 0..=usize::from(config.agents) {
            let account = if index == 0 {
                wallet.account()
            } else {
                wallet.economy_mut().open_account()?
            };
            let identity = Identity {
                name: if index == 0 {
                    "human".into()
                } else {
                    format!("agent-{index:03}")
                },
                account: account.0,
                archetype: if index == 0 {
                    Archetype::Human
                } else {
                    archetype(index - 1)
                },
            };
            let seeds = GAMES.map(|game| {
                engine_seed(derive_seed(
                    config.seed_family,
                    config.root_seed,
                    "game",
                    &identity.name,
                    &game_domain(game),
                    0,
                ))
            });
            let policy = StdRng::from_seed(derive_seed(
                config.seed_family,
                config.root_seed,
                "policy",
                &identity.name,
                "",
                0,
            ));
            let app = CasinoApp::with_wallet_and_seeds(
                wallet.for_account(account)?,
                GameSeeds::new(seeds),
                true,
            );
            sessions.push(Session {
                app,
                identity,
                policy,
                opened: false,
                current_game: 0,
            });
        }
        let mut runner = Self {
            config: config.clone(),
            clock,
            wallet,
            sessions,
            monitor: Monitor::new(genesis),
            transcript: Vec::new(),
            next_event: 0,
        };
        let rows = runner.wallet.economy().log().to_vec();
        runner
            .monitor
            .consume(&rows, runner.wallet.economy().quotes())?;
        runner.next_event = rows.len();
        Ok(runner)
    }
    pub fn dispatch(
        &mut self,
        identity: Option<usize>,
        time: i64,
        key: Option<&str>,
        elapsed_ms: u64,
    ) -> Result<InputRecord, AgentError> {
        if time < self.config.genesis || self.transcript.last().is_some_and(|r| time < r.time) {
            return Err(AgentError::Config("nonmonotone input clock".into()));
        }
        self.clock.set(UnixTime(time));
        let mut notices = Vec::new();
        let digest = if let Some(index) = identity {
            let session = self
                .sessions
                .get_mut(index)
                .ok_or_else(|| AgentError::Config("unknown session".into()))?;
            let dt = Duration::from_millis(elapsed_ms);
            if let Some(key) = key {
                dispatch_timed_event(&mut session.app, dt, Event::Key(parse_key(key)?));
            } else {
                session.app.tick(dt);
            }
            let visible = screen(&mut session.app)?;
            notices = visible
                .lines()
                .filter(|line| {
                    let lower = line.to_ascii_lowercase();
                    [
                        "refus",
                        "error",
                        "invalid",
                        "insufficient",
                        "minimum",
                        "above maximum",
                    ]
                    .iter()
                    .any(|word| lower.contains(word))
                })
                .map(|line| line.trim().to_owned())
                .collect();
            Some(digest_screen(&visible))
        } else {
            if key.is_some() || elapsed_ms != 0 {
                return Err(AgentError::Config("scheduler cannot press a key".into()));
            }
            self.wallet.economy_mut().tick()?;
            None
        };
        let economy = self.wallet.economy();
        let rows = economy.log()[self.next_event..].to_vec();
        self.next_event += rows.len();
        let record = InputRecord {
            ordinal: self.transcript.len(),
            identity,
            time,
            key: key.map(str::to_owned),
            elapsed_ms,
            events: rows,
            screen_digest: digest,
            notices,
        };
        self.transcript.push(record.clone());
        self.monitor.consume(&record.events, economy.quotes())?;
        Ok(record)
    }
    pub fn evidence(self) -> Result<Evidence, AgentError> {
        let final_state = final_state(&self.wallet)?;
        let economy = self.wallet.economy().log().to_vec();
        let coverage = coverage(&economy, &self.sessions);
        let mut seed_domains: std::collections::BTreeMap<_, _> = GAMES
            .into_iter()
            .map(|game| (game.to_owned(), game_domain(game)))
            .collect();
        seed_domains.insert("native-chance".into(), NATIVE_QUALIFICATION_PROTOCOL.into());
        Ok(Evidence {
            format: super::transcript::FORMAT.into(),
            config: self.config,
            seed_domains,
            identities: self.sessions.into_iter().map(|s| s.identity).collect(),
            transcript: self.transcript,
            economy,
            final_state,
            invariants: self.monitor.report,
            coverage,
            limitations: limitations(),
        })
    }
}
fn parse_key(value: &str) -> Result<KeyEvent, AgentError> {
    let special = [
        ("enter", KeyCode::Enter),
        ("space", KeyCode::Char(' ')),
        ("escape", KeyCode::Esc),
        ("f1", KeyCode::F(1)),
        ("up", KeyCode::Up),
        ("down", KeyCode::Down),
        ("left", KeyCode::Left),
        ("right", KeyCode::Right),
        ("tab", KeyCode::Tab),
    ];
    let code = if let Some((_, code)) = special.into_iter().find(|(name, _)| *name == value) {
        code
    } else {
        let mut chars = value.chars();
        let character = chars
            .next()
            .ok_or_else(|| AgentError::Config("empty key".into()))?;
        if chars.next().is_some() {
            return Err(AgentError::Config(format!("unknown key {value}")));
        }
        KeyCode::Char(character)
    };
    Ok(KeyEvent::new(code, KeyModifiers::NONE))
}
fn coverage(rows: &[Envelope], sessions: &[Session]) -> std::collections::BTreeMap<String, u64> {
    let mut out = std::collections::BTreeMap::new();
    for s in sessions {
        *out.entry(format!("archetype:{:?}", s.identity.archetype))
            .or_default() += 1;
    }
    for row in rows {
        count_event(row, rows, sessions, &mut out);
    }
    out
}
fn count_event(
    row: &Envelope,
    rows: &[Envelope],
    sessions: &[Session],
    out: &mut std::collections::BTreeMap<String, u64>,
) {
    if let crate::economy::journal::events::EconomicEvent::Refused(e) = &row.event {
        *out.entry(format!("refused:{:?}", e.reason)).or_default() += 1;
    }
    if let crate::economy::journal::events::EconomicEvent::Accepted(e) = &row.event {
        *out.entry(format!("accepted:{}", e.table)).or_default() += 1;
        if let Some(session) = sessions.iter().find(|s| s.identity.account == e.account.0) {
            *out.entry(format!(
                "accepted_archetype:{:?}",
                session.identity.archetype
            ))
            .or_default() += 1;
        }
    }
    if let crate::economy::journal::events::EconomicEvent::Settled(e) = &row.event {
        let game = rows.iter().find_map(|r| {
            if let crate::economy::journal::events::EconomicEvent::Accepted(a) = &r.event {
                (a.book == e.book).then_some(a.table)
            } else {
                None
            }
        });
        if let Some(game) = game {
            *out.entry(format!("settled:{game}")).or_default() += 1;
        }
    }
}
/// Runs scheduled public keyboard journeys. No economic verdict is inferred from one seed.
/// # Errors
/// Invalid configuration, I/O, economy refusal of an internal boundary or invariant failure.
pub fn run(config: &RunConfig) -> Result<Evidence, AgentError> {
    let mut runner = Runner::new(config)?;
    schedule(&mut runner)?;
    runner.evidence()
}

fn schedule(runner: &mut Runner) -> Result<(), AgentError> {
    let config = runner.config.clone();
    let mut scheduler = StdRng::from_seed(derive_seed(
        config.seed_family,
        config.root_seed,
        "scheduler",
        "",
        "",
        0,
    ));
    for hour in 0..config.hours {
        let time = config.genesis + i64::from(hour) * 3600;
        runner.dispatch(None, time, None, 0)?;
        let mut order = (0..runner.sessions.len()).collect::<Vec<_>>();
        order.shuffle(&mut scheduler);
        for index in order {
            super::journeys::hour(runner, index, hour, time)?;
        }
    }
    runner.dispatch(
        None,
        config.genesis + i64::from(config.hours) * 3600,
        None,
        0,
    )?;
    Ok(())
}

pub(super) fn run_to(config: &RunConfig, out: &std::path::Path) -> Result<Evidence, AgentError> {
    let mut runner = Runner::new(config)?;
    if let Err(error) = schedule(&mut runner) {
        std::fs::create_dir_all(out)?;
        let economy = runner.wallet.economy();
        std::fs::write(
            out.join("partial-economy.jsonl"),
            crate::economy::journal::store::to_jsonl(economy.log())?,
        )?;
        let text = runner
            .transcript
            .iter()
            .map(serde_json::to_string)
            .collect::<Result<Vec<_>, _>>()?
            .join("\n");
        std::fs::write(out.join("partial-transcript.jsonl"), text)?;
        std::fs::write(
            out.join("failure.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "error":error.to_string(), "config":config,
                "completed_checks":runner.monitor.report, "aggregate":economy.state()
            }))?,
        )?;
        return Err(error);
    }
    runner.evidence()
}

fn limitations() -> Vec<String> {
    [
        concat!(
            "Native chance uses explicit in-memory Testnet qualification entropy, ",
            "never public entropy."
        ),
        "Harness qualification only; multi-seed Stage2 BR/TR and load qualification remain open.",
        concat!(
            "48h integer demand fixture adapts simulator archetypes; ",
            "not its many-month population timing."
        ),
        concat!(
            "Keyboard claim/withdraw account overlays are not implemented; ",
            "harness never bypasses them with owner commands."
        ),
        concat!(
            "Invariant13 checks all active authored registry edge bands and sealed quotes; ",
            "exhaustive authored-model qualification remains economic-guard/par-sheet work."
        ),
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}
