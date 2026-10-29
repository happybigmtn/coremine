#!/usr/bin/env python3
"""Restore each source mutation; require an executed behavioral assertion to kill it."""
import hashlib
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[4]
HERE = Path(__file__).resolve().parent
CASES = [
    ("successor_not_certified", "src/economy/admission/carry.rs",
     "for multiplier in model.multipliers() {", "for multiplier in model.multipliers().filter(|m| m.0 == 1) {",
     "fee_round_certifies_every_reachable_successor_before_selling_the_chain"),
    ("successor_not_reserved", "src/economy/journal/exposure.rs",
     "carry.exposure.max(chain)", "carry.exposure.max(Cents::ZERO)",
     "many_identities_cannot_grow_reserved_exposure_through_paid_successors_after_shrink"),
    ("journal_allows_duplicate_round", "src/economy/journal/exposure.rs",
     "self.check_draw(book.table, &book.draw)?;", "// deliberately omit draw identity validation",
     "duplicate_draw_cannot_consume_a_fresh_fee_or_a_paid_carry"),
]
env = {**os.environ, "CARGO_TARGET_DIR": str(ROOT / "target-local"), "CARGO_BUILD_JOBS": "3"}
results = []
for name, relative, before, after, test in CASES:
    path = ROOT / relative
    original = path.read_bytes()
    source = original.decode()
    assert source.count(before) == 1, (name, "mutation anchor changed")
    try:
        path.write_text(source.replace(before, after, 1))
        log_path = HERE / f"mutation-{name}.log"
        with log_path.open("w") as log:
            run = subprocess.run(["cargo", "test", "--test", "lightning_blackjack_economics", test],
                                 cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=300)
        output = log_path.read_text()
        killed = run.returncode == 101 and "test result: FAILED" in output and f"carry::{test} ... FAILED" in output and "error[E" not in output
        results.append({"mutation": name, "test": test, "exit_code": run.returncode,
                        "killed_by_executed_assertion": killed,
                        "original_sha256": hashlib.sha256(original).hexdigest()})
    finally:
        path.write_bytes(original)
    assert path.read_bytes() == original
(HERE / "chain-mutations.json").write_text(json.dumps(results, indent=2) + "\n")
print(json.dumps(results, indent=2))
assert all(result["killed_by_executed_assertion"] for result in results), results
