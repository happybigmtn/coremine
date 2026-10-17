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
run_stage proxy-build-controls env CARGO_TARGET_DIR="$TASK_ROOT/solana/target/proxy-consent" RUSTC="$TASK_SBF/rustc" RUSTFLAGS=-Zremap-cwd-prefix= "$TASK_SBF/cargo" build --offline --locked --release --target sbpfv2-solana-solana --manifest-path test-programs/advance-proxy/Cargo.toml --lib
run_stage proxy-strip-controls /home/r/.cache/solana/v1.57/platform-tools/llvm/bin/llvm-objcopy --strip-all target/proxy-consent/sbpfv2-solana-solana/release/coremine_advance_proxy.so target/deploy/coremine_advance_proxy.so
run_stage mine-strip-controls /home/r/.cache/solana/v1.57/platform-tools/llvm/bin/llvm-objcopy --strip-all target/sbpfv2-solana-solana/release/solana.so target/deploy/solana.so
run_stage idl-controls env RUSTC="$TASK_HOST/rustc" /home/r/.avm/bin/anchor-2.0.0-rc.2 idl build -p solana --out idl/coremine.json --out-ts idl/coremine.ts -- --lib --offline --locked
run_stage authorization-controls env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test native_lifecycle native_pda_tip_handoff_authorizes_exact_recipient_and_preserves_atomic_routes -- --nocapture
