#!/usr/bin/bash
set -eu
cd /home/r/Projects/coremine-native-mint-pda-local-validation-20261017/solana
export CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_BUILD_JOBS=8
export RUSTC=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin/rustc
export PATH=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin:/home/r/.cargo/bin:/usr/bin:/bin
unset RUSTUP_TOOLCHAIN RUSTFLAGS
TIMEFORMAT='elapsed_seconds=%R'
set +e
{ time cargo test --offline --locked -p solana --test native_lifecycle legacy_gate_stored_mint_continues_full_lifecycle_after_v2_program_load -- --nocapture > ../evidence/solana/mint-pda-local-validation/legacy.stdout 2> ../evidence/solana/mint-pda-local-validation/legacy.stderr; } 2> ../evidence/solana/mint-pda-local-validation/legacy.meta
result=$?
printf 'exit=%s\n' "$result" >> ../evidence/solana/mint-pda-local-validation/legacy.meta
exit "$result"
