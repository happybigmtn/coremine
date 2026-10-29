#!/usr/bin/env python3
"""Temporary, restored ticket-34 mutations through the public Economy test seam."""
import hashlib
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[4]
HERE = Path(__file__).resolve().parent
CASES = [
    ("split_ignores_payable", "src/economy/journal/split.rs",
     "payables: self.exposure.carry_payables()?,", "payables: Cents::ZERO,",
     "a_carry_holds_its_payable_back_from_x"),
    ("life_six_closes", "src/economy/journal/carries.rs",
     "CARRY_LIFE_EPOCHS - 1", "CARRY_LIFE_EPOCHS - 2",
     "a_carry_holds_its_payable_back_from_x"),
    ("redemption_loses_preadmission", "src/economy/admission/mod.rs",
     "None if carry::pre_admitted(state, book)",
     "None if false && carry::pre_admitted(state, book)",
     "a_carry_redeemed_in_its_last_epoch"),
    ("certificate_ignores_next_potential", "src/economy/quote/carry.rs",
     "let potential = charged\n            .checked_mul(self.main)?",
     "let potential = charged\n            .checked_mul(0)?",
     "a6_prices_each_round_on_its_potential_adjusted_gain"),
]
env = {**os.environ, "CARGO_TARGET_DIR": str(ROOT / "target-local"), "CARGO_BUILD_JOBS": "3"}
results = []
for name, relative, before, after, test in CASES:
    path = ROOT / relative
    original = path.read_bytes()
    text = original.decode()
    assert text.count(before) == 1, (name, "mutation anchor changed")
    try:
        path.write_text(text.replace(before, after, 1))
        with (HERE / f"mutation-{name}.log").open("w") as log:
            run = subprocess.run(
                ["cargo", "test", "--test", "lightning_blackjack_economics", test],
                cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=300)
        results.append({"mutation": name, "test": test, "exit_code": run.returncode,
                        "killed": run.returncode == 101,
                        "original_sha256": hashlib.sha256(original).hexdigest()})
    finally:
        path.write_bytes(original)
    assert path.read_bytes() == original
(HERE / "mutations.json").write_text(json.dumps(results, indent=2) + "\n")
assert all(result["killed"] for result in results), results
print(json.dumps(results, indent=2))
