# CR-17 validation index

Campaign: 2026-10-22, Codex standby, supplied worktree on `g/craps/17-codex`.
Starting commit: `65f65e224`. Scope: five S5 server/rule bugs; Claude builder review and merge pending.

## Reproduction and focused verification

| Finding | Reproduction | Verification |
| --- | --- | --- |
| 1: multi-book budget bypass and stranded contract | [server-regressions-red.log](server-regressions-red.log), two MCP budget failures | [budget-green.log](budget-green.log), both MCP cases pass |
| 2: stopped roll retains 1000.00 Hard 8 exposure | [stopped-red.log](stopped-red.log), empty book with stale numbers | [server-regressions-green.log](server-regressions-green.log), updated whole state and unchanged history |
| 3: unaffordable Undo after withdrawal | [undo-funds-red.log](undo-funds-red.log), negative available balance in both cases | [server-regressions-green.log](server-regressions-green.log), atomic refusal and deposit/retry, with locked principal |
| 4: retired wager identity restored by Undo | [retired-undo-red.log](retired-undo-red.log), exact retired-identifier error, including reopen | [retired-undo-green.log](retired-undo-green.log), both durable journeys pass |
| 5: first-book-only quote and preflight | [server-regressions-red.log](server-regressions-red.log), five quote/preflight failures | [server-regressions-green.log](server-regressions-green.log), complete totals, later Pass/addition/odds stale tokens, ordered pending-draw preflight |

Each production fix followed its failing regression. Exact test names are recorded in the ticket's Comments.
The focused server run passed 21 tests; the rule run passed two. Existing Craps skeleton tests prove
browser/MCP canonical-journal equality, deterministic dice, transcript replay, and all 28 targets
against the terminal economy.

## Commands and identity

Every Cargo build/test/check used this prefix:

```sh
nice -n 15 ionice -c3 env CARGO_BUILD_JOBS=4 \
  CARGO_TARGET_DIR=/home/edgedev/.cache/edge-targets/codex-craps \
  TMPDIR=/home/edgedev/.cache/edge-tmp
```

Commands (after the prefix):

```sh
cargo test -p edge-table-server --test craps_table stopped_riding_hard_eight_refreshes_game_state_without_drawing -- --nocapture
cargo test -p edge-table-server --test craps_undo_funds -- --nocapture
cargo test -p edge-table-server --test craps_undo_funds --test craps_admission -- --test-threads=4
cargo test -p craps-terminal --test economy_craps_retired_undo -- --nocapture
cargo test -p edge-table-server --test craps_admission mcp_ -- --skip mcp_quote --skip mcp_editing --skip mcp_adding --test-threads=2
cargo test -p edge-table-server --test craps_admission --test craps_table --test craps_undo_funds --test craps_skeleton --no-fail-fast -- --test-threads=4
cargo test -p edge-table-server -- --test-threads=4
cargo test -p edge-table-server --test slot_boundary -- --test-threads=4
cargo test -p edge-table-server --no-fail-fast -- --test-threads=4
scripts/economic-guard
cargo clippy -p edge-table-server -- -D warnings
cargo fmt --all --check
```

The combined red Cargo command stopped after the failed admission target; the Undo red run was
therefore issued separately. Setup-only Hard 8 attempts (a losing first roll, then an unfunded press)
were corrected before recording its stale-state reproduction. `cargo fmt --all` also normalized an
existing cadence-test formatting difference; [fmt-initial.log](fmt-initial.log) retains the initial
format failure.

[Source manifest](source-manifest.sha256) covers every changed Rust file, Cargo lock and toolchain.
[Executable digest](executable.sha256) identifies the local server tested by the MCP/socket journeys.
[Hygiene report](hygiene.log) records the reported disk floor; the ticket records cleanup and the
existing-worktree build decision. Child servers/proxies use the test harness's kill-and-wait guards.

## Qualification repair

The first full suite stopped at the slot-boundary test. Its only failure was an unchanged
shared shell journey's historical screenshot campaign path, present in starting commit `65f65e224`:
[server-suite-initial.log](server-suite-initial.log). The existing shared-test exception list now
explicitly documents that provenance-only mention. Production scanning remains unchanged;
the journey and evidence path retain their bytes. [boundary-green.log](boundary-green.log)
records all three boundary checks passing after the repair.

## Final qualification

[economic-guard.log](economic-guard.log): artifacts consistent; 88 passed, zero failures,
one existing ignored test. [clippy.log](clippy.log) passes with `-D warnings`;
[fmt.log](fmt.log) records a successful workspace formatting check.
[server-suite.log](server-suite.log): full `cargo test -p edge-table-server --no-fail-fast -- --test-threads=4`
exited 0: 388 passed, zero failed, three existing ignored tests (seed search, Blackjack restore,
and the explicit 10,000-round release measurement). American Roulette and every enabled game
suite are included. All source and executable manifest hashes were checked again after completion;
no test server/proxy from this task remains running. Implementation is qualified for Claude builder
review and merge; no merge or executable promotion was performed.
