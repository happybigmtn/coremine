#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-native-airdrop-client-finality-20261017
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-airdrop-client-finality-20261017
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8
export CARGO_TARGET_DIR="$TASK_ROOT/solana/target" RUSTC="$TASK_HOST/rustc"
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/home/r/.cargo/bin:/usr/bin:/bin"
cd "$TASK_ROOT/solana"
set +e
TIMEFORMAT='elapsed_seconds=%R'
{ time "$TASK_HOST/cargo" test --offline --locked -p solana --test airdrop_client -- --nocapture > "$TASK_LOG/red.stdout" 2> "$TASK_LOG/red.stderr"; } 2> "$TASK_LOG/red.meta"
result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/red.meta"
exit "$result"
