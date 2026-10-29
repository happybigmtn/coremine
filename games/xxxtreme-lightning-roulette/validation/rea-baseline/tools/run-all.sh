#!/bin/bash
# run-all.sh -- recompute features, rounds, cadence bands and distributions from the raw captures (idle IO, nice 17).
# The frozen outputs (derived/rounds.jsonl, cadence-bands.json, derived/distributions.json) are replaced only
# after every check passes: analysis dependencies, all ten sessions, every analysis step, a non-empty round set
# per session, the frozen round count (ALLOW_ROUND_CHANGE=1 to accept a different count) and check_cadence.py
# on the new bands. Otherwise it exits non-zero and leaves them untouched. tools/test/run-all.test.sh checks this.
set -euo pipefail
cd "$(dirname "$0")/.."
P=${PYTHON:-/home/r/.cache/edge-tmp/cm36/venv/bin/python}
SESS="desktop-normal-c1 desktop-normal-c3 desktop-normalb-c1 desktop-fast-c1 desktop-fast-c2 portrait-normal-c1 portrait-normal-c2 portrait-fast-c1 portrait-fastb-c1 landscape-normal-c1"
die() { echo "run-all: $* (frozen outputs untouched)" >&2; exit 1; }
dev_of() { case $1 in portrait*) echo portrait;; landscape*) echo landscape;; *) echo desktop;; esac; }

"$P" -c 'import numpy, scipy, cv2' 2>/dev/null || die "analysis dependencies (tools/requirements.txt) missing for $P"
for s in $SESS; do [ -f "raw/$s/session.json" ] || die "missing capture raw/$s/session.json"; done
for s in $SESS; do
  [ -f "raw/$s/features.npz" ] || ionice -c3 nice -n 17 "$P" tools/features.py "raw/$s" "$(dev_of "$s")" || die "features.py failed for $s"
  [ -f "raw/$s/features.npz" ] || die "features.py wrote no raw/$s/features.npz"
done

tmp=$(mktemp -d derived/.run-all.XXXXXX); trap 'rm -rf "$tmp"' EXIT
: > "$tmp/rounds.jsonl"
for s in $SESS; do
  ionice -c3 nice -n 17 "$P" tools/analyse.py "$(dev_of "$s")" "raw/$s" > "$tmp/$s.jsonl" || die "analyse.py failed for $s"
  [ -s "$tmp/$s.jsonl" ] || die "analyse.py found no rounds in $s"
  cat "$tmp/$s.jsonl" >> "$tmp/rounds.jsonl"
done
old=$(wc -l < derived/rounds.jsonl); new=$(wc -l < "$tmp/rounds.jsonl")
[ "$old" = "$new" ] || [ "${ALLOW_ROUND_CHANGE:-0}" = 1 ] || die "round count $new differs from the frozen $old"
"$P" tools/aggregate.py "$tmp/rounds.jsonl" "$tmp/cadence-bands.json" "$tmp/distributions.json" || die "aggregate.py failed"
"$P" tools/check_cadence.py "$tmp/cadence-bands.json" || die "check_cadence.py failed on the new bands"
mv "$tmp/rounds.jsonl" derived/rounds.jsonl
mv "$tmp/cadence-bands.json" cadence-bands.json
mv "$tmp/distributions.json" derived/distributions.json
echo "run-all: $new rounds from $(echo $SESS | wc -w) sessions; outputs replaced"
