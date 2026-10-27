#!/bin/bash
# Runs every harness on its own with a wall-clock timeout, niced, logging per harness.
# Usage: run-kani.sh [timeout_seconds] [parallel_jobs] [harness ...]
# Needs Kani on PATH (cargo install --locked kani-verifier && cargo kani setup).
set -u
cd "$(dirname "$0")"
TIMEOUT="${1:-900}"; JOBS="${2:-2}"; shift 2 2>/dev/null || true
LOGS="${KANI_LOGS:-logs}"; mkdir -p "$LOGS"
if [ "$#" -gt 0 ]; then HARNESSES="$*"; else
  HARNESSES=$( { grep -h -A4 '#\[kani::proof\]' src/proofs_*.rs | grep -oE 'fn [a-z0-9_]+' | sed 's/fn //';
                 grep -hoE '^(naive|sqmul|shamir|universal)_harness!\([a-z0-9_]+' src/proofs_*.rs | sed 's/.*(//'; } | sort -u); fi
run_one() {
  h="$1"; start=$(date +%s)
  timeout "$TIMEOUT" nice -n 19 cargo kani --harness "$h" > "$LOGS/$h.log" 2>&1; rc=$?
  secs=$(( $(date +%s) - start ))
  if [ $rc -eq 124 ]; then r=TIMEOUT; elif grep -q "VERIFICATION:- SUCCESSFUL" "$LOGS/$h.log"; then r=PASS; else r=FAIL; fi
  echo "$r $h ${secs}s" | tee -a "$LOGS/summary.txt"
}
export -f run_one; export TIMEOUT LOGS
echo "$HARNESSES" | tr ' ' '\n' | xargs -P "$JOBS" -I{} bash -c 'run_one {}'
