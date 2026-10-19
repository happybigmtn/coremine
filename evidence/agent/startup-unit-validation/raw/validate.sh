#!/bin/bash
# PREPARED ONLY. Root must release OLD; remaining needs actual meaningful-RED verification first.
set -euo pipefail
TASK_MODE=${1:?Use old or remaining}
case "$TASK_MODE" in old|remaining) ;; *) exit 64;; esac
TASK_UNIT=/home/r/Projects/coremine-startup-units-20261019
TASK_OLD=/home/r/Projects/coremine-startup-source-20261019
TASK_LOG=/home/r/.cache/prrp-tmp/prrp-build-fleet-20261014/coremine-startup-units-20261019
TASK_PY=/home/r/Projects/coremine/.venv/bin/python
TASK_NODE=/home/r/.local/share/mise/installs/node/26.8.2/bin/node
TASK_DEPS=/home/r/Projects/coremine-native-client-20261016/solana/node_modules
export PATH=/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin
export PYTHONDONTWRITEBYTECODE=1
export TMPDIR=/home/r/.cache/prrp-tmp/cm-su
export TSX_DISABLE_CACHE=1
cd "$TASK_LOG"
test ! -e "$TASK_LOG/$TASK_MODE-phase.exit"
test "$(git -C "$TASK_UNIT" rev-parse HEAD)" = 52cf344a76536518d3245869ccba57e2f6a7d880
test "$(git -C "$TASK_OLD" rev-parse HEAD)" = 4360c1f4985f3247941ec8b47066788b4171f96a
test "$(readlink -f "$TASK_UNIT/solana/node_modules")" = "$TASK_DEPS"
cmp "$TASK_UNIT/solana/package-lock.json" "$TASK_DEPS/../package-lock.json"
sha256sum --check "$TASK_LOG/dependencies.expected.sha256" > "$TASK_LOG/$TASK_MODE-dependencies-before.check"
for TASK_ITEM in unit old; do
 if [ "$TASK_ITEM" = unit ]; then TASK_REPO="$TASK_UNIT"; else TASK_REPO="$TASK_OLD"; fi
 git -C "$TASK_REPO" diff --exit-code HEAD > "$TASK_LOG/$TASK_MODE-$TASK_ITEM-before.diff"
 (cd "$TASK_REPO"; git ls-files -z | xargs -0 sha256sum) > "$TASK_LOG/$TASK_MODE-$TASK_ITEM-before.sha256"
 cmp "$TASK_LOG/$TASK_ITEM-prepared.sha256" "$TASK_LOG/$TASK_MODE-$TASK_ITEM-before.sha256"
done
finish() {
 local result=$? integrity=0
 set +e
 for TASK_ITEM in unit old; do
  if [ "$TASK_ITEM" = unit ]; then TASK_REPO="$TASK_UNIT"; else TASK_REPO="$TASK_OLD"; fi
  git -C "$TASK_REPO" diff --exit-code HEAD > "$TASK_LOG/$TASK_MODE-$TASK_ITEM-after.diff" || integrity=1
  (cd "$TASK_REPO"; git ls-files -z | xargs -0 sha256sum) > "$TASK_LOG/$TASK_MODE-$TASK_ITEM-after.sha256" || integrity=1
  cmp "$TASK_LOG/$TASK_MODE-$TASK_ITEM-before.sha256" "$TASK_LOG/$TASK_MODE-$TASK_ITEM-after.sha256" > "$TASK_LOG/$TASK_MODE-$TASK_ITEM-comparison.txt" 2>&1 || integrity=1
 done
 sha256sum --check "$TASK_LOG/dependencies.expected.sha256" > "$TASK_LOG/$TASK_MODE-dependencies-after.check" || integrity=1
 printf 'child_or_stage_exit=%s\nintegrity_exit=%s\n' "$result" "$integrity" > "$TASK_LOG/$TASK_MODE-phase.exit"
 trap - EXIT
 if [ "$integrity" -ne 0 ]; then exit 70; fi
 exit "$result"
}
trap finish EXIT
run_stage() {
 local stage=$1; shift
 printf '%q ' "$@" > "$TASK_LOG/$stage.command"; printf '\n' >> "$TASK_LOG/$stage.command"
 local result=0
 TIMEFORMAT='elapsed_seconds=%R'
 { time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta" || result=$?
 printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta"
 return "$result"
}
if [ "$TASK_MODE" = old ]; then
 # Deliberately return the OLD child's exact status. No automatic GREEN follows.
 run_stage old-b79-red timeout 20 env PYTHONPATH="$TASK_OLD" "$TASK_PY" -B -m unittest discover -s "$TASK_UNIT/tests" -p test_coremine_configuration_units.py -v
 exit 0
fi
# Separate invocation ONLY after Root checks actual expected OLD failures and releases remaining.
run_stage corrected-85-green timeout 20 env PYTHONPATH="$TASK_UNIT" "$TASK_PY" -B -m unittest discover -s "$TASK_UNIT/tests" -p test_coremine_configuration_units.py -v
run_stage configured-strict-ts timeout 60 "$TASK_NODE" "$TASK_DEPS/typescript/bin/tsc" --noEmit -p "$TASK_UNIT/solana/tsconfig.json"
cd "$TASK_UNIT/solana"
run_stage startup-node-only timeout 30 "$TASK_NODE" --import tsx --test tests/startup.test.ts
