#!/usr/bin/bash
set -eu
TASK_ROOT=/home/r/Projects/coremine-native-tip-route-20261017
TASK_LOG="$TASK_ROOT/evidence/solana/native-tip-route"
TASK_SBF=/home/r/.cache/solana/v1.57/platform-tools/rust/bin
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$TASK_ROOT/solana/target"
export CARGO_BUILD_JOBS=8
unset RUSTUP_TOOLCHAIN
cd "$TASK_ROOT/solana"
TIMEFORMAT='elapsed_seconds=%R'
run_stage() {
  local stage=$1
  shift
  set +e
  { time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta"
  local result=$?
  set -e
  printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta"
  return "$result"
}
run_stage lock-consent-graph-typed-final env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" generate-lockfile --offline
# Direct cached SBF Cargo only: no build-wrapper keypair generation or deployment.
run_stage gate-build-resolved-imports-consent-graph-typed-final env RUSTC="$TASK_SBF/rustc" RUSTFLAGS=-Zremap-cwd-prefix= "$TASK_SBF/cargo" build --offline --locked --release --target sbpfv2-solana-solana --manifest-path programs/token-gate/Cargo.toml --lib
mkdir -p target/offline-elf
cp target/sbpfv2-solana-solana/release/coremine_token_gate.so target/offline-elf/coremine_token_gate.so
run_stage mine-build-imports-consent-graph-typed-final env RUSTC="$TASK_SBF/rustc" RUSTFLAGS=-Zremap-cwd-prefix= "$TASK_SBF/cargo" build --offline --locked --release --target sbpfv2-solana-solana --manifest-path programs/solana/Cargo.toml --lib
cp target/sbpfv2-solana-solana/release/solana.so target/offline-elf/solana.so
# Anchor's actual IDL generator uses only its host metadata filter, --lib.
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/home/r/.cargo/bin:/usr/bin:/bin"
export RUSTC="$TASK_HOST/rustc"
unset RUSTFLAGS
run_stage gate-idl-imports-consent-graph-typed-final /home/r/.avm/bin/anchor-2.0.0-rc.2 idl build -p coremine_token_gate --out idl/token-gate.json --out-ts idl/token-gate.ts -- --lib --offline --locked
run_stage mine-idl-imports-consent-graph-typed-final /home/r/.avm/bin/anchor-2.0.0-rc.2 idl build -p solana --out idl/coremine.json --out-ts idl/coremine.ts -- --lib --offline --locked
run_stage types-imports-consent-graph-typed-final /usr/bin/env npm --offline run check

TASK_OBJCOPY=/home/r/.cache/solana/v1.57/platform-tools/llvm/bin/llvm-objcopy
run_stage strip-gate-imports-consent-graph-typed-final "$TASK_OBJCOPY" --strip-all target/offline-elf/coremine_token_gate.so target/deploy/coremine_token_gate.so
run_stage strip-mine-imports-consent-graph-typed-final "$TASK_OBJCOPY" --strip-all target/offline-elf/solana.so target/deploy/solana.so
run_stage native-final "$TASK_HOST/cargo" test --offline --locked -p solana --test native_lifecycle -- --nocapture

run_stage client-typed-final node --import tsx --test tests/tip-v1.test.ts

run_stage regression-final "$TASK_HOST/cargo" test --offline --locked -p solana --test loader_acceptance --test native_client --test token_gate --test native_airdrop --test verifier_cost -- --nocapture
run_stage node-final node --import tsx --test tests/*.test.ts
