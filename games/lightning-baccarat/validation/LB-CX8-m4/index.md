# LB-CX8 machine-4 evidence

State: **partial**. The slot yields keyboard ownership and restores focus for Help and the guide.
Native Tab traversal into Help remains a shared-shell dependency, with an ordinary red regression.

Source base: `5c141e56cbcaa39b6357524f905526a5c574df45`; lease reservation `915554e6b`;
red reproduction `d21664486`; slot fix `f4b9d96ca`. No merges or rebases were performed.
The source checksums in [source-manifest.sha256](source-manifest.sha256) include the final fixture
wait and the separate Tab test. Runtime versions, server/bundle digests and the dep-info source
check are in [environment.txt](environment.txt). The Rust tree is unchanged from the base.

These are focused checks on the leased worktree, not frozen-archive release qualification,
full-game acceptance, visual acceptance, or executable promotion.

## Results

Every build and test used `timeout 1140s nice -n 15 ionice -c3`; Cargo used the supplied
`CARGO_BUILD_JOBS=4`, `CARGO_TARGET_DIR` and `TMPDIR`. Commands ran from `web/` unless noted.

| Check | Result | Evidence |
| --- | --- | --- |
| `scripts/worktree-hygiene` (repository root, read-only) | Pass; 631 GB free | Recorded in handback |
| `npm ci --no-audit --no-fund` | Pass; 58 packages | [log](logs/npm-ci.log) |
| `cargo build -p edge-table-server` (repository root) | Pass; private debug binary | [log](logs/server-build.log) |
| `npm run build` | All four runs pass, including bundle guards/budgets | [baseline](logs/web-build-red.log), [first fix](logs/web-build-green.log), [explicit blur](logs/web-build-attempt-2.log), [final](logs/web-build-final.log) |
| `npm run typecheck` | Pass | [log](logs/typecheck.log) |
| `npx vitest run --project unit --maxWorkers=4 src/games/lightning-baccarat` | First run 199/200: existing loop kept two Notes fixtures mounted; cleanup fixed. Subsequent runs 200/200 | [first](logs/unit-attempt-1.log), [second](logs/unit-attempt-2.log), [final](logs/unit-final.log) |
| `npx vitest run --project journeys journeys/lightning-baccarat/notes-help.journey.ts` before source fix | **Red, 0/2:** Escape leaves Help open at 1440 and 1024 | [red](logs/notes-help-red.log) |
| Same journey after inert alone | 0/2: browser focus release is deferred | [attempt](logs/notes-help-attempt-1.log) |
| Same journey after explicit blur | **Green, 2/2:** Escape/Enter, guide Tab, focus restoration, no sent commands or journal changes | [green](logs/notes-help-attempt-2.log) |
| `env EDGE_FIXTURE_PORT=48384 npx vitest run --project journeys journeys/lightning-baccarat/notes-help.journey.ts journeys/lightning-baccarat/notes.journey.ts journeys/lightning-baccarat/guide.journey.ts` | First run 17/18: guide fixture's startup quote raced its baseline. Awaiting that quote preserves the no-new-calls check. **Final 18/18** | [first](logs/journeys-attempt-1.log), [final](logs/journeys-final.log) |
| `npx vitest run --project journeys journeys/lightning-baccarat/notes-help-tab.journey.ts` | **Red, 0/1:** Tab leaves focus outside Help. Open S6/S13 requirement; not skipped or expected-failed | [red](logs/notes-help-tab-red.log) |

The final combined journey run additionally set `EDGE_EVIDENCE_DIR` to this worktree's private
`research/evidence/lightning-baccarat-LB-CX8-m4/final` directory. Earlier reruns' new images were
retained separately and the 20 historical tracked screenshots restored. No historical capture
changes are delivered, and screenshots are not used as visual acceptance evidence here.

## Open requirement and review

`web/src/shell/Shell.tsx:253` prevents the default for Tab while Help is open; `HelpPanel` supplies
no Tab focus handling. The notes now become inert and blur, so the shell receives the key but
leaves focus on the body. The dedicated red journey requires focus inside Help.

Question for the S6/S13 owner: what shell-owned focus handoff and Tab traversal should Notes
use so Tab reaches Help's controls and focus returns on close? No shell changes or game-owned
reimplementation of shell navigation were made.

[Two-axis review](review.md): standards P3 evidence placement addressed; spec P2 Tab dependency
open. The reviewer confirmed the dedicated failing test accurately preserves that gap.

At final remote recheck, `origin/games/lightning-baccarat` was `830f9cd6487b1f0490d0dfbd42a4c89fdda369db`
with LB-CX7 changes; LB-CX8 remained ready/todo and no touchstone `g/lightning-baccarat/LB-CX8`
branch was published. The touchstone owns review, integration and retesting on its newer tree.
