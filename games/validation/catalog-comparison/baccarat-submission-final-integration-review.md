# Baccarat submission — final candidate integration review

Independent offline review of `research/evidence/terminal/baccarat-submission-v2`,2026-10-13. No Cargo, executable launch, browser, Git, source or ledger mutations were performed. Only this report was written. This review admits the **four new synthetic native Baccarat journeys and retained backward-compatible Player replay within the scope below**; it does not independently admit the whole60-process/48-TTY campaign or close ordinary cap-settlement coverage.

## Candidate and build evidence

- Executable SHA256: `a7a453b2b3c5d48209e606f2b9d8710229e82e2afa7c290929f57973472ed110`.
- Guarded input digest: `9c7f0af6d04680a51bf6bf6d5760e6dae8d646af05a9b50e6a38e127c51ad95e`.
- Independently read and hashed all **181** guarded current files: no differences from `inputs-before.json`/candidate map. Recomputed the digest from sorted JSON and independently hashed the current executable; both matched.
- Actual retained Cargo log has **167 named nonzero passing tests**, including **22 named Baccarat tests**, with no failed/ignored/filtered tests in that suite. This is log verification, not a test rerun.
- Retained commands show exit0 for locked/offline tests, Clippy with `-D warnings`, and binary build. Actual log bytes match the command hashes below.

| Evidence | SHA256 |
| --- | --- |
|`candidate-before.json`|`b71a3fcb19c013c61a2dfc5c9539d7b27bd8a2950324858fe11711d707babc3f`|
|`inputs-before.json`|`ff90cf6fa3f8f48d90ddf64922ead7e526861da47921f22cdb23b2003e86f2c5`|
|`cargo-test.log`|`60c7840bc5e77a9ccbd657828531b9819fcd1de5bd93feb5cfc37e5cbd42472e`|
|`cargo-clippy.log`|`2268687d8005446dfd418ae3f866cffcd864e1d0de916f6501d13bca2ffdcac0`|
|`cargo-build.log`|`99f71393b9903dca098310bb446022a4bdee195ea9996f351a787195555210a6`|
|`commands.json`|`171358a83b25086e58e1f1379f1e0578c2517a003a2d3990a94f4266f6d48150`|

Relevant actually executed Baccarat names include `quote_truncation_wallet_gates_and_supplied_policy_do_not_infer_card_threshold`, `capped_preview_keyboard_undo_submission_refund_and_receipt_are_separate`, `empty_submission_keeps_preview_receipt_rng_and_controls_without_a_round`, `partial_double_is_main_first_one_undo_and_repeat_keeps_original_preview_authority`, `free_hand_preserves_paid_prefilter_repeat_book_and_zero_wager_receipt`, `compact_menu_exposes_effective_increment_before_confirming_and_keeps_book_controls`, and `ordinary_player_loss_capture_matches_native_keyboard_journey`. The main Baccarat suite footer is22 passed/0 failed/0 ignored/0 filtered, not a zero-test filter pass.

## Source integration

`rules.rs` and `capture.rs` hashes exactly match [the prior source review](baccarat-submission-source-review.md): supplied limits/coefficient math, negative fractional trim, projection/refund, raw repeat-book authority and free-hand preservation did not change. I reread App placement/start-deal/repeat/free handling: effective debit and single wallet sync remain intact; replay checks precede submission; an empty projection returns before RNG/cursor advancement; refund is credited once before selecting the hand. App changes since that review expose effective preview quotes earlier in menu labels; UI changes shorten compact control text. Neither introduces a new settlement authority.

| Current source | SHA256 |
| --- | --- |
|`src/baccarat/rules.rs`|`fbce2e0ee3038858eb8db6f503c002fffb09628795713135789e2c497692df59`|
|`src/baccarat/app.rs`|`0b464356bf87e0ac5fffbe58bdb4cfee8122df5e86f4714d92e6c5f19e9486bb`|
|`src/baccarat/ui.rs`|`3267130ba67651697246e125107b77c41fcdea5bd4bce75c793e56b90221e53b`|
|`src/baccarat/capture.rs`|`ee475b466b62c76f2b452324d8165650a4009c343a89387d30284448efc73c10`|
|`tests/baccarat.rs`|`23ffbfb4aa49d44147a898358d849835744aa09a641cee2ebe960c2b0a1c3199`|

The earlier deliberate differences remain: zero-effective fractional residual rejected as no-op, enum ordering within same main/side priority, global undo history/preserved cross-table books, undoable clear, and no dynamic server-config progression or optional low-risk/whole-table validator reconstruction. Unsupported policy-map inputs remain outside the reviewed valid positive-limit/rational-coefficient envelope. No paid twelve-shoe coordinator was added.

## Four actual packaged journeys

Every record identifies installed REA6.2.0/provider3, the exact candidate executable, exit0, no truncation and quiesced completion. Dimensions are exactly64×22 or132×40. Actual arguments use `--game baccarat --seed42` and normal/reduced presentation; these are **synthetic local outcomes exercising source-derived preview/submission behavior**, not an ordinary browser fixture. Canonical scenario arguments, events, terminal settings and environment match the actual manifest after removing installed schema defaults (`sensitive:false`, normalization, empty filesystem paths and recorded executable hash). No event or action was substituted.

I independently decoded **all1195 raw PTY chunks** using pinned `@xterm/headless`; every corresponding retained rendered frame matched text exactly. This checks terminal text reconstruction, not pixel or complete animation parity.

| Record under the campaign root | Frames | SHA256 |
| --- | ---: | --- |
|`native-baccarat-submission-132-normal.json`|488|`ca211e2558cedf6ef62adbfdbe9e4326f50985b18a4f48987de5f58fe7da70b0`|
|`native-baccarat-submission-132-reduced.json`|169|`6bb1e3a8207a362c08ed2cf76ad691a5b302a890737cc3b99dea516c0ea4ef00`|
|`native-baccarat-submission-64-normal.json`|381|`c2b77967730ed950495f71e972c8a1dff9bc3ce6e6ecedd5403934cfc60c683f`|
|`native-baccarat-submission-64-reduced.json`|157|`d48db27159742ae739a5cfa3a74c3e05ef3df262e7418b5c0f6362d056724471`|

All four actual journeys demonstrate the same accounting:

1. Player50c and Banker100c preview: available99850c/active150c. Before confirmation the Perfect Pair menu exposes **+$0.75 of $1.00**, including at64 columns.
2. Perfect Pair accepted75c: available99775c/preview225c. Highlighting alone did not debit it.
3. Submission removes below-minimum Player50c first, reducing combined mains; then Perfect Pair75c trims to50c. Submitted Banker100c+PerfectPair50c totals150c; refund75c restores available99850c. Normal captures show `Deal $2.25 → $1.50 · refund $0.75 · Player/Perfect Pair`.
4. The seeded paid hand is a **3–3 tie**. Completed Banker row: stake100c/fee0/RETURN gross100c/net0. Perfect Pair row: stake50c/fee0/LOSS gross0/net−50c. Whole principal150c, returned100c, net−50c, final **99950c/active0**. Removed preview75c is absent from receipt principal/net; it is a pre-deal refund.
5. Repeat restores the original225c warned preview, reserving available99725c; undo restores99950c/active0 while R1 receipt remains unchanged.
6. Free hand produces R2 zero-wager completion with returned0/net0 and unchanged99950c wallet. Repeat after that free hand again restores225c, proving paid `last_preview` survived; its undo again returns99950c/active0, with R2 free receipt preserved.

Representative first frame times in milliseconds, ordered as quote /225 preview /paid receipt /first repeat /first undo /free complete /repeat after free /final undo:

-132 normal:1110 /1440 /4740 /5540 /5840 /9040 /9440 /9840.
-132 reduced:1110 /1440 /1910 /2740 /3010 /3340 /3740 /4040.
-64 normal:1140 /1440 /5000 /5540 /5840 /9020 /9440 /9840.
-64 reduced:1140 /1440 /2300 /2740 /3040 /3340 /3740 /4040.

Normal-mode early deal windows contain29 compact/37 wide frames in the first700ms after actual input: none shows card rank/suit faces or the future tie result. Reduced mode intentionally skips that animation interval. The displayed terminal is labeled OFFLINE REFERENCE; these records are not promoted to ordinary Evolution settlement evidence.

## Original replay and failures retained

Original `games/baccarat/fixtures/player-loss-natural-nine.json` remains **schema1**, unchanged SHA256 `ea68e42f7534fb423b399e7b85391251f1c7f6e01d5282620b04b44464e97c18`. Its original Player100c loss remains gross0/net−100c/final99900c. `baccarat-player-capture.json` SHA256 `fd2f1d8f47cd02fed09a7ec3c2569194f3f2ce67a6f8d438c6f02f17e82629c6` identifies the new executable, exits0, and actually shows999.00 after settlement,998.00 on repeat,999.00 restoration and net−1.00. The named ordinary replay test also passed. Schema1 compatibility was retained; the new synthetic225→150 book was not fabricated as an ordinary fixture.

Actual preflight failure is preserved in `before-menu-label-test-fix/cargo-test.log`, SHA256 `1ae0f288e3b1f167d60c4578d9b0565d3f691cee7ce64541e14cebc545044637`: Casino suite8 passed/1 failed because a test expected the old “placed” wording while the menu exposed “reserved.” Archived command metadata has exit101 and the same log hash; its original retained-path string predates moving the file into the archive, so the archive path is the actual authoritative location. Final passing logs are separate. `initial-failures.md` additionally describes older tool-returned minimum/atomicity failures; those are documented historical observations, not invented retained raw logs.

## Completion states

| State | Reviewed conclusion |
| --- | --- |
|Capture|Ordinary cap→submitted book→fresh result→balance/restored-control witness still absent; prior bounded failures retained.|
|Specification|Loaded game+dependency support the implemented pipeline; deliberate differences and missing dynamic branches remain explicit.|
|Native validation|Exact guarded candidate:22 Baccarat tests plus four new packaged synthetic journeys and original replay verified in this scope. Whole60-process/48-TTY admission remains root-owned.|
|Engine integration|PaperRNG authority, economics and onchain work remain deferred.|
