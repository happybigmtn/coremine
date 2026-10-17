#!/usr/bin/bash
set -eu
TASK_ROOT=/home/r/Projects/coremine-native-mint-pda-offline-build-20261017
TASK_LOG="$TASK_ROOT/evidence/solana/mint-pda-offline-build"
TASK_SBF=/home/r/.cache/solana/v1.57/platform-tools/rust/bin
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$TASK_ROOT/solana/target"
export CARGO_BUILD_JOBS=8
unset RUSTUP_TOOLCHAIN
cd "$TASK_ROOT/solana"
# Direct cached SBF Cargo only: no build-wrapper keypair generation or deployment.
/usr/bin/time -f 'elapsed_seconds=%e exit=%x' -o "$TASK_LOG/gate-build.meta" env RUSTC="$TASK_SBF/rustc" RUSTFLAGS=-Zremap-cwd-prefix= "$TASK_SBF/cargo" build --offline --locked --release --target sbpfv2-solana-solana --manifest-path programs/token-gate/Cargo.toml --lib > "$TASK_LOG/gate-build.stdout" 2> "$TASK_LOG/gate-build.stderr"
mkdir -p target/offline-elf
cp target/sbpfv2-solana-solana/release/coremine_token_gate.so target/offline-elf/coremine_token_gate.so
/usr/bin/time -f 'elapsed_seconds=%e exit=%x' -o "$TASK_LOG/mine-build.meta" env RUSTC="$TASK_SBF/rustc" RUSTFLAGS=-Zremap-cwd-prefix= "$TASK_SBF/cargo" build --offline --locked --release --target sbpfv2-solana-solana --manifest-path programs/solana/Cargo.toml --lib > "$TASK_LOG/mine-build.stdout" 2> "$TASK_LOG/mine-build.stderr"
cp target/sbpfv2-solana-solana/release/solana.so target/offline-elf/solana.so
# Anchor's actual IDL generator uses only its host metadata filter, --lib.
export PATH="$TASK_HOST:/home/r/.cargo/bin:/usr/bin:/bin"
export RUSTC="$TASK_HOST/rustc"
unset RUSTFLAGS
/usr/bin/time -f 'elapsed_seconds=%e exit=%x' -o "$TASK_LOG/gate-idl.meta" /home/r/.avm/bin/anchor-2.0.0-rc.2 idl build -p coremine_token_gate --out idl/token-gate.json --out-ts idl/token-gate.ts -- --lib --offline --locked > "$TASK_LOG/gate-idl.stdout" 2> "$TASK_LOG/gate-idl.stderr"
/usr/bin/time -f 'elapsed_seconds=%e exit=%x' -o "$TASK_LOG/mine-idl.meta" /home/r/.avm/bin/anchor-2.0.0-rc.2 idl build -p solana --out idl/coremine.json --out-ts idl/coremine.ts -- --lib --offline --locked > "$TASK_LOG/mine-idl.stdout" 2> "$TASK_LOG/mine-idl.stderr"
/usr/bin/time -f 'elapsed_seconds=%e exit=%x' -o "$TASK_LOG/types.meta" /usr/bin/env npm --offline run check > "$TASK_LOG/types.stdout" 2> "$TASK_LOG/types.stderr"
