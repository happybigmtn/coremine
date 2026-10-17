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
set +e
TIMEFORMAT='elapsed_seconds=%R'
{ time env RUSTC="$TASK_SBF/rustc" RUSTFLAGS=-Zremap-cwd-prefix= "$TASK_SBF/cargo" build --offline --locked --release --target sbpfv2-solana-solana --manifest-path programs/solana/Cargo.toml --lib > "$TASK_LOG/mine-build-imports.stdout" 2> "$TASK_LOG/mine-build-imports.stderr"; } 2> "$TASK_LOG/mine-build-imports.meta"
result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/mine-build-imports.meta"
exit "$result"
