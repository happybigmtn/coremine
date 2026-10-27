# Provenance

Copied verbatim, read-only, from `happybigmtn/bendgames` branch `coremine-economy`,
commit `35d6a5c` ("Add the vesting and emission differential receipt"; model spec
commit `68a9c3c`; reward-split branch `coremine-rewards` at `b18e8ae` is not used
here). Receipt: `economy/receipts/receipt-vesting-2026-10-27.json`
(schema vestdiff-receipt/1, 77 cases: 68 emission + 9 team allocation; recorded
counts agree 71, expected-fail 6, disagree 0).

* `emission_cases.jsonl` / `bend-emission.jsonl`: the 68 emission inputs and Bend's outputs.
* `team_cases.jsonl` / `bend-team.jsonl`: the 9 team-allocation inputs and Bend's outputs.
* `INTERFACE.md`: Bend's vesting interface (rule, refusal order).
* `receipt-vesting-2026-10-27.json`: the receipt, including the r3 binary's recorded
  `r3_team` value per team case (the "before" column).

Do not edit these files. `SHA256SUMS` pins them.
