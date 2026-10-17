#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-native-pda-tip-20261017
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-pda-tip-20261017
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8
export CARGO_TARGET_DIR="$TASK_ROOT/solana/target" RUSTC="$TASK_HOST/rustc"
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/home/r/.cargo/bin:/usr/bin:/bin"
cd "$TASK_ROOT/solana"
set +e
TIMEFORMAT='elapsed_seconds=%R'
{ time "$TASK_HOST/cargo" test --offline --locked -p solana --test native_lifecycle native_pda_recipient_requires_genuine_positive_tip_self_authorization -- --nocapture > "$TASK_LOG/baseline-red-funded.stdout" 2> "$TASK_LOG/baseline-red-funded.stderr"; } 2> "$TASK_LOG/baseline-red-funded.meta"
result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/baseline-red-funded.meta"
exit "$result"
