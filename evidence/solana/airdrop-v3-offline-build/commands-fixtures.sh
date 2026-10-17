#!/usr/bin/bash
set -eu
TASK_ROOT=/home/r/Projects/coremine-native-airdrop-offline-build-20261017
TASK_LOG="$TASK_ROOT/evidence/solana/airdrop-v3-offline-build"
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export PATH="$TASK_HOST:/usr/bin:/bin"
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 CARGO_TARGET_DIR="$TASK_ROOT/solana/target" RUSTC="$TASK_HOST/rustc"
unset RUSTUP_TOOLCHAIN RUSTFLAGS
cd "$TASK_ROOT/solana"
TIMEFORMAT='elapsed_seconds=%R'
set +e
{ time "$TASK_HOST/cargo" test --offline --locked -p solana --test native_airdrop --test native_lifecycle --test native_client --test token_gate --no-run > "$TASK_LOG/tests-compile-fixtures.stdout" 2> "$TASK_LOG/tests-compile-fixtures.stderr"; } 2> "$TASK_LOG/tests-compile-fixtures.meta"
result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/tests-compile-fixtures.meta"
exit "$result"
