# CR-01: merged-S5 acceptance evidence

The current campaign is [merged-s5/index.json](merged-s5/index.json), qualified on
`g/craps/01-codex` from source `55c140574` (test commits `6f41350d1`, `c40098a23`).
It drives the real binary through the MCP stdio proxy and the browser WebSocket transport.

[Coverage](merged-s5/coverage.json) records all 28 base targets placed and decided over
nine rolls, with 17 book settlements. Every receipt and settlement is compared with an
independent terminal `DemoTable`/`Seat` economy on the same seed, layout and economic clock.
Each command checks raw events, their fold and the served snapshot. The same 12-roll journey
on two MCP servers and a browser transport produces equal canonical journals; every transcript
replays to the exact snapshot and exported economy journal.

Package verification passed: 352 tests, zero failures, one existing ignored Blackjack restart
test; all-target Clippy with warnings denied, package formatting and the economic guard passed.
The global formatting check records an unchanged root-test formatting failure.

The index includes commands, check results, executable/source identity, retained failed test
iterations, a red/green repeated-face disclosure canary, three rejected production mutations,
review findings and remaining limitations. Original transcripts and economy journals are
retained beside it. The ticket records acceptance; the Claude builder owns review and merge.

Earlier unmerged-S5 prerequisite attempts remain as historical logs in this directory:
`prerequisite-test.log`, `prerequisite-recheck.log`, `mcp-control-test.log` and `fmt-check.log`.
They used baseline `dd6a6611`/`f79fd243` and the then-unmerged S5 at `55fd361d`.
Their original results and tool versions are preserved. The published standby commits are
ancestors of this branch through `55c140574`.
