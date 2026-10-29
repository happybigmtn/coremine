# Independent review of XXXtreme winning native integration

**No blocking discrepancy found in the reviewed fixture, keyboard test, or compact information layout.** The new native test ran and passed against the recorded 37-straight book and 600× winning settlement. The bounded source/test behavior and both packaged replay journeys are verified. The final finite candidate campaign is also admitted below; full game and catalog parity remain separate.

## Exact reviewed inputs and execution evidence

| Input | SHA256 |
|---|---|
| `games/xxxtreme-lightning-roulette/fixtures/ordinary-full-straights-600x-win-001.json` | `ae8c2b98815f954c3e96dd2d6d712e3e309267594caf2e220bc910957141c92c` |
| `src/xxxtreme_lightning_roulette/ui.rs` | `d52b50d3ae29aec0f78d6158773e87258afeb371bb5227c8146e3f2f71a0030f` |
| `tests/xxxtreme_lightning_roulette.rs` | `85424fb3c8e5dade7cbceb6ba7f2e751f6c6faa1c625983befcdfc3da173f11b` |
| `scripts/bind-xxxtreme-win.py` | `2b5bcc1ad21f1d283b62e7dbb0093e0ebbd012905b738a9b4a65f3ed5136eaf8` |
| `target/debug/evolution-terminal` | `147a1634126b683a4ef60c00b0126e515220642c080b51d1fda53fbe36deda36` |

The public fixture is **byte-for-byte identical** to the independently prepared ordinary capture fixture. Its request/result evidence is bound by [the capture report](xxxtreme-win-followup.json#ordinary_round), including each accepted target, stake debit, returned payout row, and source identity.

The reviewer read the actual retained files under `research/evidence/terminal/xxxtreme-win-v1/preliminary-source-checks/`, verified their hashes, and counted **145 named passing test executions, zero named failures**. The new `ordinary_full_straights_win_keyboard_reveal_and_receipts_match_capture` passes at `cargo-test.log:252`, within the ten-test XXXtreme suite. Root's retained commands report exit0 for the complete locked/offline test run, Clippy with warnings denied, and binary build. The reviewer did not run Cargo or the binary independently.

| Retained preliminary evidence | SHA256 |
|---|---|
| `cargo-test.log` | `870ba71353bf4bc87906aecc8c5e8f44139f42b96aea9528ef45465ac10524b6` |
| `cargo-clippy.log` | `d1d541e5934e6c483098b0ae4152a60be59ccd9fd02225395740ad1e4c2b8856` |
| `cargo-build.log` | `22e0df986057b9ba5be07526ac5fb348862a3dedef42108383cc3e088acbb889` |

The preliminary inventory contains145 inputs. At review,142 still match; the only differences are the two new XXXtreme process scenarios and `scripts/index-terminal-validation.py`, expanded for the final campaign. Compiled source, tests, Cargo inputs, and this fixture match. Therefore the preliminary aggregate inventory digest is **not** a current packaged-admission digest. The preliminary command records refer to their original outer directory; this review resolves their actual retained location explicitly and verifies content hashes there.

## Behavior checked against the ordinary receipts

The new test explicitly selects the captured $0.10 chip through `i→1→Enter`, without a debit. It then places each Straight0..36 through `b→number→Enter`, checks that highlighting does not debit, checks each exact target stake and incremental balance, and verifies $3.70 active / $996.30 balance. Its rendered table check examines chip markers at the native straight-cell regions at both64×22 and132×40.

Normal-motion replay locks edits during the round. The test checks rendered public buffers as well as accessors: first number1/100× is visible, final600× remains hidden before the addition gate, the later public multiplier is600× with components100+500, and winning result1 stays hidden until the result gate. Balance remains$996.30 until settlement. Both normal and reduced-motion replay reconcile37 settlement rows: Straight1 has10-cent stake,6000-cent gross,5990-cent net; each other target has10-cent stake,0 gross,−10 net. Final balance is105630c, aggregate return6000c and net5630c, matching the ordinary receipts exactly. Additional tick/finish calls do not add another history record or credit.

The compact UI change replaces a long wrapped book with one count/total row and preserves `v` for exact stakes. Short, unwrapped selected context and message rows leave the public lightning line visible for the captured three-tower round. The full-size layout retains its detailed book. This changes presentation, not bet eligibility or payout rules.

The header distinguishes capture replay from synthetic local demo. `start_spin()` refuses another round once the recorded fixture has been consumed; local rebet does not silently generate another outcome under the capture label. Rebet/undo after the captured settlement are explicitly local checks, giving105260c/370c and then105630c/0c. They do **not** prove the browser accepted a second wager.

## Ledger scope and remaining gaps

The binder closes exactly **37 enabled-placement rows,37 observed outcome rows, and one scoped boosted-winning behavior row**:75 verified rows out of679. The one winning branch is Straight1; the36 other observed branches are losses. Their other winning branches remain open. The double-strike visual-addition row is partial, and overlapping inside/outside books, ordinary rebet/recovery, chain wins, cap boundaries, and the remaining120 inferred target placements remain open. No percentage of overall fidelity follows from these counts.

The source browser controls returned to `Default` transiently, then read `Disabled`, and a later probe encountered session expiry. Stable executable restoration remains unresolved. The source frames establish final600× presentation and the winning impact, while the separate100→600 visual transition was incompletely sampled. The native4.6-second timeline is an explicit compressed adaptation; passing its reveal gates does not establish exact source timing or animation crispness. Continuous native process evidence may strengthen this bounded check after it executes, but cannot retroactively close those ordinary capture gaps.

The reviewer flagged the specification's phrase “remaining157-target base topology” for clarification to120 remaining targets within the157-target roster. Root corrected that wording during review. This was a documentation precision issue, not a payout discrepancy.

## Independent packaged-process addendum

Both new ordinary-fixture replay process scenarios have now executed successfully against `target/debug/evolution-terminal`, whose actual hash was independently checked against `147a1634126b683a4ef60c00b0126e515220642c080b51d1fda53fbe36deda36`. The reviewer inspected their actual normalized frames, not only generated index labels. Both exit0, have no truncation, and report verified owned-process cleanup.

| Capture | Frames | Capture SHA256 |
|---|---:|---|
| `research/evidence/terminal/xxxtreme-win-v1/native-xxxtreme-full-straights-win-64.json` |421|`9581f4ddf8befd0cef7c29b905af12d55c4d918c7cff0b0c537492c867c8788d`|
| `research/evidence/terminal/xxxtreme-win-v1/native-xxxtreme-full-straights-win-132.json` |495|`1427fc5c1eed74242394ff9febaf9e284084b4c489e71ed84db3058ae9234f05`|

Each capture contains37 `●.1` stake markers on its placed board and displays balance$996.30/on-table$3.70. The132-column view also contains one standalone legend glyph; that is not a38th stake. The64-column view keeps its37-target aggregate summary, selected10-cent stake/chip, and public lightning visible. The larger view keeps the detailed wrapped book and separate double-strike components.

All sampled frames from2100–4390ms hide600×, and all sampled frames from2100–5200ms hide `RESULT 1`. The first observed public transitions are:

| Terminal size | Number1/100× | Number1/600× | Winning result1 | Balance$1056.30 |
|---|---:|---:|---:|---:|
|64×22|2790ms|4410ms|5310ms|5830ms|
|132×40|2810ms|4440ms|5350ms|5850ms|

The spin input is scheduled at2000ms. These are first observed **normalized process-frame timestamps**, not exact browser animation timings. The terminal explicitly presents100→600 before revealing the winning number and credits later. The baseline browser's separate100→600 component transition remains incompletely sampled, and its significantly longer pacing remains a deliberate terminal adaptation.

The actual late frames show balance$1056.30/on-table$0, RETURNED$60/NET$56.30, and public1/600×. Native `r` then shows balance$1052.60/on-table$3.70; native `u` restores balance$1056.30/on-table$0. Those are successful local input journeys. The original browser's transient controls and expired subsequent probe still leave ordinary stable recovery open.

These two scenarios strengthen the exact-fixture native boundary. At this addendum's initial review, the broader34-process campaign and generated index were pending. The final admission update below records their later completed state separately.

```json
{
  "reviewer": "adversarial",
  "findings": [],
  "residual_risks": [
    "Ordinary stable executable controls and session recovery remain unresolved",
    "Variable source frame cadence does not prove the intermediate100-to600 reveal or crisp timing",
    "Finite exact-candidate package is admitted; full game and catalog parity remain incomplete",
    "Remaining target, chain, cap and overlapping-book branches remain independently open"
  ],
  "testing_gaps": [
    "Two new native process scenarios are independently inspected; full behavioral parity remains separate from finite package admission",
    "PaperRNG, EDGE accounting events, economics and onchain integration remain deferred"
  ]
}
```

## Final candidate admission update

Root completed the final campaign after the bounded review. The reviewer independently checked all145 current input hashes against [the final index](../index.json), with no mismatches. Binary identity remains147a1634…; the current source/input digest is `afa1b27f4e26cfc4e5f1c8cb6aec103fa3ce0122961a7d3f18129bf5a853ad5f`. All34 retained process artifact hashes, their embedded executable hashes, exit0, absence of truncation, and owned-process cleanup match. The index reports104 passing semantic checks and48 passing independent PTY cases; the reviewer independently inspected the two new XXXtreme frame sequences rather than reinterpreting all104 historical checks. Final test/Clippy/build logs have verified hashes and successful recorded exits. This establishes the finite exact-candidate package boundary, not full catalog parity.

The binder was subsequently changed to `terminal_state: verified-capture-linked` and an explicit `terminal_validation` stating that the tenth native test passes while exact process/source/binary admission belongs to the separate index. The reviewer re-read and accepts that scoped wording; the binder hash above is updated. Stable ordinary browser recovery remains open, the double visual-addition row remains partial, and cap/chain/remaining target branches remain open. These changes do not modify compiled source, tests, or fixture.
