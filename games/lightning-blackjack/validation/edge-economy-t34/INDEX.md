# Ticket 34 recovery campaign, 2026-10-17

Worktree `/home/r/Coding/Evolution-wt/t34`, branch `edge/t34`, recovery base `0dc69e9`.
This index retains failures and intermediate results. They do not qualify the final candidate.
Coordinator owns Git, base integration and final broad admission. No browser capture or
executable promotion is claimed; this is the local economy implementation, not ticket 35's
simulator/IS qualification. The game remains not offered for value and earns no EDGE.

## Recovery findings and regression evidence

| Finding | RED | Resolution / evidence |
|---|---|---|
| A3 omitted held carries | `carry-red.log` | added carries to table total; `carry-green.log` |
| Quote/policy did not disclose seven-close life | `disclosure-red.log` | both disclose 7; later carry suites |
| Journal accepted understated or unknown carry liability | `liability-red.log` | exact model payable and offered-m check; `liability-green.log` |
| Candidate-only shared draw risk omitted another account | `shared-draw-red.log`, `aggregate-red.log` | conservative aggregate potential bound; `aggregate-green.log`; subsequently strengthened to enforced round independence |
| Reattaching wallet lost paid boost in UI | `restore-red.log` | restore from ledger; `restore-green.log` |
| Late void restored an expired carry | `expired-void-red.log` | restore only within original life; `expired-void-green.log` |
| Mandatory fee could sell an unsafe successor after valid redemption | `chain-red.log` | certify every reachable multiplier and reserve entire chain; `chain-first-green.log` |
| Whole-cent risk rounding rejects a safe minimum round | `fractional-red.log` | directed fixed-gain cumulant; `fractional-green.log` |
| Caller-selected duplicate key could correlate independent rounds | `duplicate-draw-red.log` | owner + journal reject reuse before fee/carry consumption; `duplicate-draw-green.log`; final suite adds replay, void and cross-game cases |

| Rolling buffer used a mean-zero cash bound for paid carries | `buffer-red.log`: 1,715,000 vs5,583,786.97 cents² | shared actual carry law; `buffer-green.log`; buffer-final.log verifies 2×/25×, all81 grid points and closed-hour v̂; final buffer suite pending |
| Acceptance released a still-restorable payable before chance | `pending-payable-red.log`: both public lifecycle tests fail with0 vs1,606 cents | `pending-payable-green.log`: healthy close/void and past-expiry settle/void, conservation/replay, exact-once release |
| Pointwise adverse rounding did not prove a variance upper bound | `variance-rounding-red.log`: public A5 undercounted synthetic exact variance by2221 raw quanta; `variance-rounding-compile.log` retains corrected test type error | `variance-rounding-complete.log`, exact Fraction36-case audit, interval/residual bounds, two separate mutation kills |
| Same-account overlapping rounds could overwrite a paid carry on void | `overlap-red.log`: owner accepted overlap and forged journal event mutated projection | owner/admission/replay sequencing guard, defensive void preservation; `overlap-green.log`, final lifecycle suite and three mutation kills |

`chain-carry-green.log` is an intermediate **failed** run:10 passed/5 failed. It exposed stale
10 CHIP liability literals, an unsupported shared-draw acceptance fixture, above-L stakes
that now correctly fail the complete chain certificate, an invalid101-cent chip fixture,
and the daily buffer's effect on K. These are retained. The final suite uses the table's
valid1 CHIP quantum, checks larger valid stakes are refused without consuming the carry,
and separately verifies ordinary paid redemption after a greater-than94% capital shrink.
`carry-final.log` is also intermediate, not final qualification.

## Independent arithmetic and mutation checks

`arithmetic.py` uses Python Fraction and the JSON's exact rational fields; it imports no
Rust implementation. `arithmetic.json` records all h(m) payables, seven-close boundaries,
all 12 reachable-state mean/variance/cumulant witnesses at1 CHIP and10 CHIP, the50L reserve,
and the32-identity m2→25 growth witness. It also audits exact interval/residual variance bounds for all12 multipliers at36 Main/limit combinations, with exact rational synthetic boundary values. The historical shared10 CHIP calculation remains
explicitly labeled unsupported; duplicate keys are now invalid commands.

`mutations.py`, `mutations.json`, `mutations.log` and `mutation-*.log` retain four successful
mutation kills before the complete-chain extension: omission of payable fromX, one-close
early expiry, loss of guaranteed redemption, and omission of next potential. The complete-chain extension adds `chain_mutations.py`, `chain-mutations.json` and three
more assertion-based kills: omitted successor certification, omitted chain reservation,
and omitted journal draw uniqueness. Each mutation restores the original source bytes;
no compiler failure counts as a kill. All seven mutations were killed. `buffer_mutation.py` and `buffer-mutation.json` add an
eighth executed-assertion kill: omitting the buffer's actual carry law. Source bytes were
restored before final checks. `pending_payable_mutation.py` adds a ninth executed-assertion kill for releasing pending payable at acceptance; its JSON and log record source restoration. `variance_rounding_mutations.py` adds two more assertion kills for missing gain intervals and missing residual variance. `overlap_mutations.py` adds three for admission/replay sequencing and void overwrite. All14 mutations kill executed assertions and restore source bytes.

## Commands and scope

All Cargo runs use `CARGO_TARGET_DIR=/home/r/Coding/Evolution-wt/t34/target-local` and
`CARGO_BUILD_JOBS=3`. Early focused/clippy commands were queued concurrently on this private
target; subsequent commands are serialized per coordinator instruction.

- `baseline.log`: recovered economy/quote/game focused baseline, including the A3 failure.
- `clippy.log`: clean intermediate `cargo clippy --all-targets -- -D warnings`.
- `chain-clippy.log`: clean complete-chain clippy; final source is also clean in `clippy-final.log` (20.19s).
- `chain-final.log`: complete-chain focused suite:16 passed,0 failed (16.55s).
- `full-test.log`: broad `cargo test` was stopped before the suite when coordinator found
  the worktree base predates tickets 16/21/24. It is **not** a completed full-suite result.
- `math.log`: `python3 research/economics/verify_math.py --check`, artifacts consistent.
- `economy-doc.log`: initial failed stale model-ID check, retained.
- `economy-doc-final.log`, `economy-doc-chain.log`: successful `scripts/check-economy-doc`.
- `par-sheets*.log`: successful `python3 research/economics/par_sheets.py --check`.
- `client-doc.log`: existing `scripts/check-client-doc` failures for missing retired
  visual-delivery docs/evidence paths/scripts; CLIENT.md is untouched.

`model-check.log` is the exact source-independent
`python3 research/economics/models/lightning_blackjack.py --check`. The existing pool has20
workers, all at nice+10. It was already started before the coordinator imposed 6 workers for
future runs; retained instead of discarding expensive work. The wrapper changes only
`os.cpu_count()` to 20, not model arithmetic, cases or artifact comparison. Both v1 and v2 passed; durable exit0 and completion time are recorded in
`model-check-result.json`.

`fmt-final.log`: final `cargo fmt --all` passed. `economy-doc-final-chain.log`,
`par-sheets-final-chain.log` and `math-final.log` passed after labeling the35.86 CHIP
par-sheet value as a steady-state reference rather than a live fresh-fee limit.
`focused-final.log` is an INCOMPLETE combined run:40 Blackjack and22 custody tests
passed, then the unchanged American-book property was interrupted to fix the newly found
buffer gap. It is not an aggregate pass. `buffer-focused-final.log` passed all20 buffer tests, then13/14 Lightning Blackjack tests passed; one stale help-label assertion failed, so the economics binary did not run. The corrected label keeps reference uncertainty and the authored local policy visible; this failure is retained. `focused-complete.log` then passed20 buffer+14 game+41 economics tests. After the variance bound, `focused-variance-complete.log` passed20 buffer+14 game+43 economics tests (both120kround sessions included). `carry-lifecycle-final.log` then passed24 carry tests after sequencing/void defenses. `carry-restored-final.log` passed24/24 after all14 mutations restored source; final `clippy-frozen.log` passed in14.87s, `fmt-frozen.log` and `diff-check-frozen.log` passed. The final small game/reachability checks verify the standards cleanup. `STANDARDS.md` records the exact authored-decision interpretation, AST span checks and inherited exhaustive dispatcher counts for independent review.

## Outstanding qualification

The coordinator must checkpoint this candidate and merge current `feat/edge-economy` into
this old base before formal review or final checks. Required after integration: frozen
manifest, standards review, independent spec review, full `cargo test`,
`scripts/economic-guard`, final clippy/fmt/doc guards, and ignored quote release checks from
the handoff. The exact model check has already passed independently. Ticket35 remains the separate
simulator/IS carry-chain gate; no value/EDGE status changes here.

Final documentation checks: `economy-doc-frozen.log` and `par-sheets-frozen.log` passed.
`client-doc-frozen.log` retains the same preexisting seven missing CLIENT reference paths;
CLIENT.md was not edited. No broad economic-guard/full-suite pass is claimed on this old base.
