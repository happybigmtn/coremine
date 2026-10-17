#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-native-pda-tip-20261017
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-pda-tip-20261017
export PATH=/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin
cd "$TASK_ROOT/solana"
run_stage(){ local stage=$1;shift;set +e;TIMEFORMAT='elapsed_seconds=%R';{ time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta";local result=$?;set -e;printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta";return "$result";}
run_stage client-strict node_modules/.bin/tsc --noEmit
run_stage client-packet node --import tsx --test tests/pda-tip-v1.test.ts
