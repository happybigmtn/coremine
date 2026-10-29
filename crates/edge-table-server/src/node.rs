//! The node (spec "The Table Server": sessions, identities, limits per identity): every
//! writer's session on one ledger, and the identity gate every command passes.
//!
//! [`Node`] owns the [`Registry`], the browser's [`SessionTokens`], the per-identity
//! [`Limits`] and one [`TableServer`] session per writer identity, named after it. A
//! command arrives with the [`Principal`] its token authenticated, and the node
//!
//! 1. refuses it past the identity's rate (`rate_limit`, not recorded: a flood writes
//!    nothing),
//! 2. refuses it if the identity's role does not permit it (`role`: a watcher never bets,
//!    a status reader reaches no session at all), or if it would take the identity past
//!    a budget (`budget{…}`); both are recorded under the sender's name and emit no public
//!    event,
//! 3. otherwise executes it on the session, attributed to the sender, and counts the books
//!    it got admitted against the identity's budget.
//!
//! The node holds no socket: the runtime authenticates connections through it and hands it
//! every MCP request, socket call and status read in arrival order.
use crate::{
    backend::{BackendError, IdentityId, LedgerBackend},
    browser,
    game::GameRegistry,
    http,
    identity::{Identity as Registered, Registry, Role, SessionTokens},
    limits::Limits,
    mcp::{self, Mcp},
    projection::Projector,
    protocol::{EventBody, Refusal},
    server::{Command, Identity, Reply, TableServer},
    tournament::{Entrant, Tournaments},
    transcript::Record,
};
use craps_terminal::economy::clock::{Clock, ScriptedClock};
use serde_json::{json, Value};
use std::{collections::BTreeMap, time::Instant};

/// The rule of a command the sender's role does not permit.
pub const ROLE_RULE: &str = "role";

/// Opens a ledger handle for a new writer's session.
pub type Seats = Box<dyn FnMut(IdentityId) -> Result<Box<dyn LedgerBackend>, BackendError>>;

/// Who a request or socket acts as, and on which session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Principal {
    pub identity: IdentityId,
    /// The session's name (its writer's), absent for a status reader.
    pub session: Option<String>,
}

/// Why a token was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    /// No such token (or an expired session token): 401, socket close 4401.
    Unauthorized,
    /// A valid token whose role may not do this here: 403, socket close 4403.
    Forbidden,
}

/// An authenticated socket.
struct Socket {
    principal: Principal,
    expires: Instant,
}

/// The answer to one socket message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocketAnswer {
    Send(String),
    /// Close with this code (the session token expired, or the identity was revoked).
    Close(u16),
}

#[derive(Clone, Copy, Debug, Default)]
struct Counters {
    rate_limited: u64,
    role_refused: u64,
    budget_refused: u64,
}

/// The sessions, the limits and what executes commands on them; split from [`Node`] so a
/// transport can hold an executor while the node's MCP state is borrowed.
struct Floor {
    registry: Registry,
    limits: Limits,
    sessions: BTreeMap<String, TableServer>,
    seats: Seats,
    games: Box<dyn Fn() -> GameRegistry>,
    clock: ScriptedClock,
    /// The Coremine worker's status file every session's `miner_status` reads.
    miner_status: Option<std::path::PathBuf>,
    /// The node's projection worker every session's `project` uses, and the projection-CPU
    /// budget (milliseconds per minute) of an identity whose budgets set none.
    projection: Option<(Projector, u64)>,
    counters: BTreeMap<IdentityId, Counters>,
    /// Records written so far, per session.
    exported: BTreeMap<String, usize>,
    /// Sessions of revoked writers whose name was issued again, kept until their last
    /// records are exported.
    retired: Vec<TableServer>,
    /// Tournament Mode, when the node runs tournaments.
    tournaments: Option<Tournaments>,
    /// Transport sessions whose table tools act on a tournament session (`use_session`),
    /// by caller.
    routes: BTreeMap<String, String>,
}

impl Floor {
    /// The session named `name`, opened when its writer exists and has none yet.
    fn session(&mut self, name: &str) -> Option<&mut TableServer> {
        let writer = self
            .registry
            .named(name)
            .filter(|i| i.role == Role::Writer)?
            .clone();
        // A name issued again after its identity was revoked is a new identity: it gets a
        // session (and ledger seat) of its own, never its predecessor's.
        let current = self
            .sessions
            .get(name)
            .is_some_and(|server| server.identity().id == writer.key());
        if !current {
            let backend = (self.seats)(writer.key()).ok()?;
            let mut server = TableServer::new(
                backend,
                (self.games)(),
                actor(&writer),
                Box::new(self.clock.clone()),
            );
            if let Some(path) = &self.miner_status {
                server = server.with_miner_status(path.clone());
            }
            server = server.with_budgets(crate::run::RunBudgets {
                longest_run: writer.budgets.longest_run,
                max_profit_per_edge_hour: writer.budgets.max_profit_per_edge_hour,
                books_per_edge_hour: Some(writer.budgets.books_per_edge_hour),
            });
            if let Some((projector, default_ms)) = &self.projection {
                let cpu_ms = writer
                    .budgets
                    .projection_cpu_ms_per_minute
                    .unwrap_or(*default_ms);
                server = server.with_projection(projector.clone(), cpu_ms);
            }
            if let Some(previous) = self.sessions.insert(name.to_owned(), server) {
                self.retired.push(previous);
            }
        }
        self.sessions.get_mut(name)
    }

    /// Lets every session's Run executor take the steps that are due, counting the books
    /// its rounds got admitted against the writer's budget.
    fn tick(&mut self) -> usize {
        let edge_now = self.clock.now();
        let names: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, server)| server.run_open())
            .map(|(name, _)| name.clone())
            .collect();
        names
            .iter()
            .map(|name| self.tick_session(name, edge_now))
            .sum()
    }

    fn running(&self) -> bool {
        self.sessions.values().any(TableServer::run_open)
    }

    fn tick_session(
        &mut self,
        name: &str,
        edge_now: craps_terminal::economy::clock::UnixTime,
    ) -> usize {
        let Some(server) = self.sessions.get_mut(name) else {
            return 0;
        };
        let done = server.transcript().len();
        let steps = server.tick();
        if steps == 0 {
            return 0;
        }
        let writer = server.identity().id;
        let admitted = server.transcript()[done..]
            .iter()
            .flat_map(|record| record.events.iter())
            .filter(|e| matches!(e.body, EventBody::Accepted { .. }))
            .count() as u64;
        self.limits.count_books(writer, admitted, edge_now);
        steps
    }

    /// Moves every tournament to `now` (the dequeue time of the request about to run, or
    /// the ticker's); whether anything changed.
    fn tick_tournaments(&mut self, now: Instant) -> bool {
        self.tournaments
            .as_mut()
            .is_some_and(|tournaments| tournaments.tick(now))
    }

    /// When the ticker next has tournament work, on or after `now`.
    fn next_tournament_tick(&self, now: Instant) -> Option<Instant> {
        self.tournaments
            .as_ref()
            .and_then(|tournaments| tournaments.next_tick(now))
    }

    /// Answers `caller` with `outcome` on the session its table tools act on: its live
    /// tournament session, else `casino`.
    fn answer(
        &mut self,
        casino: &str,
        caller: &str,
        outcome: Result<serde_json::Value, Refusal>,
        now: Instant,
    ) -> Option<Reply> {
        if let (Some(session), Some(tournaments)) =
            (self.routes.get(caller).cloned(), self.tournaments.as_mut())
        {
            match tournaments.answer(&session, caller, outcome, now) {
                Ok(reply) => return Some(reply),
                Err(outcome) => return Some(self.session(casino)?.answer(caller, outcome)),
            }
        }
        Some(self.session(casino)?.answer(caller, outcome))
    }

    /// One of Tournament Mode's six tools, answered by the node: the identity's rate, its
    /// role (a watcher reads; registering is a writer's), then the module.
    fn tournament_tool(
        &mut self,
        sender: &Registered,
        principal: &Principal,
        caller: &str,
        command: Command,
        now: Instant,
    ) -> Option<Reply> {
        let session = principal.session.clone()?;
        let casino = if session.contains('@') {
            sender.name.clone()
        } else {
            session
        };
        if let Err(refusal) = self.limits.command(sender.key(), now) {
            self.counters.entry(sender.key()).or_default().rate_limited += 1;
            return self.answer(&casino, caller, Err(refusal), now);
        }
        if !sender.role.permits(command.name(), command.is_read()) {
            self.counters.entry(sender.key()).or_default().role_refused += 1;
            let refusal = Refusal::new(
                ROLE_RULE,
                format!("A {} may not {}", sender.role.name(), command.name()),
                None,
            );
            return self.answer(&casino, caller, Err(refusal), now);
        }
        let who = Entrant {
            identity: sender.key(),
            name: sender.name.clone(),
            label: sender.label.as_str().into(),
        };
        let outcome = match self.tournaments.as_mut() {
            None => Err(Refusal::new(
                "tournament_unavailable",
                "This Table Server runs no tournaments",
                None,
            )),
            Some(tournaments) => match command {
                Command::Tournaments => Ok(tournaments.listing(Some(who.identity), now)),
                Command::Register { tournament } => tournaments.register(&who, &tournament),
                Command::Unregister { tournament } => tournaments.unregister(&who, &tournament),
                Command::UseSession {
                    tournament: Some(tournament),
                } => tournaments.use_session(&who, &tournament).map(|session| {
                    self.routes.insert(caller.to_owned(), session.clone());
                    json!({"session": session, "tournament": tournament})
                }),
                Command::UseSession { tournament: None } => {
                    self.routes.remove(caller);
                    Ok(json!({"session": casino}))
                }
                Command::Standings { tournament, since } => {
                    tournaments.standings(tournament.as_deref(), Some(who.identity), since, now)
                }
                Command::Results { tournament } => {
                    tournaments.results(tournament.as_deref(), Some(who.identity))
                }
                _ => Err(Refusal::new(
                    "tournament_command",
                    "Not a tournament tool",
                    None,
                )),
            },
        };
        self.answer(&casino, caller, outcome, now)
    }

    /// A command for a tournament session `target`, from its entrant: the module's own rate
    /// bucket, allowlist and gate. A session that has left memory answers `tournament_over`
    /// on the casino session.
    fn on_tournament(
        &mut self,
        sender: &Registered,
        target: &str,
        caller: &str,
        command: Command,
        now: Instant,
    ) -> Option<Reply> {
        let actor = actor(sender);
        if let Some(reply) = self
            .tournaments
            .as_mut()
            .and_then(|tournaments| tournaments.execute(target, &actor, caller, command, now))
        {
            return Some(reply);
        }
        let casino = sender.name.clone();
        Some(
            self.session(&casino)?
                .answer(caller, Err(Tournaments::session_over(target))),
        )
    }

    fn execute(
        &mut self,
        principal: &Principal,
        caller: &str,
        command: Command,
        now: Instant,
    ) -> Option<Reply> {
        let sender = self.registry.get(principal.identity)?.clone();
        // tick(τ) runs with the request's dequeue time before the request (F21).
        self.tick_tournaments(now);
        if command.is_tournament() {
            return self.tournament_tool(&sender, principal, caller, command, now);
        }
        let session_name = principal.session.clone()?;
        let target = if session_name.contains('@') {
            Some(session_name.clone())
        } else {
            self.routes.get(caller).cloned()
        };
        if let Some(target) = target {
            return self.on_tournament(&sender, &target, caller, command, now);
        }
        // A reply shows every Run round that is due by now.
        self.session(&session_name)?;
        self.tick_session(&session_name, self.clock.now());
        // A commit asks for the books its next round submits: none when it resumes a held
        // round (MB-39), several for a game whose round admits several books (CR-17).
        let books = self
            .sessions
            .get(&session_name)
            .map_or(0, |server| server.books_asked(&command));
        let edge_now = self.clock.now();
        if let Err(refusal) = self.limits.command(sender.key(), now) {
            self.counters.entry(sender.key()).or_default().rate_limited += 1;
            return Some(self.session(&session_name)?.refuse(caller, refusal));
        }
        let gate = if sender.role.permits(command.name(), command.is_read()) {
            self.limits
                .books_fit(
                    sender.key(),
                    sender.budgets.books_per_edge_hour,
                    books,
                    edge_now,
                )
                .err()
                .map(|budget| {
                    self.counters
                        .entry(sender.key())
                        .or_default()
                        .budget_refused += 1;
                    Refusal::budget(budget)
                })
        } else {
            self.counters.entry(sender.key()).or_default().role_refused += 1;
            Some(Refusal::new(
                ROLE_RULE,
                format!("A {} may not {}", sender.role.name(), command.name()),
                None,
            ))
        };
        let reply = self
            .session(&session_name)?
            .execute_as(&actor(&sender), caller, command, gate);
        let admitted = self
            .sessions
            .get(&session_name)
            .and_then(|s| s.transcript().last())
            .map_or(0, |record| {
                record
                    .events
                    .iter()
                    .filter(|e| matches!(e.body, EventBody::Accepted { .. }))
                    .count() as u64
            });
        self.limits.count_books(sender.key(), admitted, edge_now);
        Some(reply)
    }
}

fn actor(identity: &Registered) -> Identity {
    Identity {
        id: identity.key(),
        name: identity.name.clone(),
        label: identity.label.as_str().into(),
    }
}

/// Every session of one Table Server and the gate in front of them.
pub struct Node {
    floor: Floor,
    tokens: SessionTokens,
    sockets: BTreeMap<String, Socket>,
    opened: u64,
    mcp: Mcp,
    backend: &'static str,
    started: i64,
}

impl Node {
    /// A node over `registry`, opening each writer's session on a handle from `seats` (the
    /// writers known now in the order they were issued, later ones when first used), each
    /// serving `project` through `projection`'s worker when given.
    #[must_use]
    pub fn new(
        registry: Registry,
        seats: Seats,
        games: impl Fn() -> GameRegistry + 'static,
        clock: ScriptedClock,
        backend: &'static str,
        miner_status: Option<std::path::PathBuf>,
        projection: Option<(Projector, u64)>,
    ) -> Self {
        let started = clock.now().0;
        let mut floor = Floor {
            registry,
            limits: Limits::default(),
            sessions: BTreeMap::new(),
            seats,
            games: Box::new(games),
            clock,
            miner_status,
            projection,
            counters: BTreeMap::new(),
            exported: BTreeMap::new(),
            retired: Vec::new(),
            tournaments: None,
            routes: BTreeMap::new(),
        };
        let writers: Vec<String> = floor
            .registry
            .identities()
            .iter()
            .filter(|i| i.role == Role::Writer)
            .map(|i| i.name.clone())
            .collect();
        for name in writers {
            floor.session(&name);
        }
        Self {
            floor,
            tokens: SessionTokens::default(),
            sockets: BTreeMap::new(),
            opened: 0,
            mcp: Mcp::new(),
            backend,
            started,
        }
    }

    /// Runs Tournament Mode on this node.
    #[must_use]
    pub fn with_tournaments(mut self, tournaments: Tournaments) -> Self {
        self.floor.tournaments = Some(tournaments);
        self
    }

    /// The ticker: moves every tournament to `now` with nobody connected (registration
    /// closes, the countdown opens, the horn sounds, prizes are paid). Returns whether
    /// anything changed.
    pub fn tick_tournaments(&mut self, now: Instant) -> bool {
        self.floor.tick_tournaments(now)
    }

    /// When [`Self::tick_tournaments`] next has work, on or after `now` (`now` when something
    /// is due); `None` without Tournament Mode. The runtime's ticker sleeps until then.
    #[must_use]
    pub fn next_tournament_tick(&self, now: Instant) -> Option<Instant> {
        self.floor.next_tournament_tick(now)
    }

    /// Lets every session's Run executor take the steps due on the presentation clock (the
    /// runtime calls this between requests, so a Run plays with nobody asking). Returns the
    /// steps taken.
    pub fn tick(&mut self) -> usize {
        self.floor.tick()
    }

    /// Whether any session has a Run open: while none does, [`Self::tick`] has nothing to do
    /// and the runtime waits for a request instead of ticking.
    #[must_use]
    pub fn running(&self) -> bool {
        self.floor.running()
    }

    /// Re-reads the registry if it changed, and forgets what revoked identities held.
    pub fn refresh(&mut self) {
        self.floor.registry.refresh();
        let registry = &self.floor.registry;
        self.tokens.retain(|id| registry.get(id).is_some());
    }

    /// The identity a bearer or session token belongs to.
    fn identify(&self, token: &str, now: Instant) -> Option<(Registered, Option<Instant>)> {
        if let Some(identity) = self.floor.registry.authenticate(token) {
            return Some((identity.clone(), None));
        }
        let (id, expires) = self.tokens.authenticate(token, now)?;
        Some((self.floor.registry.get(id)?.clone(), Some(expires)))
    }

    /// What `identity` acts on: a writer its own session, a watcher `wanted` (one of its
    /// sessions) or its first, a status reader nothing.
    fn principal(
        &mut self,
        identity: &Registered,
        wanted: Option<&str>,
    ) -> Result<Principal, Denied> {
        let session = match (&identity.role, wanted) {
            (Role::Writer, None) => identity.name.clone(),
            (Role::Writer, Some(name)) if name == identity.name => identity.name.clone(),
            (Role::Watcher { sessions }, None) => {
                sessions.first().cloned().ok_or(Denied::Forbidden)?
            }
            (Role::Watcher { sessions }, Some(name)) if sessions.iter().any(|s| s == name) => {
                name.to_owned()
            }
            // The entrant's own tournament session; a watcher never names one before final
            // (it is closed 4403), and it leaves memory at final.
            (Role::Writer, Some(name))
                if self
                    .floor
                    .tournaments
                    .as_ref()
                    .is_some_and(|t| t.owns(identity.key(), name)) =>
            {
                return Ok(Principal {
                    identity: identity.key(),
                    session: Some(name.to_owned()),
                });
            }
            _ => return Err(Denied::Forbidden),
        };
        self.floor.session(&session).ok_or(Denied::Forbidden)?;
        Ok(Principal {
            identity: identity.key(),
            session: Some(session),
        })
    }

    /// Authenticates a socket's first message and answers it: `{"authenticated": {caller,
    /// identity, session, writer, session_token, expires_in}}`, where `session_token` is the
    /// 15-minute token this socket (and a reconnect) authenticates with from now on.
    ///
    /// # Errors
    /// [`Denied`]: an unknown token or a role that has no session here.
    pub fn open_socket(&mut self, text: &str, now: Instant) -> Result<(String, String), Denied> {
        self.floor.tick_tournaments(now);
        let auth = browser::auth(text).ok_or(Denied::Unauthorized)?;
        let (identity, _) = self
            .identify(&auth.token, now)
            .ok_or(Denied::Unauthorized)?;
        let principal = self.principal(&identity, auth.session.as_deref())?;
        let (token, expires) = self
            .tokens
            .issue(identity.key(), now)
            .map_err(|_| Denied::Unauthorized)?;
        self.opened += 1;
        let caller = format!("ws-{}", self.opened);
        let session = principal.session.clone().unwrap_or_default();
        let writer = self
            .floor
            .registry
            .named(&session)
            .map(|writer| json!({"name": writer.name, "label": writer.label}));
        self.sockets
            .insert(caller.clone(), Socket { principal, expires });
        let welcome = json!({"authenticated": {
            "caller": caller,
            "identity": {
                "name": identity.name,
                "label": identity.label,
                "role": identity.role.name(),
            },
            "session": session,
            "writer": writer,
            "session_token": token,
            "expires_in": expires.saturating_duration_since(now).as_secs(),
        }});
        Ok((caller, welcome.to_string()))
    }

    /// One message on an authenticated socket: a refresh (a new session token) or a call.
    pub fn socket_message(&mut self, caller: &str, text: &str, now: Instant) -> SocketAnswer {
        let Some(socket) = self.sockets.get(caller) else {
            return SocketAnswer::Close(crate::websocket::close::UNAUTHORIZED);
        };
        let principal = socket.principal.clone();
        if socket.expires <= now || self.floor.registry.get(principal.identity).is_none() {
            self.sockets.remove(caller);
            return SocketAnswer::Close(crate::websocket::close::UNAUTHORIZED);
        }
        if browser::is_refresh(text) {
            // A refresh counts against the identity's rate like a command.
            if let Err(refusal) = self.floor.limits.command(principal.identity, now) {
                return SocketAnswer::Send(json!({ "refused": refusal }).to_string());
            }
            let Ok((token, expires)) = self.tokens.issue(principal.identity, now) else {
                return SocketAnswer::Close(1011);
            };
            if let Some(socket) = self.sockets.get_mut(caller) {
                socket.expires = expires;
            }
            return SocketAnswer::Send(
                json!({"session": {
                    "session_token": token,
                    "expires_in": expires.saturating_duration_since(now).as_secs(),
                }})
                .to_string(),
            );
        }
        let floor = &mut self.floor;
        let mut execute =
            |caller: &str, command: Command| floor.execute(&principal, caller, command, now);
        SocketAnswer::Send(browser::handle(&mut execute, caller, text))
    }

    /// Forgets a socket that closed.
    pub fn close_socket(&mut self, caller: &str) {
        self.sockets.remove(caller);
    }

    /// The bearer token of `request`'s `Authorization` header, and only there.
    fn bearer(request: &http::Message) -> Option<&str> {
        request
            .header("authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .map(str::trim)
    }

    /// Authenticates a request's bearer token for a role check.
    fn bearer_identity(&self, request: &http::Message, now: Instant) -> Result<Registered, Denied> {
        let token = Self::bearer(request).ok_or(Denied::Unauthorized)?;
        self.identify(token, now)
            .map(|(identity, _)| identity)
            .ok_or(Denied::Unauthorized)
    }

    /// One request to `/mcp`, authenticated by its bearer token.
    pub fn mcp(&mut self, request: &http::Message, now: Instant) -> mcp::Response {
        let denied = |status: u16| mcp::Response {
            status,
            session: None,
            body: None,
        };
        let identity = match self.bearer_identity(request, now) {
            Ok(identity) => identity,
            Err(Denied::Unauthorized) => return denied(401),
            Err(Denied::Forbidden) => return denied(403),
        };
        let principal = match self.principal(&identity, None) {
            Ok(principal) => principal,
            Err(Denied::Unauthorized) => return denied(401),
            Err(Denied::Forbidden) => return denied(403),
        };
        let session = request.header("mcp-session-id");
        let version = request.header("mcp-protocol-version");
        let floor = &mut self.floor;
        let mut execute =
            |caller: &str, command: Command| floor.execute(&principal, caller, command, now);
        match request.first.as_str() {
            "DELETE" => self.mcp.delete(identity.id, session),
            "POST" => self
                .mcp
                .post(&mut execute, identity.id, session, version, &request.body),
            _ => denied(405),
        }
    }

    /// `GET /status` for a status-reader token: the node's health, its identities (no
    /// token, no digest), their budgets, use and refusals, and its sessions.
    pub fn status(&mut self, request: &http::Message, now: Instant) -> (u16, Option<Value>) {
        match self.bearer_identity(request, now) {
            Err(Denied::Unauthorized) => return (401, None),
            Ok(identity) if identity.role != Role::Status => return (403, None),
            Err(Denied::Forbidden) => return (403, None),
            Ok(_) => {}
        }
        self.floor.tick_tournaments(now);
        let edge_now = self.floor.clock.now();
        let identities: Vec<Value> = self
            .floor
            .registry
            .identities()
            .iter()
            .map(|identity| {
                let counters = self
                    .floor
                    .counters
                    .get(&identity.key())
                    .copied()
                    .unwrap_or_default();
                let mut view = identity.public();
                view["used"] = json!({
                    "books_this_edge_hour": self.floor.limits.books_used(identity.key(), edge_now),
                });
                view["refused"] = json!({
                    "rate_limit": counters.rate_limited,
                    "role": counters.role_refused,
                    "budget": counters.budget_refused,
                });
                view
            })
            .collect();
        let sessions: Vec<Value> = self
            .floor
            .sessions
            .iter()
            .map(|(name, server)| {
                let state = server.snapshot();
                json!({
                    "name": name,
                    "writer": server.identity().name,
                    "label": server.identity().label,
                    "phase": state.phase,
                    "seq": state.seq,
                    "table": state.table.as_ref().map(|t| t.game.clone()),
                })
            })
            .collect();
        let body = json!({
            "schema": 1,
            "server": {
                "name": "edge-table-server",
                "version": env!("CARGO_PKG_VERSION"),
                "backend": self.backend,
                "started_at": self.started,
                "now": edge_now.0,
            },
            "limits": {
                "commands_per_second": crate::limits::RATE,
                "burst": crate::limits::BURST,
                "session_token_ttl_s": crate::identity::SESSION_TTL.as_secs(),
            },
            "identities": identities,
            "sessions": sessions,
            "sockets": self.sockets.len(),
            "tournaments": self.floor.tournaments.as_ref().map(|t| t.status(now)),
        });
        (200, Some(body))
    }

    /// The transcript records executed since the last call, in execution order (one job
    /// touches one session, so per-session order is execution order).
    pub fn new_records(&mut self) -> Vec<Record> {
        let mut records = Vec::new();
        for server in std::mem::take(&mut self.floor.retired) {
            let name = server.identity().name.clone();
            let done = self.floor.exported.remove(&name).unwrap_or(0);
            records.extend(server.transcript().iter().skip(done).cloned());
        }
        for (name, server) in &self.floor.sessions {
            let done = self.floor.exported.entry(name.clone()).or_insert(0);
            records.extend(server.transcript().iter().skip(*done).cloned());
            *done = server.transcript().len();
        }
        records
    }
}
