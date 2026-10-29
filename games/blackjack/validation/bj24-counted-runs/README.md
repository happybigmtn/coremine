# BJ-24 counted chip runs

Scope: server book composition only. Native Blackjack rules, settlement, browser rules,
design, art, names and layout are unchanged. Seeded local journeys are accounting and
transport regressions; they do not establish reference visual acceptance or promote an executable.

## Reproduction

Every build/test uses this environment and resource wrapper:

```sh
export CARGO_BUILD_JOBS=4
export CARGO_TARGET_DIR=/home/edgedev/.cache/edge-targets/codex-blackjack
export TMPDIR=/home/edgedev/.cache/edge-tmp
nice -n 15 ionice -c3 cargo test -p edge-table-server
nice -n 15 ionice -c3 cargo clippy -p edge-table-server -- -D warnings
nice -n 15 ionice -c3 cargo fmt -p edge-table-server -- --check
nice -n 15 ionice -c3 scripts/economic-guard
```

From `web/`, under the same environment/wrapper: `npm ci --no-audit --no-fund`,
`npm run typecheck`, `npm run build`, then the scoped BJ-02 parity command recorded below.
Worktree hygiene passed before the build (175 GB free); observed build/test load stayed below 10.

## Evidence

- `red.log`: test-first maximum-book regression fails on the original implementation:
  60,000 placements rather than 15 runs.
- `red-mcp.log`: all four new MCP removal regressions fail on the original implementation.
  Mixed double removes to 150 instead of 250; capped PAIRS double to 30,100 instead of 49,800;
  favourite removes the restored target; rebet preserves the original latest 100 chip instead
  of restoring denominations with a final 50 chip.
- `focused.log`: retained initial compile failure while adapting three remaining tuple consumers.
- `focused-green.log`: first green implementation (9 module tests, 8 MCP edits, 19 compose tests).
- `refusal-order-red.log`: review regression fails before the favourite preflight fix:
  native aggregate limit precedence must survive denomination decomposition.
- `focused-final.log`: 9 module tests, 9 MCP edits and 19 compose tests pass, including the
  native favourite refusal-order regression and whole-edit undo checks.
- `npm-ci.log`, `web-typecheck.log`, `web-build.log`: dependency setup, typecheck and production
  build pass. No browser source changed.
- `cargo-build.log`, `fmt.log`: production executable build and formatting check pass.
- `parity.log`: BJ-02's browser/MCP canonical journals and available balances match across
  insurance, hit, stand, split, double and rebet (1 passed; 3 intentionally filtered).
  Command from `web/`, under the wrapper above:

  ```sh
  EDGE_TS_BIN=/home/edgedev/.cache/edge-targets/codex-blackjack/debug/edge-table-server \
  CHROMIUM=/home/edgedev/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome \
  EDGE_SCENE=flat EDGE_TS_PORT=4178 \
  EDGE_EVIDENCE_DIR=/home/edgedev/Projects/edge-worktrees/codex-blackjack/research/evidence/blackjack-BJ-24 \
  nice -n 15 ionice -c3 npm run journeys -- journeys/blackjack/decisions.journey.ts -t 'gives equal canonical journals'
  ```

  Eight functional screenshots were inspected individually by the parity worker. Raw captures
  remain in the ignored evidence directory; their hashes are recorded in `screenshots.json`.
  Isolated contexts and ports 4178–4187 were cleaned; executable digest stayed unchanged.
- `clippy-default.log`: the specified package clippy command passes with `-D warnings`.
  `clippy-focused.log`: production code plus changed/focused book tests also pass with
  `--lib --bin edge-table-server --test blackjack_book_edits --test blackjack_compose -- -D warnings`.
- `clippy.log`: broader `--all-targets` check fails on seven existing `expect`/`println!` lint
  errors in ignored scanners in `tests/blackjack_browser_seed.rs` (98–145). That file is unchanged
  from base `294d5327c`; scanner cleanup is outside BJ-24.
- `cargo-test.log`, `craps-rerun.log`: the requested full suite and isolated rerun both fail at
  `craps_journey::an_agent_plays_a_pass_line_through_its_point_over_mcp`. Its unpaced helper polls
  events without checking refusals and exhausts the existing node request budget (20/s, burst 40).
  A successful commit is followed by a refused poll with zero events, so its fold comparison fails.
  The helper and node limits are unchanged by BJ-24. Blackjack tests pass in the suite.
  `cargo-test-no-fail-fast.log` completes all 79 targets: 451 passed, 2 failed, 7 ignored.
  Its other failure is `slot_boundary::no_file_outside_a_games_slot_names_that_game`, which
  reports existing game-name mentions in unchanged `quote_reasons.rs`, `watch.journey.ts`,
  `drawers-view.test.tsx`, `seating.test.ts` and `session.test.ts`. The boundary test and all
  reported files are unchanged from base `294d5327c`. No Blackjack test fails.

## Frozen build identity

`candidate.json` pins implementation commit `0f5d720f9df43bb795a44f4dd3b44d40f362f256`,
the source tree and manifest, locks, tool versions, resource settings and all built web asset hashes.
`source-manifest.git` lists the tracked Rust/browser/game/brand build inputs at that commit.
The physically private target is the user-requested
`/home/edgedev/.cache/edge-targets/codex-blackjack`; source remained frozen during parity.
`candidate.dep-info` was checked for this worktree's actual book, module and native rule sources.
Executable SHA-256: `589e491a9c6cb48227b903bfd40e0aa3b3bb137a4f9d6040bb6dd30958aef244`.
Later commits contain evidence and ticket updates only.

The maximum-book test distributes 60,000 minimum chips across the native fifteen target limits
(10,000 per Main, 1,000 per side). A single-target `place {chips:60000}` remains refused. The
accepted full book uses 15 runs, and the 128-entry undo history retains 1,920 runs. Native
`Table::undo()` removes the entire last aggregate run after replay, proving one native placement
per run rather than one per chip.

## Review and integration

Independent standards/spec review checked arithmetic, consecutive-run merging, target chip order,
canonical rebet/favourite amounts, native validation and undo boundaries. Its favourite
limit-versus-balance finding was reproduced, fixed with native aggregate preflight, and verified.

Implementation, focused tests, production/focused-test clippy and frozen-build browser/MCP parity
are complete. The full-suite Craps rate-limit and slot-boundary failures remain qualification
blockers outside this change; broader seed-scanner lint errors are also recorded. Claude builder
review/merge and the review's eventual
merge link remain integration work; this standby branch does not merge or promote a build.
