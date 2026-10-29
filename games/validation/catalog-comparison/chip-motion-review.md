# AUD-012 behavioral review procedure

Prepared 2026-10-12 while root implements the accepted-target patch. This is read-only guidance: this child has not edited source, run Cargo, or admitted the new candidate. Completed source review is recorded below; root reported focused passes, while this child ran no Cargo.

## Decisive regression oracle

Compare complete Ratatui buffers from two otherwise identical pre-deal apps: one normal-motion and one reduced-motion. Both must receive identical wager inputs and authoritative state. Their text, background, modifiers, book, principal, fees and balance must match. At a partial effect time, foreground differences must be nonempty and confined to the accepted target amount rectangle. After the cue duration, the entire buffers must match. Text-only snapshots do not detect AUD-012.

Use a fresh `Terminal<TestBackend>` to draw each frame, clone `terminal.backend().buffer()`, and compare the resulting cells. The App persists its effect clock across those draws. Feed explicit `std::time::Duration` to `TerminalGame::render`; do not sleep or use wall-clock thresholds. A helper may look like:

```rust
fn paint(app: &mut SharedApp, w: u16, h: u16, ms: u64) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| app.render(f, Duration::from_millis(ms))).unwrap();
    t.backend().buffer().clone()
}
```

Here `SharedApp` means the shared boosted app constructed with the independent Lightning or Golden Wealth rule constants. Existing integration tests can instead call the corresponding typed session. This is guidance, not a compiled test artifact.

**Pre-render before the principal regression attempts.** Current `stage_area` starts empty. A rejected-placement test that tries a wager before any render can falsely pass because the old wrong-area shader has a zero-size rectangle. Draw both apps once at 0ms before acceptance or denial. Add a separate accepted-before-first-draw test to verify the new route intentionally does not depend on cached geometry.

For a 250ms fade, draw at +50ms, then +300ms. The second elapsed argument is incremental, so the cue has processed 350ms total. Check a nonempty changed-cell set at the first frame; merely asserting that every changed cell lies inside a rectangle is vacuously true if the effect never rendered.

## Cases and expected assertions

| Case | Actions | Required result |
| --- | --- | --- |
| Accepted Pair | Baseline render; `b`, `p`, `p`, Enter in both apps; +50ms | Player Pair principal100c, fee20c, debit120c in both. All symbol/bg/modifier fields match. Nonempty foreground difference only within its badge; no card-stage change. At +300ms all cells match. |
| Accepted Banker | Baseline render; `b`, `b`, Enter; +50ms | Same invariants at Banker, not Player/Pair. This prevents a hard-coded successful-target fix. |
| Acceptance before first render | Fresh apps, place Pair, first draw +50ms | Identical accounting and a visible badge-local cue despite having no prior rectangle. |
| Insufficient balance denial | Baseline render; set each balance119c; selected $1; attempt Player; +50ms | Balance119, empty book, active/principal/fees0, same error, no cue. Buffers equal. Subsequent `u` changes neither state nor money, demonstrating no undo snapshot was created. |
| Aged-shoe Pair denial | Baseline render; `cards_dealt=312`, no mains; attempt Pair | No debit, book/cue or undo mutation. Buffers match at partial and post-duration times. |
| Target cap denial | Seed the same at-limit Player book/state in both apps, baseline render, attempt another Player chip | Rejection leaves the seeded stake/balance unchanged and schedules no new arrival. Do not confuse this local guard test with native cap-clipping evidence. |
| Rapid mixed acceptance | Accept Player then Banker before +50ms; select Tie without placement | Two independent changed regions, each nonempty and confined to Player/Banker amount badges. Tie/card cells match. Fees/debits occur exactly twice. |
| Same target restart | Accept Player, process100ms, accept Player again | Principal200c, fee40c and debit240c total. Player restarts while another active target's timer is unaffected. No third debit or additional settlement occurs. |
| Rejected action amid a live cue | Two normal controls start the same accepted cue; only one attempts a denial; synchronize selected/message state for comparison | The failed attempt does not restart, replace or add a cue. Their subsequent cue frames match and expire at the original time. |
| Clear/undo/remove | Baseline, accept, +50ms, press x/u/Backspace, then draw | No acceptance remains over an empty/refunded or edited book. Persistent display matches authoritative resulting stakes. |
| Reduced mode transition | Accept normally, set `reduced_motion=true`, render | No cue; money persists. Returning false does not resurrect an old cue. This direct state test does not imply a new keyboard toggle exists. |
| Resize | Accept, +50ms, invoke `resized`, render opposite size and 40×10 fallback | No stale-coordinate paint/panic. Money unchanged. A later fresh acceptance resolves only current geometry. |
| Deal/skip | Accept then commit the recorded mixed book before effect expiry, later skip | Arrival cues clear at accepted round start; recorded card privacy, fees and exactly-once settlement still pass. Reduced round timing itself is not compared against an unadvanced normal round. |
| Popup layering | Accept, open local bet/chip/help overlay, render +50ms | The overlay matches the baseline overlay. Cue processing occurs before overlay drawing and cannot tint popup content. |

Run target-routing tests at both 132×40 and 64×22. Repeat the important acceptance/denial cases under both independent rules. A selected marker is not a successful placement cue; normal and reduced apps must have identical selection so its static GOLD does not pollute the oracle.

For zero-origin frames, Player/Banker/Tie/Player Pair/Banker Pair amount starts are respectively x19 at y17/18/19/20/21 (132×40) and x18 at y12/13/14/15/16 (64×22). `$1.00 placed` spans12 columns. Derive other badge widths and nonzero origins from the same render prefix/board inner geometry rather than hard-coding test rectangles for larger amounts. Assert both target digits and error/financial labels remain visible; a paint that hides the stake is not acceptable.

## Exact installed effect behavior

Cargo.lock pins TachyonFX **0.25.2**. Local source checked at `/home/r/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tachyonfx-0.25.2/src/effect.rs`:

- `Effect::process(duration: tachyonfx::Duration, buf: &mut Buffer, area: Rect) -> Option<Duration>` advances the shader and applies it. The implementation chooses `self.shader.area().unwrap_or(area)`. An effect created without `.with_area(...)` therefore uses the current passed badge rectangle on every frame; a stored old area would override it.
- `Effect::running() -> bool` and `Effect::done() -> bool` expose lifecycle; `area() -> Option<Rect>` can confirm that a chip cue has no fixed area. `set_area(Rect)` exists, but using it is unnecessary for the proposed dynamic route.
- `EffectManager::process_effects` already processes each effect once, then retains `running()` and cleans its unique contexts. A separate Bet-keyed map must reproduce that single-processing lifecycle for chip cues only; do not also add the same effect to the existing card manager or advance it in `tick`.
- `fx::fade_from_fg(GOLD, (250, Interpolation::SineOut))` changes foreground colors. The fade shader interpolates the freshly rendered base cell foreground, leaving its symbol and background intact. Its final frame returns to the base renderer, so re-render before processing each effect; do not accumulate interpolated colors in a retained screen buffer.
- Existing host theme overlays pass zero render elapsed; the table selector stops active session rendering. These pauses must not be replaced by a separate wall clock. `Theme::apply` remaps semantic colors and interpolation after game render, so avoid asserting exact intermediate RGB channels across themes.

No new library lookup, framework or canonical wager enum is needed. This procedure can prove accepted-only routing and cancellation on a candidate; it cannot certify native timing/path parity. The ordinary frame review and those remaining limits are documented in [chip-motion-plan.md](chip-motion-plan.md).

## Root diff review status

Reviewed the completed root diff in shared boosted app/UI and standard Baccarat app, plus the new `tests/boosted_presentation.rs`. No blocker found for this bounded AUD-012 correction.

- The `Ok` arm alone inserts the Bet-keyed effect. Failed placement preserves the existing map and changes no money/book/undo state through the unchanged Table authority. The old unconditional `"chip"` EffectManager path is removed.
- Live board geometry comes from the same panel inner rectangle and rendered prefix display width. The implemented effect covers **amount digits only**, rather than the larger amount-plus-placed badge proposed above. At $1.00 it is five cells wide, x19/x18 as documented, preserving the label and ratio. This tighter cue is a deliberate clean presentation adaptation.
- `render_with_elapsed` processes each cue once before local popups/help. The compatibility `ui::render` wrapper supplies zero elapsed; the actual TerminalGame renderer passes its normal elapsed. No tick-based second advance or cached rectangle was introduced. Card/selection/settlement FX retain their separate existing manager and route.
- Reduced mode clears the map at the wager render. Resize, finish and accepted round start clear it. Undo/clear and successful remove/repeat/double clear transient cues without adding financial operations. Failed repeat/double/remove do not create or restart a cue. Same-Bet insertion replaces only that Bet's effect, and another target retains its independent timer.
- The adjacent standard Baccarat change captures `result.is_ok()` before matching it and gates the existing betting-panel pulse with that accepted boolean. Its record-edit, sync-balance and table calls remain unchanged.

Root reported **three new focused tests passing**, covering both independent variants and both sizes, plus **15 existing Baccarat, 9 Lightning Baccarat and 8 Golden Wealth Baccarat tests passing**. This child inspected the tests and source but did not rerun them. The new test assertions use full buffers rather than text alone, baseline-render the rejection case, require two distinct nonempty localized changed rows, include acceptance before first draw, verify post-duration buffer equality and preserve financial equality on resize/undo. They are relevant regression tests for the reported visual defect.

Nonblocking test holes: same-target restart while another cue expires, a failed attempt while an earlier accepted cue remains active, explicit popup overlap, runtime reduced-mode transition and an undersized resize fallback lack dedicated executed assertions in this increment. Those paths are covered by the source-level lifecycle review above where implemented. A future presentation regression test can add them when those flows change; current focused passes must not be described as all animation/parity coverage.

This is a reviewed patch with root-reported focused passes, **not a newly admitted full suite/process/PTY candidate**. Root must bind any later admission to the resulting binary and source hashes. Normal-capture animation timing/path and broad target/outcome fidelity remain open; existing ordinary capture closure has not changed.


## Reviewed working-source hashes

These identify the read-only source/test snapshot reviewed; they are not a committed SHA or built-binary admission.

- `src/boosted_baccarat/app.rs`: `19808eaad387a16791aef385ab5892af407cb20da8a343b4d862fa2fee251ac8`
- `src/boosted_baccarat/ui.rs`: `5176bd4235b1fc78798e4e6a9378b173fd8282f74189c70b7c720caed34a3a68`
- `src/baccarat/app.rs`: `6e38778c3999c3f8ab34b38c3a60379f8f9936ea679837f791f343e8123c8761`
- `tests/boosted_presentation.rs`: `980782280902079561358b30bf7581658959499806ee0abeb23dc812c3b7d657`
