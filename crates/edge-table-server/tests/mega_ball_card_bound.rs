//! Gilt Ball's card bound (MB-28, Codex reviews 87151575, d41b9aae, 9dd2a3cf): a count of
//! held plus requested cards above the rule crate's `MAX_CARDS` is refused as `card_limit`, in
//! the crate's words, before any quote request is built. A request of `u32::MAX` cards is a
//! prompt refusal, not billions of allocations that take the shared server down.
//!
//! MB-42/MB-85: "prompt" is proved by what the refusal does, not by how long it takes. A
//! refusal does work bounded by the rule, not by the request: the allocation counter shows
//! `u32::MAX` allocates what 401 does (fixture), and the server process's peak resident memory
//! does not grow with the count (MCP). CPU time and wall clock are only generous ceilings that
//! catch a hang or billions of allocations; no tight time bound is asserted, because CPU time
//! inflates under load (cache and scheduler contention).
mod support;

use serde_json::{json, Value};
use std::{path::Path, sync::mpsc, time::Duration};
use support::{journal, serve_with, state_dir, Client, Server};

const GAME: &str = "mega-ball";
/// The crate's own wording of the card limit (`src/mega_ball/economy.rs`).
const CARD_LIMIT_TEXT: &str = "a round holds at most 400 cards";
/// A generous, load-insensitive ceiling on the CPU a refusal may take: orders of magnitude
/// above a bounded refusal (~1 ms), orders below the billions of allocations an unbounded one
/// makes. The structural proofs (peak memory, allocation counter) carry the bound.
const CEILING: Duration = Duration::from_secs(2);
/// How much the server's peak resident memory may grow across a refusal: a 401-leg request is
/// well under this; `u32::MAX` legs would be hundreds of gigabytes.
const PEAK_SLACK_KIB: u64 = 8 * 1024;
/// How long the harness waits before declaring the server hung (the red run's guard: the test
/// fails and drops the server, which kills it, instead of letting it eat the machine).
const HUNG: Duration = Duration::from_secs(5);

fn journal_len(dir: &Path) -> usize {
    journal(dir).0.len()
}

/// A `--funded-local` server with the table open and the 0.01 price selected.
fn opened(name: &str) -> (std::path::PathBuf, Server, Client) {
    let dir = state_dir(name);
    let server = serve_with(&dir, &["--funded-local"]);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 1}));
    (dir, server, client)
}

/// CPU time (user plus system, all threads) process `pid` has used, from `/proc/<pid>/stat`.
fn process_cpu(pid: u32) -> Duration {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .unwrap_or_else(|e| unreachable!("/proc/{pid}/stat: {e}"));
    // Fields after the parenthesised command name; utime and stime are fields 14 and 15.
    let rest = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
    let ticks: u64 = rest
        .split_whitespace()
        .skip(11)
        .take(2)
        .map(|field| field.parse::<u64>().unwrap_or(0))
        .sum();
    // SAFETY: sysconf only reads a configuration value.
    let hz = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).unwrap_or(100);
    Duration::from_millis(ticks * 1000 / hz.max(1))
}

/// Peak resident memory (`VmHWM`, KiB) process `pid` has reached, from `/proc/<pid>/status`.
fn peak_kib(pid: u32) -> u64 {
    std::fs::read_to_string(format!("/proc/{pid}/status"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .and_then(|v| v.split_whitespace().next()?.parse().ok())
        .unwrap_or_else(|| unreachable!("VmHWM of {pid}"))
}

/// Calls `tool` on a thread, giving up after `HUNG` (wall clock, the hang guard only): the
/// reply, the client back, and the CPU time the server process spent while answering.
fn timed(
    server: &Server,
    client: Client,
    tool: &'static str,
    arguments: Value,
) -> (Client, Value, Duration) {
    let pid = server.process.0.id();
    let (send, receive) = mpsc::channel();
    let before = process_cpu(pid);
    std::thread::spawn(move || {
        let mut client = client;
        let reply = client.call(tool, &arguments);
        let _ = send.send((client, reply));
    });
    let (client, reply) = receive.recv_timeout(HUNG).unwrap_or_else(|e| {
        unreachable!("{tool} {HUNG:?} without an answer (the server hung): {e}")
    });
    (client, reply, process_cpu(pid).saturating_sub(before))
}

fn assert_card_limit(reply: &Value) {
    assert!(reply.get("ok").is_none(), "accepted: {reply}");
    assert_eq!(reply["refused"]["rule"], "card_limit", "{reply}");
    assert_eq!(reply["refused"]["reason"], CARD_LIMIT_TEXT, "{reply}");
}

#[test]
fn an_extreme_purchase_over_mcp_is_a_prompt_card_limit_refusal_that_changes_nothing() {
    let (dir, server, client) = opened("mb-28-extreme");
    let mut client = client;
    let held = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(held["ok"].is_object(), "{held}");
    let state = held["state"].clone();
    let before = journal_len(&dir);
    let baseline_peak = peak_kib(server.process.0.id());

    for chips in [u32::MAX, 401, 400] {
        let (back, reply, took) = timed(
            &server,
            client,
            "place",
            json!({"target": "cards", "chips": chips}),
        );
        client = back;
        assert_card_limit(&reply);
        assert!(took < CEILING, "{chips} cards took {took:?} of server CPU");
        assert_eq!(reply["state"]["book"], state["book"], "{chips}: the book");
        assert_eq!(reply["state"]["balance"], state["balance"], "{chips}");
        assert_eq!(journal_len(&dir), before, "{chips}: nothing journaled");
    }

    // The bundle quote is the same step: refused, not built.
    for target in [
        "cards:4294967295",
        "cards:18446744073709551615",
        "cards:400",
    ] {
        let (back, reply, took) = timed(&server, client, "quote", json!({ "target": target }));
        client = back;
        assert!(took < CEILING, "{target} took {took:?} of server CPU");
        let verdict = &reply["ok"]["target"]["admissibility"]["refused"];
        assert_eq!(verdict["rule"], "card_limit", "{target}: {reply}");
        assert_eq!(verdict["reason"], CARD_LIMIT_TEXT, "{target}: {reply}");
    }

    // The structural bound: refusing u32::MAX cards (and usize::MAX in a quote) did not make the
    // server build a request proportional to the count.
    let peak = peak_kib(server.process.0.id());
    assert!(
        peak <= baseline_peak + PEAK_SLACK_KIB,
        "peak memory grew from {baseline_peak} to {peak} KiB across the refusals"
    );

    // The server is alive and the held card is still the book: undo takes it back.
    let undone = client.call("undo", &json!({}));
    assert!(undone["ok"].is_object(), "alive: {undone}");
    assert_eq!(undone["state"]["book"], json!({}), "{undone}");
    assert!(server.log().contains("listening"));
    assert_eq!(journal_len(&dir), before, "a purchase journals nothing");
}

mod guarded {
    use craps_terminal::mega_ball::rules::{MAX_CARDS, STAKES};
    use edge_table_server::games::mega_ball::admission;

    #[test]
    fn the_slots_request_constructor_refuses_any_count_above_max_cards() {
        for cards in [MAX_CARDS + 1, 401, usize::MAX] {
            let refusal = admission::request(cards, STAKES[0])
                .err()
                .unwrap_or_else(|| unreachable!("{cards} cards built a request"));
            assert_eq!(refusal.rule, "card_limit");
            assert_eq!(refusal.reason, super::CARD_LIMIT_TEXT);
        }
        let built = admission::request(MAX_CARDS, STAKES[0])
            .unwrap_or_else(|r| unreachable!("400 cards refused: {r:?}"));
        assert_eq!(built.legs.len(), MAX_CARDS);
    }

    /// Every path of the slot that builds a quote request of a variable count goes through the
    /// guarded constructor: outside `admission.rs` the economy's unguarded `economy::request`
    /// is only ever called with the literal count 1 (MB-12's one-card projection).
    #[test]
    fn no_slot_path_builds_an_unguarded_quote_request() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/games/mega_ball");
        let mut unguarded = Vec::new();
        let mut guards = 0;
        for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| unreachable!("{e}")) {
            let path = entry.unwrap_or_else(|e| unreachable!("{e}")).path();
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for call in text.split("economy::request(").skip(1) {
                if name.as_deref() == Some("admission.rs") {
                    guards += 1;
                } else if !call.starts_with("1,") {
                    unguarded.push((name.clone(), call.lines().next().map(str::to_owned)));
                }
            }
        }
        assert_eq!(guards, 1, "admission.rs builds every bounded request once");
        assert!(unguarded.is_empty(), "unguarded requests: {unguarded:?}");
    }
}

mod fixture {
    use edge_table_server::{
        game::{GameCommand, GameModule},
        games::mega_ball::BallDraw,
    };
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        cell::Cell,
        time::Duration,
    };

    /// This binary's allocator: the system's, counting what each thread allocates while it is
    /// armed and refusing (an allocation failure, which aborts) past `CEILING`, so a red run
    /// stops instead of eating the shared machine.
    struct Counting;

    /// Far above a 401-leg request, far below one leg per card of `u32::MAX`.
    const CEILING: usize = 64 * 1024 * 1024;

    thread_local! {
        static ARMED: Cell<bool> = const { Cell::new(false) };
        static BYTES: Cell<usize> = const { Cell::new(0) };
    }

    // SAFETY: every call is forwarded to `System`; the counters are const-initialised
    // thread locals, which never allocate.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let armed = ARMED.try_with(Cell::get).unwrap_or(false);
            if armed {
                let total = BYTES
                    .try_with(|b| {
                        b.set(b.get().saturating_add(layout.size()));
                        b.get()
                    })
                    .unwrap_or(0);
                if total > CEILING {
                    return std::ptr::null_mut();
                }
            }
            // SAFETY: the caller's layout contract is forwarded unchanged.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: `ptr` was allocated by `System` with `layout`.
            unsafe { System.dealloc(ptr, layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            let armed = ARMED.try_with(Cell::get).unwrap_or(false);
            if armed {
                let total = BYTES
                    .try_with(|b| {
                        b.set(b.get().saturating_add(new_size));
                        b.get()
                    })
                    .unwrap_or(0);
                if total > CEILING {
                    return std::ptr::null_mut();
                }
            }
            // SAFETY: forwarded unchanged to the allocator that made `ptr`.
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    /// CPU time this thread has used (load does not inflate it, unlike wall clock).
    fn thread_cpu() -> Duration {
        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `now` is a valid, writable timespec for the duration of the call.
        let status = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut now) };
        assert_eq!(status, 0, "clock_gettime");
        Duration::new(
            u64::try_from(now.tv_sec).unwrap_or(0),
            u32::try_from(now.tv_nsec).unwrap_or(0),
        )
    }

    /// Runs `work` on this thread, returning what it gave, the bytes it allocated and the CPU
    /// time it took.
    fn measured<T>(work: impl FnOnce() -> T) -> (T, usize, Duration) {
        BYTES.with(|b| b.set(0));
        let cpu = thread_cpu();
        ARMED.with(|a| a.set(true));
        let out = work();
        ARMED.with(|a| a.set(false));
        let took = thread_cpu().saturating_sub(cpu);
        (out, BYTES.with(Cell::get), took)
    }

    fn refuse(table: &mut BallDraw, chips: u32) -> String {
        table
            .command(&GameCommand::Place {
                target: "cards".into(),
                chips,
            })
            .err()
            .map_or_else(|| unreachable!("{chips} cards bought"), |r| r.rule)
    }

    fn quote_refuse(table: &BallDraw, target: &str) -> Option<String> {
        table
            .target_quote(target)
            .unwrap_or_else(|r| unreachable!("{r:?}"))
            .added
            .err()
            .map(|r| r.rule)
    }

    /// The bound is structural: a refusal of `u32::MAX` cards allocates what a refusal of 401
    /// does (the guarded constructor builds at most `MAX_CARDS + 1` legs). CPU time is only a
    /// generous ceiling.
    #[test]
    fn a_purchase_or_quote_far_above_the_bound_is_refused_promptly() {
        let mut table = BallDraw::fixture(0x6d62_0028, i64::MAX, |_, _| Ok(()));
        // The baseline: just over the bound, the most a refusal ever builds.
        let (rule, near, _) = measured(|| refuse(&mut table, 401));
        assert_eq!(rule, "card_limit");
        let (rule, near_quote, _) = measured(|| quote_refuse(&table, "cards:401"));
        assert_eq!(rule.as_deref(), Some("card_limit"));

        let (rule, far, place_cpu) = measured(|| refuse(&mut table, u32::MAX));
        assert_eq!(rule, "card_limit");
        let (rule, far_quote, quote_cpu) =
            measured(|| quote_refuse(&table, "cards:18446744073709551615"));
        assert_eq!(rule.as_deref(), Some("card_limit"));

        // The same allocation, give or take the longer number in a message.
        assert!(
            far <= near + 1024,
            "u32::MAX allocated {far} bytes; 401: {near}"
        );
        assert!(
            far_quote <= near_quote + 1024,
            "usize::MAX quote allocated {far_quote} bytes; 401: {near_quote}"
        );
        let cpu = place_cpu + quote_cpu;
        assert!(
            cpu < Duration::from_secs(2),
            "{cpu:?} of CPU (a hang guard, not the bound)"
        );
    }
}
