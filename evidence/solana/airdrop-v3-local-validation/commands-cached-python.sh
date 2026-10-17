#!/usr/bin/bash
set -eu
TASK_ROOT=/home/r/Projects/coremine-native-airdrop-local-validation-20261017
TASK_LOG="$TASK_ROOT/evidence/solana/airdrop-v3-local-validation"
TASK_SBF=/home/r/.cache/solana/v1.57/platform-tools/rust/bin
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
TASK_OBJCOPY=/home/r/.cache/solana/v1.57/platform-tools/llvm/bin/llvm-objcopy
export CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$TASK_ROOT/solana/target"
export CARGO_BUILD_JOBS=8
unset RUSTUP_TOOLCHAIN
cd "$TASK_ROOT/solana"
TIMEFORMAT='elapsed_seconds=%R'
run_stage() {
 local stage=$1; shift
 set +e
 { time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta"
 local result=$?; set -e
 printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta"
 return "$result"
}
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/home/r/.cargo/bin:/usr/bin:/bin"
export RUSTC="$TASK_HOST/rustc"
unset RUSTFLAGS
run_stage regressions-cached-python "$TASK_HOST/cargo" test --offline --locked -p solana --test native_lifecycle --test token_gate --test verifier_cost -- --nocapture
