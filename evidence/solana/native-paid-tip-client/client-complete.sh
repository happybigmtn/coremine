#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-native-paid-tip-client-20261017
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-native-paid-tip-client-20261017
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin"
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 CARGO_TARGET_DIR="$TASK_ROOT/solana/target"
cd "$TASK_ROOT/solana"
run_stage(){ local stage=$1;shift;set +e;TIMEFORMAT='elapsed_seconds=%R';{ time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta";local result=$?;set -e;printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta";return "$result";}
run_stage complete-client-strict node_modules/.bin/tsc --noEmit
run_stage complete-client-node node --import tsx --test tests/*.test.ts
run_stage complete-native-client env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test native_client -- --nocapture
run_stage complete-airdrop-client env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test airdrop_client -- --nocapture
