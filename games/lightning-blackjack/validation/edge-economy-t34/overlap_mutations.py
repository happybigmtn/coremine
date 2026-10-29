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
    ("admission_ignores_round_sequencing", "src/economy/admission/mod.rs",
     "state.check_lightning_round(book.account, book.quote.terms.game)?;", "",
     "one_account_cannot_overlap_fresh_or_paid_lightning_rounds"),
    ("journal_ignores_round_sequencing", "src/economy/journal/books.rs",
     "self.check_lightning_round(e.account, e.table)?;", "",
     "replay_rejects_overlapping_main_before_it_can_create_an_overwriting_carry"),
    ("void_overwrites_newer_carry", "src/economy/journal/exposure.rs",
     "if next.carries.contains_key(&carry.account) {", "if next.carries.contains_key(&carry.account) && false {",
     "void_projection_cannot_overwrite_a_different_newer_carry"),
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
(HERE / "overlap-mutations.json").write_text(json.dumps(results, indent=2) + "\n")
print(json.dumps(results, indent=2))
assert all(result["killed_by_executed_assertion"] for result in results), results
