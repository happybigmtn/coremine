//! The agent protocol's tool grammar (ADR 0007), shared by every transport: the tool list
//! with its input schemas, and [`command`], which turns one tool call into the semantic
//! [`Command`] the core executes. MCP (`tools/call`) and the browser's WebSocket carry the
//! same tool names and arguments, so a browser gesture and an agent's call compile to the
//! same command by the same code.
use crate::{
    protocol::Rate,
    server::{Command, ProjectArgs},
};
use craps_terminal::economy::{quote::types::QuoteRequest, run_projection::MAX_RUNS};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenTable {
    game: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectChip {
    value: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    target: String,
    chips: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlaceNeighbours {
    centre: String,
    count: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    target: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Quote {
    target: Option<String>,
}

/// The racetrack's neighbour count when a call names none (spec "Gestures": default 2).
pub const DEFAULT_NEIGHBOURS: u8 = 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Commit {
    quote_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetRate {
    rate: Rate,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetLimit {
    limit: crate::care::LimitKind,
    #[serde(default)]
    value: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    runs: u32,
    book: Option<QuoteRequest>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    runs: u32,
    projection_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Presence {
    hidden: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Statistics {
    window: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveFavourite {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FavouriteId {
    id: String,
}

/// The statistics drawer's windows, in spins (spec "Statistics and favourites").
pub const STATISTICS_WINDOWS: [usize; 3] = [50, 100, 500];

/// The window a `statistics` call names none of.
pub const DEFAULT_STATISTICS_WINDOW: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Events {
    since: Option<u64>,
}

/// `deposit(amount)` and `withdraw(amount)`: an amount and nothing else, so a withdrawal
/// cannot name a destination.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Amount {
    amount: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tournament {
    tournament: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MaybeTournament {
    tournament: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Standings {
    tournament: Option<String>,
    since: Option<u64>,
}

/// Tournament Mode's six tools.
fn tournament_command(tool: &str, args: &Value) -> Option<Result<Command, String>> {
    let command = match tool {
        "tournaments" => arguments::<Empty>(tool, args).map(|_| Command::Tournaments),
        "register" => arguments::<Tournament>(tool, args)
            .map(|Tournament { tournament }| Command::Register { tournament }),
        "unregister" => arguments::<Tournament>(tool, args)
            .map(|Tournament { tournament }| Command::Unregister { tournament }),
        "use_session" => arguments::<MaybeTournament>(tool, args)
            .map(|MaybeTournament { tournament }| Command::UseSession { tournament }),
        "standings" => arguments::<Standings>(tool, args)
            .map(|Standings { tournament, since }| Command::Standings { tournament, since }),
        "results" => arguments::<MaybeTournament>(tool, args)
            .map(|MaybeTournament { tournament }| Command::Results { tournament }),
        _ => return None,
    };
    Some(command)
}

fn arguments<T: for<'de> Deserialize<'de>>(tool: &str, arguments: &Value) -> Result<T, String> {
    let arguments = if arguments.is_null() {
        json!({})
    } else {
        arguments.clone()
    };
    serde_json::from_value(arguments).map_err(|error| format!("{tool}: {error}"))
}

/// The voluntary limits' tools (S21 duty of care); `None` for any other tool.
fn care_command(tool: &str, args: &Value) -> Option<Result<Command, String>> {
    Some(match tool {
        "limits" => arguments::<Empty>(tool, args).map(|_| Command::Limits),
        "set_limit" => arguments(tool, args)
            .map(|SetLimit { limit, value }| Command::SetLimit { limit, value }),
        "dismiss_reality_check" => {
            arguments::<Empty>(tool, args).map(|_| Command::DismissRealityCheck)
        }
        "delete_limits" => arguments::<Empty>(tool, args).map(|_| Command::DeleteLimits),
        _ => return None,
    })
}

/// The command tool `tool` with `args` (absent: no arguments) asks for.
///
/// # Errors
/// An unknown tool, or arguments outside its schema.
pub fn command(tool: &str, args: &Value) -> Result<Command, String> {
    if let Some(command) = run_command(tool, args) {
        return command;
    }
    if let Some(command) = tournament_command(tool, args) {
        return command;
    }
    if let Some(command) = care_command(tool, args) {
        return command;
    }
    Ok(match tool {
        "list_tables" => arguments::<Empty>(tool, args).map(|_| Command::ListTables)?,
        "open_table" => {
            let OpenTable { game } = arguments(tool, args)?;
            Command::OpenTable { game }
        }
        "select_chip" => {
            let SelectChip { value } = arguments(tool, args)?;
            Command::SelectChip { value }
        }
        "place" => {
            let Place { target, chips } = arguments(tool, args)?;
            Command::Place {
                target,
                chips: chips.unwrap_or(1),
            }
        }
        "place_neighbours" => {
            let PlaceNeighbours { centre, count } = arguments(tool, args)?;
            Command::PlaceNeighbours {
                centre,
                count: count.unwrap_or(DEFAULT_NEIGHBOURS),
            }
        }
        "remove" => {
            let Remove { target } = arguments(tool, args)?;
            Command::Remove { target }
        }
        "undo" => arguments::<Empty>(tool, args).map(|_| Command::Undo)?,
        "clear" => arguments::<Empty>(tool, args).map(|_| Command::Clear)?,
        "rebet" => arguments::<Empty>(tool, args).map(|_| Command::Rebet)?,
        "double" => arguments::<Empty>(tool, args).map(|_| Command::Double)?,
        "quote" => match arguments::<Quote>(tool, args)?.target {
            Some(target) => Command::QuoteTarget { target },
            None => Command::Quote,
        },
        "commit" => {
            let Commit { quote_id } = arguments(tool, args)?;
            Command::Commit { quote_id }
        }
        "set_rate" => {
            let SetRate { rate } = arguments(tool, args)?;
            Command::SetRate { rate }
        }
        "project" => {
            let Project { runs, book } = arguments(tool, args)?;
            Command::Project(ProjectArgs { runs, book })
        }
        "state" => arguments::<Empty>(tool, args).map(|_| Command::State)?,
        "statistics" => {
            let Statistics { window } = arguments(tool, args)?;
            let window = window.unwrap_or(DEFAULT_STATISTICS_WINDOW);
            if !STATISTICS_WINDOWS.contains(&window) {
                return Err(format!(
                    "{tool}: window is 50, 100 or 500 spins, not {window}"
                ));
            }
            Command::Statistics { window }
        }
        "favourites" => arguments::<Empty>(tool, args).map(|_| Command::Favourites)?,
        "save_favourite" => {
            let SaveFavourite { name } = arguments(tool, args)?;
            Command::SaveFavourite { name }
        }
        "delete_favourite" => {
            let FavouriteId { id } = arguments(tool, args)?;
            Command::DeleteFavourite { id }
        }
        "place_favourite" => {
            let FavouriteId { id } = arguments(tool, args)?;
            Command::PlaceFavourite { id }
        }
        "events" => {
            let Events { since } = arguments(tool, args)?;
            Command::Events { since }
        }
        "account" => arguments::<Empty>(tool, args).map(|_| Command::Account)?,
        "deposit" => {
            let Amount { amount } = arguments(tool, args)?;
            Command::Deposit { amount }
        }
        "withdraw" => {
            let Amount { amount } = arguments(tool, args)?;
            Command::Withdraw { amount }
        }
        "claim" => arguments::<Empty>(tool, args).map(|_| Command::Claim)?,
        "miner_status" => arguments::<Empty>(tool, args).map(|_| Command::MinerStatus)?,
        "decide" => Command::Decide(arguments(tool, args)?),
        other => return Err(format!("Unknown tool: {other}")),
    })
}

/// The Run tools' commands, and the browser's `presence`.
fn run_command(tool: &str, args: &Value) -> Option<Result<Command, String>> {
    let command = match tool {
        "run" => arguments::<Run>(tool, args).map(
            |Run {
                 runs,
                 projection_id,
             }| Command::Run {
                runs,
                projection_id,
            },
        ),
        "pause_run" => arguments::<Empty>(tool, args).map(|_| Command::PauseRun),
        "resume_run" => arguments::<Empty>(tool, args).map(|_| Command::ResumeRun),
        "finish_run" => arguments::<Empty>(tool, args).map(|_| Command::FinishRun),
        "stop_run" => arguments::<Empty>(tool, args).map(|_| Command::StopRun),
        "presence" => arguments::<Presence>(tool, args)
            .map(|Presence { hidden }| Command::Presence { hidden }),
        _ => return None,
    };
    Some(command)
}

fn tool(name: &str, description: &str, properties: &Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
    })
}

/// `project`: the composer readout, for the open table's book or a book given as data.
fn project_tool() -> Value {
    tool(
        "project",
        "R and digits, the composer readout: the Run Projection of the open table's book \
         repeated `runs` times (the band, mean, sigma, 90% range, chance of finishing \
         ahead, worst, best, the EDGE its rounds would earn and the method with its \
         error) and a projection_id. Pass `book` ({game, legs: [{family, target, \
         stake}], table: {kind: stateless}}) to project any game whose projection \
         method exists, with no table open. Analytics only: it moves nothing.",
        &json!({
            "runs": {"type": "integer", "minimum": 1, "maximum": MAX_RUNS},
            "book": {
                "type": "object",
                "properties": {
                    "game": {"type": "string"},
                    "legs": {"type": "array", "items": {"type": "object"}},
                    "table": {"type": "object"},
                },
                "required": ["game", "legs", "table"],
            },
        }),
        &["runs"],
    )
}

/// `decide`: the decision bar's keys and buttons (S4).
fn decide_tool() -> Value {
    tool(
        "decide",
        "A decision on a deciding round: one of the offers in state.offers, named by its \
         `action`. Pass the offer's `target` when it has one, the round's `intent` \
         (state.intent), the `revision` the offers carry (state.offers_revision) and a \
         `request` ID you choose; resend the same \
         request after a lost reply to get the first answer again, never a second decision. \
         Refused stale_round (the decision was for an earlier hand), not_offered, \
         stale_revision (the offers moved on), request_conflict (the \
         request was used with other arguments) or by the economy (balance, contingent room).",
        &json!({
            "action": {"type": "string", "pattern": "^[a-z_]{1,32}$"},
            "target": {"type": "string", "minLength": 1},
            "intent": {"type": "integer", "minimum": 0},
            "revision": {"type": "integer", "minimum": 0},
            "request": {
                "type": "string",
                "minLength": 1,
                "maxLength": crate::decide::REQUEST_MAX,
                "pattern": "^[A-Za-z0-9_-]+$",
            },
        }),
        &["action", "intent", "revision", "request"],
    )
}

/// The tool list: keyed tools mirror the shared key grammar; reads mirror surfaces. No
/// description names a game's targets: each table names its own in `list_tables`.
/// (`presence` is the browser's tab visibility, not a key, and is not listed for agents.)
#[must_use]
pub fn list() -> Vec<Value> {
    let mut tools = book_tools();
    tools.push(decide_tool());
    tools.extend(run_tools());
    tools.extend(setting_tools());
    tools.extend(surface_tools());
    tools.extend(tournament_tools());
    tools
}

/// Tournament Mode's tools: they mirror the lobby card, the register dialog, the seat
/// buttons, the standings and the results, so they sit outside the keystroke parity test.
fn tournament_tools() -> Vec<Value> {
    let tournament = json!({"tournament": {"type": "string"}});
    vec![
        tool(
            "tournaments",
            "Tournament Mode's lobby: each definition and its instances (state, times, buy-in \
             in atomic CMLOC, entrants, pool, the payout for the field, the games with their \
             availability, the seed digest, the rules and your registration). A tournament \
             is ten minutes on its own throwaway ledger; every stack starts at 1,000.00 pts; \
             each settled book's exact expected cost is added back as points; points have no \
             value and earn no EDGE.",
            &json!({}),
            &[],
        ),
        tool(
            "register",
            "Pay the tournament's buy-in from your own wallet into its escrow (outside the \
             casino). Refused with the rule and room: tournament_closed, tournament_full, \
             tournament_label, tournament_overlap, tournament_registered, role or \
             wallet_balance.",
            &tournament,
            &["tournament"],
        ),
        tool(
            "unregister",
            "Take your buy-in back in full, any time before the tournament starts.",
            &tournament,
            &["tournament"],
        ),
        tool(
            "use_session",
            "Point this session's table tools at your seat in `tournament` (from its \
             countdown until it is final), or with no tournament back at the casino. Your \
             casino session stays exactly as you left it.",
            &json!({"tournament": {"type": "string"}}),
            &[],
        ),
        tool(
            "standings",
            "A tournament's standings now: its state and clock, the field, the pool, every \
             row (place, ties, name, label, score, edge added back, projected payout) and \
             your own, plus the changes revealed after tournament time `since` (ms). Results \
             enter only at their reveal.",
            &json!({
                "tournament": {"type": "string"},
                "since": {"type": "integer", "minimum": 0},
            }),
            &[],
        ),
        tool(
            "results",
            "One tournament's final results (scores, places, prizes, refunds) and its seed; \
             with no tournament, your history as amounts.",
            &json!({"tournament": {"type": "string"}}),
            &[],
        ),
    ]
}

/// The Run tools: `R`, digits, Enter and Space commit a Run; Space, Enter and Esc steer it.
fn run_tools() -> Vec<Value> {
    vec![
        tool(
            "run",
            "R, digits, Enter, then Space: commit a flat Run of the book on the felt,              `runs` rounds of it, at the session's Playback Rate. Pass the projection_id              that project returned for this same book and length within the last 60 s              (otherwise quote_changed). The Run's C is exactly runs x C; a Run your funds,              your budgets (longest_run, max_profit_per_edge_hour, books_per_edge_hour) or              the house's capacity (A1-A8) cannot carry is refused before anything is              written, naming the rule and the live room. Rounds then play on the server's              clock; read them with events or state; the Run ends with a run_finished              summary.",
            &json!({
                "runs": {"type": "integer", "minimum": 1},
                "projection_id": {"type": "string"},
            }),
            &["runs", "projection_id"],
        ),
        tool(
            "pause_run",
            "Space during a Run: hold before the next round (the reservation stays).",
            &json!({}),
            &[],
        ),
        tool("resume_run", "Space again: continue a paused Run.", &json!({}), &[]),
        tool(
            "finish_run",
            "Enter during a Run: play every remaining round as fast as the ledger allows,              each still settling in order.",
            &json!({}),
            &[],
        ),
        tool(
            "stop_run",
            "Esc during a Run: stop before the next round and return the unspent              reservation. Rounds already played stand.",
            &json!({}),
            &[],
        ),
    ]
}

/// The lobby and seat, and the keyed tools that compose and commit a book.
fn book_tools() -> Vec<Value> {
    vec![
        tool(
            "list_tables",
            "The lobby: every table in lobby order with its name, its round in one line, \
             whether it is open (and why not), whether it offers a projection and Runs (and \
             why not), example roster target IDs (`targets`) and the tools only that table \
             takes (`commands`).",
            &json!({}),
            &[],
        ),
        tool(
            "open_table",
            "Sit at a table, by its game ID from list_tables. A listed table that is not open \
             is refused table_unavailable with its reason.",
            &json!({"game": {"type": "string"}}),
            &["game"],
        ),
        tool(
            "select_chip",
            "Keys 1-7: the chip later placements use, in atomic units (100 = 1.00).",
            &json!({"value": {"type": "integer", "minimum": 1}}),
            &["value"],
        ),
        tool(
            "place",
            "Enter on a target: place the selected chip `chips` times (default 1) on a \
             roster target ID of the open table (list_tables gives examples; the roster \
             artifact named by open_table lists them all).",
            &json!({
                "target": {"type": "string"},
                "chips": {"type": "integer", "minimum": 1},
            }),
            &["target"],
        ),
        tool(
            "place_neighbours",
            "A bundle placement some tables take (list_tables names it under `commands`, \
             with what it does there): one selected chip on `centre` and on `count` of its \
             neighbours each side (0 to 9, default 2), all or nothing, one undo step. Any \
             other table refuses it not_at_this_table.",
            &json!({
                "centre": {"type": "string"},
                "count": {"type": "integer", "minimum": 0, "maximum": 9},
            }),
            &["centre"],
        ),
        tool(
            "remove",
            "Delete on the focused target: take one chip of the selected value (or what is \
             left) off `target`.",
            &json!({"target": {"type": "string"}}),
            &["target"],
        ),
        tool(
            "undo",
            "u or Backspace: undo the last book edit (a bundle placement is one edit).",
            &json!({}),
            &[],
        ),
        tool("clear", "x: clear the book.", &json!({}), &[]),
        tool(
            "rebet",
            "r: reserve the previous book on an empty table; never commits.",
            &json!({}),
            &[],
        ),
        tool(
            "double",
            "d: double every target; a target that would pass its maximum is raised to it \
             and named in `capped`, and a book that cannot grow at all is refused.",
            &json!({}),
            &[],
        ),
        tool(
            "quote",
            "The quote line: the book's exact quote, expected cost and admissibility. With \
             `target`, the hover tooltip: its name, payout, stake, maximum, live maximum and \
             the selected chip's cost there.",
            &json!({"target": {"type": "string"}}),
            &[],
        ),
        tool(
            "commit",
            "Space: commit the book and play the round. Pass the quote_id you evaluated to \
             commit exactly those terms; a changed book is refused quote_changed.",
            &json!({"quote_id": {"type": "string"}}),
            &[],
        ),
        tool(
            "set_rate",
            ">: the session's Playback Rate, shared by every viewer, from the next round. \
             normal plays the full reveal at a live table's pace (about 15 s to the \
             Result); turbo a full round at the fast pace (about 7-8 s); ultra is refused \
             rate_unavailable until Runs arrive. A rate changes only when a Result is \
             revealed (reveal_at), never an outcome, quote, credit, limit or reservation.",
            &json!({"rate": {"type": "string", "enum": ["normal", "turbo", "ultra"]}}),
            &["rate"],
        ),
    ]
}

/// The voluntary limits (S21 duty of care).
fn setting_tools() -> Vec<Value> {
    vec![
    tool(
        "limits",
        "Your own limits: those in force (session_minutes, loss in atomic units, \
             reality_check_minutes, excluded_until), the changes waiting and when they apply, \
             the session's elapsed minutes and realized net, and the reality check's card. \
             They are held by this server only.",
        &json!({}),
        &[],
    ),
    tool(
        "set_limit",
        "Set one of your limits: session_minutes, loss (atomic units of realized net), \
             reality_check_minutes or self_exclusion_days; value null removes it. A lower \
             limit applies at once; a higher one, a removal or an early end of self-exclusion \
             applies after 24 h. A reached limit refuses commit and Runs limit_reached; a due \
             reality check refuses them reality_check until dismissed.",
        &json!({
            "limit": {"type": "string", "enum": [
                "session_minutes", "loss", "reality_check_minutes", "self_exclusion_days"
            ]},
            "value": {"type": ["integer", "null"], "minimum": 1}
        }),
        &["limit"],
    ),
    tool(
        "dismiss_reality_check",
        "Dismiss the reality check's card (elapsed time, session cost, realized net) and play on.",
        &json!({}),
        &[],
    ),
    tool(
        "delete_limits",
        "Remove every limit you set (after 24 h, like any removal); then nothing of them is held.",
        &json!({}),
        &[],
    ),
    ]
}

/// The reads and account tools, which mirror on-screen surfaces rather than keys.
fn surface_tools() -> Vec<Value> {
    vec![
        project_tool(),
        tool(
            "state",
            "The table as it stands (`state`, the snapshot at the head) and your unread \
             events, one round whole a page: while the last event's `seq` is below the \
             reply's `seq`, `page_state` is the snapshot as of that event, `page_math` the session's settled \
             net as of it, and `events` reads on. Every reply's `state` and `math` are the \
             head's.",
            &json!({}),
            &[],
        ),
        tool(
            "statistics",
            "The statistics drawer: your own rounds at the open table over the last `window` \
             rounds (50, 100 or 500; default 100), newest first, with the table's own figures \
             (its outcomes' counts and distributions). Past rounds do not change the next.",
            &json!({"window": {"type": "integer", "enum": STATISTICS_WINDOWS}}),
            &[],
        ),
        tool(
            "favourites",
            "The favourites drawer: your saved books (at most 30), each with its id, name, \
             game, book, chip count, what it covers and its amount, and the name an \
             unnamed save would take.",
            &json!({}),
            &[],
        ),
        tool(
            "save_favourite",
            "Save the book on the table (or, on an empty table, the last settled book) as a \
             favourite, named `name` (1 to 40 characters) or numbered. The 31st is refused \
             favourites_full; a book already saved is refused favourite_exists.",
            &json!({"name": {"type": "string", "minLength": 1, "maxLength": 40}}),
            &[],
        ),
        tool(
            "delete_favourite",
            "Delete the favourite `id`.",
            &json!({"id": {"type": "string"}}),
            &["id"],
        ),
        tool(
            "place_favourite",
            "Place the favourite `id` on the table in one action and one undo step, added to \
             what is already there; all or nothing, refused as a placement would be.",
            &json!({"id": {"type": "string"}}),
            &["id"],
        ),
        tool(
            "events",
            "The public events after sequence `since` (default: since your last reply), \
             oldest first, a page at a time (from your last reply, one round whole a page; \
             from `since`, as many whole rounds as fit): while the last event's `seq` is below \
             the reply's `seq`, call again to read on, `page_state` is the snapshot and `page_math` the session's \
             settled net as of that event (`state` and `math` are always the table at the head).",
            &json!({"since": {"type": "integer", "minimum": 0}}),
            &[],
        ),
        tool(
            "account",
            "The account view: your wallet (outside the casino), available balance, \
             unclaimed distributions, EDGE earned and pending, ownership share and the house \
             band, amounts in atomic units of the ledger's currency.",
            &json!({}),
            &[],
        ),
        tool(
            "deposit",
            "Move `amount` atomic units of COREMINE from your own wallet into the casino.",
            &json!({"amount": {"type": "integer", "minimum": 1}}),
            &["amount"],
        ),
        tool(
            "withdraw",
            "Pay `amount` atomic units of your available balance to your own wallet (your \
             associated token account). It takes no destination: there is no transfer.",
            &json!({"amount": {"type": "integer", "minimum": 1}}),
            &["amount"],
        ),
        tool(
            "claim",
            "Claim every unclaimed distribution into your available balance.",
            &json!({}),
            &[],
        ),
        tool(
            "miner_status",
            "Your node's Coremine miner, read from its status file: state, mining epoch, \
             epochs collected, COREMINE mined and SOL budget left. Read-only: nothing starts \
             or stops the miner.",
            &json!({}),
            &[],
        ),
    ]
}
