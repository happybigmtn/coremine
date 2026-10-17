#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-native-airdrop-client-20261017
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-airdrop-client-20261017
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8
export CARGO_TARGET_DIR="$TASK_ROOT/solana/target" RUSTC="$TASK_HOST/rustc"
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/home/r/.cargo/bin:/usr/bin:/bin"
cd "$TASK_ROOT/solana"
run_stage() {
 local stage=$1
 shift
 set +e
 TIMEFORMAT='elapsed_seconds=%R'
 { time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta"
 local result=$?
 set -e
 printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta"
 return "$result"
}
run_stage types-final-ready node node_modules/typescript/bin/tsc --noEmit
run_stage miner-build make -s -C ../perp_miner
run_stage node-final-ready node --import tsx --test tests/*.test.ts
run_stage svm-final-ready "$TASK_HOST/cargo" test --offline --locked -p solana --test airdrop_client --test native_client --test native_airdrop --test token_gate --test loader_acceptance -- --nocapture
