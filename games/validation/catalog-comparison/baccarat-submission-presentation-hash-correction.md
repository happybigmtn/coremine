# Baccarat submission presentation hash verification

Independent documentary recheck, 2026-10-13. The frozen final presentation review remains unchanged at SHA256 `77440090cc64c24d9da76e4433c56e19b08b686523a09c1d5b293b3cae3dea47`.

The two questioned values were recomputed from current file bytes:

| File | Exact SHA256 (64 hexadecimal characters) |
| --- | --- |
| `games/baccarat/fixtures/configuration.json` | `7d86bf472b138e3043cdc67429bc636559243fc7ba4a6f06fbcaa787dedd095d` |
| `research/evidence/terminal/baccarat-submission-v2/cargo-build.log` | `99f71393b9903dca098310bb446022a4bdee195ea9996f351a787195555210a6` |

Both already match the cited values in the frozen final report. The configuration value also matches its candidate guard entry; the build-log value matches the retained `commands.json` entry. A shorter build-log transcription appeared in an intermediate draft and was corrected before the report reached its frozen hash. No change to these values is required in the frozen report.

All 17 declared hash tokens in that report were checked: every token has 64 hexadecimal characters and matches its file bytes or the retained candidate's binary/input-digest identity. All 181 guarded input files still match, as does the executable. The four process-record hashes, three Cargo-log hashes, candidate-manifest hash, listed source/configuration/test hashes and both predecessor report hashes agree.

This is a documentary verification note only. No source, fixture, process record, guard, existing review, ledger or Git state was edited, and no new runtime, browser or Cargo work was performed. The report's scoped native presentation verdict and unresolved ordinary browser cap/filter settlement boundary remain unchanged.
