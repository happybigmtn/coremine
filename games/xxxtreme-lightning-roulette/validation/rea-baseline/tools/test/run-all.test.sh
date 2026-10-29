#!/bin/bash
# bash tools/test/run-all.test.sh  -- a failed reproduction never touches the frozen outputs.
# Runs run-all.sh in a scratch copy (XLR_TEST_TMP, default ~/.cache/edge-xlr/test) with a stub interpreter.
set -u
src=$(cd "$(dirname "$0")/../.." && pwd); here=$src/tools/test
base=${XLR_TEST_TMP:-$HOME/.cache/edge-xlr/test}; mkdir -p "$base"
fails=0
FROZEN="derived/rounds.jsonl cadence-bands.json derived/distributions.json"
SESS="desktop-normal-c1 desktop-normal-c3 desktop-normalb-c1 desktop-fast-c1 desktop-fast-c2 portrait-normal-c1 portrait-normal-c2 portrait-fast-c1 portrait-fastb-c1 landscape-normal-c1"
scenario() {  # NAME SETUP_FN [ENV...]
  local name=$1 setup=$2; shift 2
  local w; w=$(mktemp -d "$base/run-all.XXXXXX")
  cp -r "$src/tools" "$src/derived" "$src/cadence-bands.json" "$w/"
  rm -f "$w/raw"; mkdir "$w/raw"; $setup "$w"
  local before; before=$(cd "$w" && sha256sum $FROZEN)
  (cd "$w" && env PYTHON="$here/fake-python.sh" "$@" bash tools/run-all.sh >/dev/null 2>&1); local rc=$?
  local after; after=$(cd "$w" && sha256sum $FROZEN 2>/dev/null)
  local left; left=$(find "$w/derived" -name '.run-all.*' | wc -l)
  if [ $rc -ne 0 ] && [ "$before" = "$after" ] && [ "$left" = 0 ]; then echo "ok   $name"
  else echo "FAIL $name (exit $rc, outputs $([ "$before" = "$after" ] && echo kept || echo CHANGED), temp dirs left $left)"; fails=$((fails+1)); fi
  rm -rf "$w"
}
no_raw() { :; }
all_raw() { for s in $SESS; do mkdir -p "$1/raw/$s"; echo '{}' > "$1/raw/$s/session.json"; done; }
scenario 'missing captures leave outputs untouched' no_raw
scenario 'an analyser failure leaves outputs untouched' all_raw FAIL_SESSION=portrait-fast-c1
scenario 'a failed cadence check leaves outputs untouched' all_raw
# and when everything passes, the outputs are replaced (10 stub rounds, so the count gate is waived)
w=$(mktemp -d "$base/run-all.XXXXXX"); cp -r "$src/tools" "$src/derived" "$src/cadence-bands.json" "$w/"; rm -f "$w/raw"; mkdir "$w/raw"; all_raw "$w"
(cd "$w" && env PYTHON="$here/fake-python.sh" GOOD_BANDS=1 ALLOW_ROUND_CHANGE=1 bash tools/run-all.sh >/dev/null 2>&1); rc=$?
if [ $rc -eq 0 ] && [ "$(wc -l < "$w/derived/rounds.jsonl")" = 10 ] && [ "$(cat "$w/derived/distributions.json")" = '{}' ]; then echo "ok   a passing run replaces the outputs"
else echo "FAIL a passing run replaces the outputs (exit $rc)"; fails=$((fails+1)); fi
rm -rf "$w"
echo "$fails failures"; exit $((fails > 0))
