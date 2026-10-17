#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-native-paid-tip-client-20261017
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-native-paid-tip-client-20261017
export PATH=/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin
cd "$TASK_ROOT"
set +e
TIMEFORMAT='elapsed_seconds=%R'
{ time .venv/bin/python -m unittest discover -s tests -p test_coremine_solana_miner.py -k paid -v > "$TASK_LOG/c-red.stdout" 2> "$TASK_LOG/c-red.stderr"; } 2> "$TASK_LOG/c-red.meta"
result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/c-red.meta"
exit "$result"
