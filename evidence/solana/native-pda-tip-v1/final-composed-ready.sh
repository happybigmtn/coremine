#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-native-pda-tip-20261017
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-pda-tip-20261017
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
TASK_SBF=/home/r/.cache/solana/v1.57/platform-tools/rust/bin
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8
export CARGO_TARGET_DIR="$TASK_ROOT/solana/target"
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
run_stage final-miner-build make -s -C ../perp_miner
run_stage final-node-ready node --import tsx --test tests/*.test.ts
run_stage final-loader env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test loader_acceptance -- --nocapture
run_stage final-native env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test native_lifecycle -- --nocapture
run_stage final-airdrop env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test native_airdrop -- --nocapture
run_stage final-gate env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test token_gate -- --nocapture
run_stage final-verifier env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test verifier_cost -- --nocapture
run_stage final-mining-kit env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test native_client -- --nocapture
run_stage final-airdrop-kit env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test airdrop_client -- --nocapture
