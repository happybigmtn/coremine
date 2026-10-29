# Accepted-target chip cue: AUD-012 patch plan

Read-only review, 2026-10-12. This document proposes a bounded presentation fix in the shared Lightning Baccarat / Golden Wealth Baccarat client. No source, Cargo, existing coverage ledger or Git changes were made. This plan does not close AUD-012 or assert full native animation parity.

## Confirmed defect and authority boundary

`src/boosted_baccarat/app.rs:240–260` calls `Table::place`, writes either its accepted message or its error, then schedules the same `"chip"` effect unconditionally unless reduced motion is enabled. Its effect area is `stage_area`. `src/boosted_baccarat/ui.rs:51` sets that area to `rows[2]`, the Player/Banker card row; the five wager rows are rendered separately at `rows[3]` (`ui.rs:152–179`). Thus a successful wager flashes cards, and an insufficient-balance or limit rejection also flashes cards.

The accounting authority is already correct for this failure: `rules.rs:305–331` checks eligibility before snapshot, balance debit or book mutation. Keep that method and its whole-dollar, fee, limits and aged-shoe policies unchanged. A cue is a consequence of `Ok(())`, never an indication that the app merely attempted a wager. Do not add a second debit, defer acceptance to animation completion, or infer success from a highlighted menu entry.

Both typed sessions delegate to this shared app (`src/lightning_baccarat/app.rs` and `src/golden_wealth_baccarat/app.rs`). One shared patch fixes presentation in both without merging their rules or independent evidence.

## Minimal patch

1. Add a presentation-only `pub(super) chip_cues: BTreeMap<Bet, tachyonfx::Effect>` to the shared App and initialize it empty. Keep the existing `effects: EffectManager<&'static str>` for card/selection/settlement effects. The routing identity of a chip cue is the accepted `Bet`; it must not follow a later change to `selected`.
2. In `place`, bind the selected amount once, call `table.place` once, and match its result. Only the `Ok` arm inserts `fx::fade_from_fg(GOLD, (250, Interpolation::SineOut))` for that Bet when normal motion is enabled. Do not give this effect a cached area. An accepted second chip on the same Bet replaces that Bet's short cue; two accepted different targets retain two independent cues. The `Err` arm changes only the existing error message/selection behavior and neither creates nor restarts a cue.
3. Pass the existing render elapsed duration into `ui::render`. After drawing the wager rows, resolve each active cue's current rectangle, call `effect.process(elapsed.into(), frame.buffer_mut(), rect)`, and retain it only while `effect.running()`. Do this before drawing the local bet/chip/help overlays so the overlays remain visually clean. A zero render elapsed under the host theme menu pauses these effects just as it pauses current effects; no new clock is needed. Do not also advance the same cue in `tick`.
4. Process only a live wager's visible amount badge. The persistent base renderer always shows the accepted amount; the cue changes foreground color briefly and never hides digits, alters money or moves the authoritative row. The existing message already reports the increment and fee. A 250ms amount-arrival fade is a deliberate terminal adaptation; a flying chip path or additional fee flight is not established by this review.
5. Clear presentation cues when an accepted round starts, when finishing/skipping a round, on undo/clear/remove or accepted full-book edits, and in `resized`. Those cancellations must not change the book, balance, undo stack or round clock. For failed financial edits, preserving existing cues is fine, but never create new accepted-arrival cues. If `reduced_motion` becomes true, clear the cue map before processing it; new reduced-motion placements update the persistent amount and acceptance message immediately with no transient FX. Current boosted sessions have startup reduced-motion configuration rather than an `m` toggle; do not imply such a toggle exists.

This uses the local TachyonFX 0.25.2 API already pinned in Cargo.lock: `Effect::process` accepts a fresh area when the effect has no stored area, and `Effect::running` supplies completion. An additional EffectManager cannot retarget individual stored effects through its public API; a small Bet-keyed effect map avoids cached screen coordinates and an unnecessary general effect-routing framework.

## Exact target rectangle mapping

Use the same board inner rectangle used to render its Paragraph. For `rows[3].height >= 7`, derive it from the actual wager panel's `Block::inner`; otherwise it is `rows[3]` itself. Bet order is `Bet::ALL`: Player, Banker, Tie, Player Pair, Banker Pair. The accepted amount begins after the current prefix `"{} {:<3} {:<12}"`, which occupies 18 display columns. Derive that offset from the rendered prefix's display width, rather than maintaining an independent hard-coded layout. The cue width should cover `money(stake) + " placed"`, clipped to the board inner/frame bounds, with height 1. It should not flash the entire row, the other targets, the card stage or the fee header.

At frame origin (0,0), the current layout resolves as follows. Coordinates are zero-based terminal cells; they are derived from source and checked against retained synthetic native text previews.

| Size | Card stage `rows[2]` | Wager board | Amount cue x | Player / Banker / Tie / Player Pair / Banker Pair y |
| --- | --- | --- | --- | --- |
| 132×40 | (0,8,132,8) | bordered (0,16,132,19), inner (1,17,130,17) | 19 | 17 / 18 / 19 / 20 / 21 |
| 64×22 | (0,6,64,6) | unbordered (0,12,64,5) | 18 | 12 / 13 / 14 / 15 / 16 |

For `$1.00 placed`, width is 12. For larger target totals it grows with the displayed amount and must remain within the current inner rectangle. Add nonzero frame origins when deriving positions. Never reuse browser canvas coordinates for terminal routing. Below 64×22 the resize fallback renders and cannot paint stale target rectangles; the existing resize callback cancels transient cues. No cue is necessary on an invisible or zero-size target.

## Ordinary evidence inspected

The retained baseline recordings explicitly use normal motion (`no-preference`), passive CDP screencasts and no game-state/timer modification. Their timestamps and hashes are in each capture's `recording.json` and the public evidence indexes.

- Golden Wealth `research/evidence/golden-wealth-baccarat/mixed-v3`: inspected normal frames 00028, 00037, 00053, 00067 and 00080 around the Player click at timestamp 1791846855.969, plus `stake-player.png`. The final accepted snapshot shows a $1 chip at the Player betting target, $0.20 fee text near the center, balance $996.70 and total bet $1.20. The early frames lack the target chip even when the debit begins appearing. These frames establish placement/result geography and an asynchronous visual arrival; they do not isolate a complete measured chip trajectory or exact delay.
- Lightning `research/evidence/lightning-baccarat/mixed-v1`: inspected normal frames 00031, 00035 and 00043 around the Player click at timestamp 1791845617.153, plus `player-placed.png`. Frame 00035 shows balance $998.80 and total $1.20 before a visible target chip; 00043 and the named snapshot show the $1 chip on Player. The card stage remains separate from that betting destination. Timing/path parity is still open.

The captures support a terminal cue attached to the accepted wager and a persistent exact amount. The proposed short localized fade translates that meaning; synthetic terminal color tests will verify routing and cancellation, not retrospectively certify native timing or all bet-target trajectories. Rejected native-motion capture was not reviewed; rejection acceptance is a local presentation/accounting invariant here.

## Meaningful validation for the integrator

Run these against both independent typed sessions, keeping their existing captured settlement fixtures and policies separate:

- **Accepted localization:** perform `b → pp → Enter` and render at +50ms at both sizes. Normal and reduced apps receive identical inputs/accounting. Their only placement-FX color differences must lie within Player Pair's current amount rectangle; card-stage cells and all other target amounts match. After +300ms they render identically and the accepted stake/fee/balance persist. Repeat for Banker to catch selected-versus-target confusion.
- **Rejected placement:** fresh balance 119c, selected $1 chip, attempt Player. Both normal/reduced apps remain balance119, empty book, no cue, no undo mutation, and show the same rejection. Test an aged-shoe Pair rejection as a second eligibility branch. A later rejected attempt must not restart an earlier accepted target's cue; selection may still change as before.
- **Rapid independent inputs:** accept Player then Banker before rendering, change selection to Tie, and verify both cues remain on their accepted target badges, not Tie or cards. A second accepted Player chip replaces only Player's effect and increments its principal/fee once.
- **Resize and reduced parity:** place, partially render, invoke `resized`, then render the other size and an undersized fallback. No old-coordinate paint or panic; amounts and accounting stay unchanged. Enable reduced mode before rendering an active cue and assert no transient color difference or delayed debit. Return to normal without replaying an old cue.
- **Cancellation and privacy:** place then clear/undo/start the captured round before the cue ends. No arrival remains on an empty book or spills into selection/card reveal. Existing captured public-face and settlement privacy tests still pass unchanged. Open local overlays remain untouched by chip effects.

Use color/style comparisons of full buffers, not text-only snapshots: the current defect changes colors while all money/text assertions can still pass. Existing table atomicity tests cover arithmetic but do not verify App-level rejection FX. A focused rejection-render test should be RED against the current code. Root should serialize Cargo and exact-candidate process validation; this child ran neither.

## Existing reusable hooks and scope

`presentation::money`, semantic GOLD/FELT/WHITE, panel geometry and host palette remapping already supply consistent amounts and all-theme effect colors (`presentation.rs:53–88,136–155`). `card_tile` is for public cards, not chip routing. Craps' accepted-only `pulse(Target)` (`src/app.rs:410–420,477–494`) and Dream/Roulette's `Result::is_ok` gating are useful local patterns; their game-specific target enums should not become a universal wager enum.

Standard Baccarat (`src/baccarat/app.rs:141–155`) also starts its betting-panel pulse after Err. Record it as an adjacent follow-up rather than silently expanding this shared boosted patch. This increment need not add chip flights, change stake/fee policy, solve settlement attribution AUD-011, alter normal reveal order, or broaden any capture coverage.
