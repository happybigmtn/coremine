# Ticket 34 review-fix campaign

Working tree: `/home/r/Coding/Evolution-wt/t34`; unchanged Git HEAD
`61c47935634c70da4d7f5d930b7217d61754d97d`. This directory is the new append-only
review-fix evidence campaign. Original campaign files and both independent reviews
remain unchanged. No Git writes or exact-model recheck were performed.

## Changes and reasoning

`changed-paths.txt` and `review-fixes.patch` describe the seven-path delta from HEAD.
The admission helper retains identical min-mean/max-variance/max-cumulant chain handling;
the clock and rendering helpers retain existing state changes and text. Explicit
alternatives replace the nine reviewed domain fallback locations. `manual-audit.json`
records authored decisions (including hidden macro conditions and let-else), with raw
parser diagnostics in `standards-ast-audit.json` and `ast-audit-final.log`. All conceptually
changed functions have ≤8 decisions and ≤100 physical lines; new Rust lines ≤100 columns.
Four inherited exhaustive dispatchers remain the previously accepted exceptions.

The fractional-law test uses explicit native `Result` matches and independent Decimal100
integer bounds, without floats or lint suppression. Exact K·10¹⁸ is
−1242968766479430.3896681100875728540244123703454663584…; the inclusive directed-up
minimum is −1242968766479430 and the documented precision bound gives maximum
−1242968766479421. `independent_oracles.py` recomputes these values independently.
Both `rounding-mutation-*` and `rounding-boundary-mutation-*` preserve assertion-based
RED evidence: −1242968766479439 and the nearest incorrect −1242968766479431 fail.
Each harness restores the production law byte-for-byte in `finally`; no production
math implementation changed.

Optional `QuoteTerms.carry_life_epochs=None` is omitted from canonical serialization,
preserving legacy non-carry sealing. `Some(7)` is serialized and bound to Lightning
quote identity; removing it or changing it to six changes the ID. The new focused
public quote test preserves old IDs as literals, so regenerating the fixture cannot
make the backward-identity assertion vacuous.

The global `Policy.lightning_carry_life_epochs=7` commitment intentionally remains.
It changes current policy identity for every game. The American Roulette tracer fixture
therefore needed a current-policy regeneration through the real adapter. The exact
old fixture is `legacy-american-roulette-tracer.jsonl`. The independent ordered-JSON
comparison permits only global policy hash, dependent quote IDs, and payload hashes;
only sequences1,6,9 change among13 events. All cash, credit, stakes, results, event IDs,
and sequencing remain identical. The Python oracle replays both to an identical entire
Replay state. This preserves old data under its original model/policy identity; current
QuoteService deliberately requires a re-quote under the active policy. This change does
not promise current-policy acceptance of an old-policy quote.

## Retained failures and diagnostic corrections

- The original independent full-root failure and member-clippy failure remain in their
  original review/coordinator evidence; they are not rewritten here.
- `fixture-red.log/.exit`: original stale seq6 quote, exit101.
- `fixture-green.log/.exit`: first attempted serialization-only correction still fails
  seq6, exit101. Its filename is historical; this is a failed attempt. The second cause
  is the intentional global policy hash change, subsequently addressed by regeneration.
- `fixture-hash-oracle.log` is empty: an aborted ad-hoc hypothesis incorrectly treated
  adding null alone as the whole cause. The independent ordered-JSON oracle supersedes
  that hypothesis and verifies both policy identity and entire fixture semantics.
- `quote-identity-red.log/.exit`: new regression fails without skip-None serialization,
  exit101; `quote-identity-green.log/.exit` passes after the fix.
- Both rounding mutation Cargo runs exit101 at the expected directed-bound assertion;
  wrapper exits0 establish expected rejection and source restoration.
- `python-legacy-replay.log/.exit`: an initial diagnostic referenced a nonexistent
  `Replay.equity` field, exit1. Corrected comparison uses the entire Replay object in
  `python-legacy-replay-corrected.log/.exit`, exit0. The empty
  `python-legacy-replay-green.log` came from an incorrect root `.venv` path (exit127);
  the corrected command ran the simulator's actual private interpreter.

## Commands and qualification

All Cargo jobs are serial, private `target-local`, `CARGO_BUILD_JOBS=2`.
`qualification-commands.json` records the exact final commands;
`qualification-results.json`, per-command `.exit` and `.log` files record completion.
`qualification.py` continues through every required gate and never mutates source.

Focused commands recorded separately:

- `cargo test --test economy_journal`:21 pass, including re-quote fixture check.
- `cargo test --test economy_tracer` with `UPDATE_ECONOMY_FIXTURES=1`:2 pass;
  this is the documented real-adapter fixture updater, not hand-edited economics.
- `cargo test --test lightning_blackjack_economics`: see final exit/log.
- `cargo test -p edge-math`:55 pass before mutations; final restored check also required.
- Simulator `.venv/bin/python -m pytest tests/test_fixture_log.py`:8 pass.
- `python3 independent_oracles.py`: Decimal and all13 fixture semantics pass.
- Corrected simulator old/current complete Replay equality: pass.

This is source and test qualification only. Ticket35's simulation/importance-sampling
qualification remains outstanding: Lightning Blackjack stays not offered for value and
earns zero EDGE. Economics, MODEL_ID, authored JSON parameters, and original exact-model
results are unchanged. The serialization delta and fixture repair require coordinator
checkpoint and independent spec re-review before acceptance.

## Final frozen result

Source is frozen after all jobs exited. Use **`frozen-review-fixes.patch`**,
**`frozen-source-manifest.sha256`**, **`frozen-tracked-source-manifest.sha256`** and
**`frozen-changed-source.tar.gz`** for the final candidate. Archive SHA256:
`413f10ad28b89d6c6ba05e2c32e6d544ef6c8625b0f6a1a696d76fd46a45ddeb`.
Earlier `source-*`/`final-source-*` artifacts remain as exact pre-rewrite/pre-format
snapshots; they are deliberately retained, not the final acceptance source.

- Root full suite: **849 passed,0 failed,4 ignored**,75 result sections,exit0.
  `root-test-totals.json`, `root-tests-green.log`, and the original
  `tracked-source-manifest.sha256` pin that invocation. Root all-target clippy passes.
- Economic guard: exit0 (87 passed,1 ignored). Economy docs and par sheets: exit0.
- Final frozen member suite: **55 passed**,exit0 in `frozen-edge-math-green.log`.
  `frozen-member-clippy-green.log` and `frozen-fmt-check.log`: exit0.
- Final independent strict-direction mutations: both Cargo exit101 at their expected
  directed-bound assertion; wrappers exit0 and restore production law byte-for-byte.
  `final-rounding-boundary-mutation-red.log` rejects exactly −1242968766479431.
- Final AST/manual audit: all conceptually changed functions≤100 lines and≤8 authored
  decisions; new Rust lines≤100 columns. Law test is30 lines/3 decisions.
- `git diff --check`: pass. No Git mutation or exact-model rerun.

Exact source attribution: `pre-rewrite-source-verification.exit=0` proves every tracked
source hash was unchanged throughout rootfull/guard/doc checks. The only later source
change is `crates/edge-math/tests/law.rs`: return-unit explicit successful/error Result
matches replace Result-returning assertions; numeric bounds and parity requirement are
unchanged. The final55-test/member-clippy/fmt gates use the frozen version. Root test and
guard do not run this member-only test, so the coordinator explicitly directed no repeat
of unaffected broad root checks. `post-root-attribution.json` records this boundary.

Additional retained failures: the first member-clippy attempt in this campaign exits101
for `panic_in_result_fn` after removing unwraps; `member-clippy-green.log` is historically
named and is a failed attempt. After the explicit-match correction, member clippy passes.
The first final fmt check exits1 for a102-column error arm; `final-fmt-check.log` retains
the exact diff. Formatting corrected only that member-test arm; all frozen gates pass.
`final-ast-audit.log` retains the intermediate102-column diagnostic; the frozen audit is
clean. No new lint waivers were added; the test file's inherited panic expectation is
unchanged.

**Remaining external qualification:** `client-doc.log` exits1 for seven inherited missing
references in this isolated worktree (`docs/visual-delivery-current.md`, `research/evidence/`,
its catalog visual paths, and `scripts/play-development`). No CLIENT or referenced path
was changed by this ticket or these fixes. This baseline failure is disclosed, not repaired
by inventing files. The new optional serialization behavior/real-adapter fixture repair
still requires independent spec re-review after coordinator checkpoint; economics and
MODEL_ID have not changed. Ticket35 remains outstanding as described above.
