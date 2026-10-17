#!/usr/bin/bash
set -eu
TASK_/home/r/Projects/coremine-native-mint-pda-local-validation-20261017=ROOT
TASK_LOG="$TASK_ROOT/evidence/solana/mint-pda-local-validation"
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
mkdir -p target/deploy target/raw-fixtures
# Derive copies of sealed actual compiler outputs through cached standard objcopy.
run_stage strip-gate "$TASK_OBJCOPY" --strip-all /home/r/Projects/coremine-native-mint-pda-offline-build-20261017/solana/target/offline-elf/coremine_token_gate.so target/deploy/coremine_token_gate.so
run_stage strip-mine "$TASK_OBJCOPY" --strip-all /home/r/Projects/coremine-native-mint-pda-offline-build-20261017/solana/target/offline-elf/solana.so target/deploy/solana.so
run_stage fixture-faulty env RUSTC="$TASK_SBF/rustc" RUSTFLAGS=-Zremap-cwd-prefix= "$TASK_SBF/cargo" build --offline --locked --release --target sbpfv2-solana-solana --manifest-path test-programs/faulty-mine/Cargo.toml --lib
cp target/sbpfv2-solana-solana/release/coremine_faulty_mine.so target/raw-fixtures/coremine_faulty_mine.so
run_stage strip-faulty "$TASK_OBJCOPY" --strip-all target/raw-fixtures/coremine_faulty_mine.so target/deploy/coremine_faulty_mine.so
run_stage fixture-proxy env RUSTC="$TASK_SBF/rustc" RUSTFLAGS=-Zremap-cwd-prefix= "$TASK_SBF/cargo" build --offline --locked --release --target sbpfv2-solana-solana --manifest-path test-programs/advance-proxy/Cargo.toml --lib
cp target/sbpfv2-solana-solana/release/coremine_advance_proxy.so target/raw-fixtures/coremine_advance_proxy.so
run_stage strip-proxy "$TASK_OBJCOPY" --strip-all target/raw-fixtures/coremine_advance_proxy.so target/deploy/coremine_advance_proxy.so
export PATH="$TASK_HOST:/home/r/.cargo/bin:/usr/bin:/bin"
export RUSTC="$TASK_HOST/rustc"
unset RUSTFLAGS
run_stage local-suite "$TASK_HOST/cargo" test --offline --locked --manifest-path Cargo.toml -p solana --test loader_acceptance --test native_lifecycle --test token_gate --test verifier_cost -- --nocapture
