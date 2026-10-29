# LB-11 evidence index: statistics, roads and favourites (server slice)

Date: 2026-10-22. Branch `g/lightning-baccarat/LB-11` (Claude builder), from
`origin/games/lightning-baccarat` with the Codex standby's `origin/g/lightning-baccarat/11-codex`
(558a0646) merged and reviewed. States, kept separate: server **implemented**, focused checks
**qualified**; browser roads panel and drawer **not built** (LB-03); capture and visual
acceptance **absent**. No executable promotion.

## What exists

- `crates/edge-table-server/src/games/lightning_baccarat/roads.rs`: pure bead road (six to a
  column) and big road (a column per streak, ties marked on the last entry, opening ties on the
  first cell, dragon tail turning right at row six or a collision). Kit candidate (grill F11).
- `.../statistics.rs`: `statistics(history)` over newest-first public outcomes (ADR LB-0001):
  coups, wins by side, naturals, pairs, charged cards seen, arcs, coups with an arc, the highest
  compound charge on a winning target (the crate's `pay` decides winners and pushes), and for the
  current shoe `shoe`, `shoe_counts`, `bead_road`, `big_road`. Malformed outcomes refuse
  `foreign_outcome`; the crate's `validate_round` checks the public deal.
- `module.rs`: one wiring line, `LightningBaccarat::statistics`, which LB-02's `GameModule` impl
  delegates to.
- Favourites: CM-23's store with LB-01's `describe_book` and `place_favourite`; tests prove save,
  list and place as one edit, all or nothing (limit, fee-inclusive balance, late-shoe Pair).

## Builder review of the Codex slice

Kept: roads, statistics, fixtures, the 6,561-sequence conservation check, the 40 real Rust
coups oracle, the favourites tests. Fixed, test first (`current-shoe-red.log`):

1. Roads filtered every outcome with the newest shoe number. A table opened again numbers its
   shoes from 1 (LB-02 `module.rs` resets `Place {shoe: 1, coup: 0}`), and the server keeps the
   identity's outcomes per game across tables, so two different "shoe 1"s mixed into one road.
   The current shoe is now the unbroken newest run whose shoe matches and whose coup numbers
   count down by one.
2. The roads panel shows the shoe's coup and P / B / T counts; the server now returns them as
   `shoe_counts` so the browser counts nothing.

Tidied: the duplicate `lightning_baccarat_standby*.rs` tests merged into `..._roads.rs`,
`..._statistics.rs` and `..._favourites.rs`; multi-hundred-line duplicate test logs removed
(git history keeps them, at 558a0646).

Builder decision (opening tie): a Tie before the shoe's first Player/Banker decision is marked on
the first big-road cell (a tie mark on an empty cell, `winner: "tie"`); the first Player/Banker
result then occupies that cell and keeps the marks; later ties mark the last entry. Codex's code
already did this; tests `a_tie_only_shoe_keeps_a_first_cell_mark_until_a_side_wins` and
`leading_ties_mark_the_first_winner_and_mid_streak_ties_mark_the_last_entry`.

## Red and green

- `roads-red.log`, `statistics-red.log`, `authored-charge-red.log`, `refusal-red.log`,
  `remote-reconciliation-red.log`: Codex's reds (missing modules, empty counts, unsupported
  charge accepted, rule-crate branding in a refusal). `roads-green.log`: its first green.
- `current-shoe-red.log`: the builder's red for the two fixes above.
- Green (builder, 2026-10-22, `CARGO_TARGET_DIR=~/.cache/edge-targets/lb-LB-11`):
  `cargo test -p edge-table-server --test 'lightning_baccarat_*' --test slot_boundary --test
  game_seam` all pass (book 21, favourites 4, refusals 2, roads 12, roster 7, statistics 13,
  slot_boundary 3, game_seam 4); `cargo clippy -p edge-table-server --all-targets -- -D warnings`
  clean. Whole-crate `cargo fmt --check` fails only on a pre-existing file outside this slot.

## Pending (with reason)

- MCP `statistics` and the browser's drawer and roads agreeing over a scripted 40-coup session:
  needs LB-02's `GameModule` impl (seat, outcomes in the server's history) and LB-03's browser
  stage. The 40-coup server oracle passes today.
- Favourites over MCP and the drawer: the server path exists in CM-23; needs LB-02's module
  registered and LB-03's drawer.
- Screenshots of the roads and drawer: need LB-03.
- Window: the server passes at most `window` outcomes (<= 500); a shoe longer than the window
  draws a truncated road. The browser must ask for a window that covers a shoe (an 8-deck shoe is
  about 80 coups).
