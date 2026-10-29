#!/bin/bash
# campaign.sh PORT PROFILE TAG N FLAGS... : one fresh public launch + N rounds per call
set -u
cd "$(dirname "$0")"
PORT=$1; PROF=$2; TAG=$3; N=$4; shift 4
out=${RAW:-$HOME/.cache/edge-bj-rea/raw}/$TAG; mkdir -p $out
export TMPDIR=${TMPDIR:-$HOME/.cache/edge-bj-rea/tmp}; mkdir -p "$TMPDIR"
CDP_PORT=$PORT timeout 1500 nice -n 17 node session.mjs "$out" "$PROF" "$N" "$@" > "$out/session.log" 2>&1
rc=$?
echo "$TAG exit=$rc $(grep -c '^{"r"' "$out/session.log") rounds; $(tail -1 "$out/session.log")"
# A failed round, an unsupported profile or a timeout is the campaign's failure too (BJ-19 C5).
exit $rc
