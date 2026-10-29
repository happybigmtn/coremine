# Compact controls integration review

Independent read-only review, 2026-10-13. No source/Cargo/Git/browser actions. The historical defect report `compact-controls-review.md` remains unchanged. This report is scoped to the repaired 64×22 footer and preservation of existing card/chip space, not complete game parity, ordinary browser coverage, or economics admission.

## Source repair verified

`presentation::render_local_controls` explicitly restricts the final physical row to 35 game-local cells at 64×22; `CasinoApp::render` owns the final 29 cells beginning at column 35 (zero-based). The game footer strings no longer repeat host navigation. Their last local rows are 32 cells for Blackjack/LBJ and 34 cells for Dream, leaving 3/1 padding cells respectively. Standard Blackjack now correctly says `←→ seat`; these arrows change selected seat during betting, not a split hand during play.

Literal complete rows, with trailing padding removed:

```text
DREAM, row20:
b bets · i chips · a all · Space spin/skip/continue
DREAM, row 21:
u undo x clear d 2× r rebet ? help F1 games · F3 themes · q quit

BLACKJACK, row19:
b menu · i chips · Enter place · Space deal/skip · ←→ seat
BLACKJACK, row20:
h hit · s stand · d double · p split · y/n insurance
BLACKJACK, row 21:
u undo x clear r repeat · ? help   F1 games · F3 themes · q quit

LIGHTNING BLACKJACK, row19:
b menu · i chips · Enter place · Space deal/skip
LIGHTNING BLACKJACK, row20:
h hit · s stand · d double · p split · y/n insurance
LIGHTNING BLACKJACK, row 21:
u undo x clear r repeat · ? help   F1 games · F3 themes · q quit
```

The complete row 21 strings are exactly 64 cells. Game and host text occupy disjoint regions. `? help`, rebet/repeat, clear, and undo are complete; no old `r rebF1` / `q qF1` joins remain in inspected modal-closed frames. The permanent overview does not imply that every action is eligible in every phase; existing phase-specific routing remains authoritative.

The compact vertical allocations are unchanged: Dream 2+7+6+5+2rows (header/wheel/board/information/footer), Blackjack 4+5+7+3+3(header/dealer/player/chips/footer), and LBJ 4+4+8+3+3(header/qualification/cards/chips/footer). No card or chip row was taken to repair the hints. Standard Blackjack retains its three-inner-row dealer area needed for the public Ace, concealed hole and cash-out offer. No cash-out action has been added to LBJ.

## Retained-log and test review

Root-owned retained logs show155 named tests passing, Clippy `-D warnings` passing and packaged binary build passing. `compact_host_keeps_local_controls_and_global_controls_readable` passed and exercises full `CasinoApp` for each of these three games at 64×22 and132×40, checking help/edit/global hints plus chips/Space and standard Blackjack seat guidance. Its assertion `r re` is weaker than a full rebet/repeat label; the fresh frame review below checks full literals and host-region ownership independently.

Remaining automated layout gaps: the new host test is an initial-render test, not a full resize/modal/theme or all-phase campaign. Existing hidden-card buffer comparisons and cash-out receipt tests still supply privacy/financial checks, but do not by themselves prove complete controls. Fresh process witnesses cover the executed replay phases only. Modal borders may intentionally cover penultimate local rows temporarily; the global footer stays separately owned. Do not count a modal-overlaid row as a modal-closed footer failure or as a complete permanent overview.

## Packaged evidence inspection

The four canonical artifact manifests below identify the replacement binary 9a3ad7c4…; both LBJ manifests contain the actual 20300 ms quit event. All are 64×22, installed REA 6.2.0/PTY provider 3, exit 0, and untruncated. No stale source or scenario-file-only assertion was used for final admission.

| Actual canonical artifact | All rendered frames | Complete local footer frames | Regional/global collisions |
| --- | ---: | ---: | ---: |
| `native-lbj-partial-journey-64-normal.json` | 608 | 602 | 0 |
| `native-lbj-partial-journey-64-reduced.json` | 608 | 603 | 0 |
| `native-blackjack-cashout-64-normal.json` | 243 | 234 | 0 |
| `native-dream-number1-64.json` | 240 | 233 | 0 |

Counts include frames bearing the local footer’s first line and all complete required local rows; startup/teardown/fully obscured frames are not misclassified as permanent-overview evidence. In every counted frame the global group occurs exactly once and occupies columns 35–63. No footer-bearing frame in these final four records has a clipped local second line. First/middle/last serialized states from each final artifact (12 snapshots total) were independently decoded using installed REA 6.2’s pinned `@xterm/headless`: every 64×22 line exactly matched the provider-normalized lines. The entire normalized footer-bearing set was separately scanned for literal full hints and exact last-row region ownership.

Preserved-space witnesses:

- Standard Blackjack frame 109 / 3210 ms retains `c Cash Out $1.63`, the public Ace/covered hole, player J♠Q♠ and all six chip labels. Later settlement/revealed Eight and controls remain visible. The footer includes complete seat navigation, edit and help routes.
- Dream frame 178 / 4510 ms retains the wheel, six bet target tiles,10c selected chip and number 1 receipt: 20c returned / net -40c. The compact footer retains complete spin/skip/continue, all-bet, rebet and help labels.
- LBJ normal frame 529 / 17740 ms and reduced frame 394 / 13100 ms reach round 2 `BETTING RESTORED`, show public dealer/player faces, all six variant chip labels, LAST qualified 1@2x / LAST ordinary 1 allocations, and the fee-inclusive 4-unit losing receipt. Both display complete, separately owned keyboard footers. These observations confirm that footer repair has not displaced the existing card/chip rows; they are not an independent all-branch settlement audit.

Failures remain retained: `before-normal-readiness-fix` holds the original q17000 records, where normal motion failed to start the intended second hand while reduced motion succeeded; `before-qualified-color-fix` holds the subsequently correct financial journeys before the qualified-chip color fix. Final normal/reduced canonical records both reach round 2 with restored controls and contain no `Replay requires original stake and fee` message. Initial failures are not silently replaced by exit 0 claims.

Scoped conclusion: compact footer overlap/clipping is resolved for these exact executed64×22 replay journeys and the host initial-render test at both sizes. Remaining compact history/consequence clipping outside the footer is still open; notably LBJ’s long last-fee/history row can end midphrase at 64. No claim is made that every chip-book history, modal, resize path or all game state fits. This review does not independently admit the qualified-chip GOLD/WHITE repair, general cash-out pricing, other ordinary branches, full terminal parity, EDGE economics or engine integration.

## Candidate binding

Packaged binary SHA256: `9a3ad7c4d4f1e859f717cf90f60aa952286504bdf70652ce91992a9e20461597`.

Reviewed candidate source/test/scenario digest: `8a3c5fc52995c08371f6b312a86c8d574b7dde9eaea0a5bf18b38a062e05fd3e`. Exact listed source hashes match `candidate-before.json`; no source edits were made by this reviewer.

| Reviewed source/test file | SHA256 |
| --- | --- |
| `src/casino.rs` | `79594e7e8db33580523c1fe5c304b999e156ba766b05406286fd67017a8611ed` |
| `src/presentation.rs` | `cd985086bb122b5f86442e9a6bf4549a2ad410cffe30029292528c12770dedc9` |
| `src/dream_catcher/ui.rs` | `6a4f4a729338b77a65ce100d8aecd0157fcbd833a58c583b4de2d71d53d1b144` |
| `src/blackjack/ui.rs` | `f5b827335964169737c5858dbc2b2ba1d5f37e734db08972ba836e823ba54bfd` |
| `src/lightning_blackjack/ui.rs` | `441ff371cc3ef28d93b83ad87fb3ec9f29fd8efee49e926c8ead99af1142aa4d` |
| `tests/casino.rs` | `39d24c3cbf69fd89612cea8565703ad4d884024059d7e9470fd5d4779b032156` |

| Canonical artifact under `lightning-partial-journey-v1` | SHA256 |
| --- | --- |
| `native-lbj-partial-journey-64-normal.json` | `3a1606ee913563a9a1b576c0f2ab50092b1b1e80b4b8416aef6d5385a6bc1f72` |
| `native-lbj-partial-journey-64-reduced.json` | `873332ce94e4131cf947ad3c052abeab1367ad91115e5077211177dbed2d5cd3` |
| `native-blackjack-cashout-64-normal.json` | `ca360475d336260d50f3efa116e3b817c3f357dfbd2aec30f6bc7703148506d5` |
| `native-dream-number1-64.json` | `880373b9ea1cd4f66921fdc807017a3db82e9e23ab8c051ea756a52fd2037cc2` |

| Reviewed retained log | SHA256 |
| --- | --- |
| `cargo-test.log` | `b461bc44d368a20c65e10f127c9674838168409aaec84f1602fd75ea7ad2092d` |
| `cargo-clippy.log` | `593a425f8f53529d8e80a1c5ed96c13e91fe9dfc20a36a08fdba6ee733ee63ac` |
| `cargo-build.log` | `4f27ac380b22e1d975eee20ce727fa8cbc09061177f6253af0777fd4de7b7506` |
