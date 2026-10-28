#!/usr/bin/env python3
"""Fails when production source mirrored by the Kani models has changed.

Each model function marked `// MIRRORS <file>::<item>` mirrors one production
item. This script hashes the whitespace-normalised source of those items and
compares with PROD-HASHES.txt. A mismatch means the model may be stale: re-read
the item, update the model and proofs if needed, then run with --update.
Usage: check-drift.py [--update]
"""
import hashlib, re, sys, pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent / "programs" / "solana" / "src"
ITEMS = [
    ("verifier.rs", "fn:begin"), ("verifier.rs", "fn:start"),
    ("verifier.rs", "fn:advance"), ("verifier.rs", "fn:advance_batch"),
    ("verifier.rs", "fn:primality_slice"), ("verifier.rs", "fn:residual"),
    ("verifier.rs", "fn:combined_step"), ("verifier.rs", "fn:check_operands"),
    ("verifier.rs", "const:PRIMALITY_ROUNDS"), ("verifier.rs", "const:ROUNDS_PER_STEP"),
    ("verifier.rs", "const:EXPONENT_BITS"), ("verifier.rs", "const:BITS_PER_STEP"),
    ("verifier.rs", "const:MAXIMUM_STEP_WORK"), ("verifier.rs", "const:STEPS"),
    ("verifier.rs", "mod:phase"),
    ("instructions/helper.rs", "fn:register_helper"), ("instructions/helper.rs", "fn:revoke_helper"),
    ("instructions/helper.rs", "fn:check_helper"), ("instructions/helper.rs", "fn:require_helper"),
    ("instructions/helper.rs", "const:MAXIMUM_HELPER_SECONDS"),
    ("instructions/helper.rs", "struct:RegisterHelperAccountConstraints"),
    ("instructions/helper.rs", "struct:RevokeHelperAccountConstraints"),
    ("instructions/native.rs", "fn:advance_native_proof_with"),
    ("instructions/native.rs", "fn:begin_native_proof"),
    ("instructions/native.rs", "fn:admit_native_proof"),
    ("instructions/native.rs", "struct:BeginNativeProofAccountConstraints"),
    ("instructions/native.rs", "struct:AdmitNativeProofAccountConstraints"),
    ("instructions/admission.rs", "fn:admit"),
    ("instructions/admission.rs", "enum:Authority"),
    ("state/native.rs", "struct:NativeHelper"),
    ("emission.rs", "fn:era_budget"), ("emission.rs", "fn:budget"),
    ("emission.rs", "fn:lifetime"), ("emission.rs", "fn:mined_ceiling"),
    ("emission.rs", "const:LAST_ERA"),
]

def extract(text, kind, name):
    if kind == "const":
        m = re.search(r"^pub const %s\b[^;]*;" % re.escape(name), text, re.M | re.S)
        return m.group(0) if m else None
    pat = {"fn": r"^[ \t]*(?:#\[[^\n]*\]\s*)*(?:pub(?:\([a-z]+\))? )?fn %s\b",
           "struct": r"^(?:#\[[^\n]*\]\s*)*pub struct %s\b",
           "enum": r"^(?:#\[[^\n]*\]\s*)*pub\(crate\) enum %s\b",
           "mod": r"^pub mod %s\b"}[kind] % re.escape(name)
    m = re.search(pat, text, re.M)
    if not m:
        return None
    i = text.index("{", m.end())
    depth = 0
    for j in range(i, len(text)):
        depth += (text[j] == "{") - (text[j] == "}")
        if depth == 0:
            return text[m.start(): j + 1]
    return None

def current():
    out = {}
    for f, item in ITEMS:
        kind, name = item.split(":")
        src = extract((ROOT / f).read_text(), kind, name)
        out[f"{f}::{item}"] = None if src is None else hashlib.sha256(
            re.sub(r"\s+", " ", re.sub(r"//[^\n]*", "", src)).strip().encode()).hexdigest()
    return out

if __name__ == "__main__":
    here = pathlib.Path(__file__).resolve().parent / "PROD-HASHES.txt"
    now = current()
    if "--update" in sys.argv:
        here.write_text("".join(f"{h or 'MISSING'}  {k}\n" for k, h in sorted(now.items())))
        print(f"wrote {here.name}: {len(now)} items"); sys.exit(0)
    want = dict((l.split("  ", 1)[1].strip(), l.split("  ", 1)[0]) for l in here.read_text().splitlines())
    bad = [k for k in now if want.get(k) != (now[k] or "MISSING")]
    for k in bad: print("DRIFT:", k)
    print("model is in sync with production" if not bad else f"{len(bad)} item(s) changed: re-check the model")
    sys.exit(1 if bad else 0)
