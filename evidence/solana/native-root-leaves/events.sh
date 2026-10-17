#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-native-root-leaves-20261017
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-native-root-leaves-20261017
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
TASK_SBF=/home/r/.cache/solana/v1.57/platform-tools/rust/bin
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin"
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 CARGO_TARGET_DIR="$TASK_ROOT/solana/target"
cd "$TASK_ROOT/solana"
run_stage(){ local stage=$1;shift;set +e;TIMEFORMAT='elapsed_seconds=%R';{ time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta";local result=$?;set -e;printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta";return "$result";}
run_stage corrected-strict node_modules/.bin/tsc --noEmit
run_stage root-handler-events-and-routes env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test native_roots native_root_ -- --nocapture
run_stage root-node-events node --import tsx --test tests/root-v1.test.ts
