#!/usr/bin/bash
set -eu
cd /home/r/Projects/coremine-native-mint-pda-kit-recovery-20261017/solana
export CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_BUILD_JOBS=8
export PATH=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin:/home/r/.local/share/mise/installs/node/26.8.2/bin:/home/r/.cargo/bin:/usr/bin:/bin
export RUSTC=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin/rustc
unset RUSTUP_TOOLCHAIN RUSTFLAGS
TIMEFORMAT='elapsed_seconds=%R'
set +e
{ time cargo test --offline --locked -p solana --test native_client -- --nocapture > ../evidence/solana/mint-pda-kit-recovery/tests.stdout 2> ../evidence/solana/mint-pda-kit-recovery/tests.stderr; } 2> ../evidence/solana/mint-pda-kit-recovery/tests.meta
result=$?
printf 'exit=%s\n' "$result" >> ../evidence/solana/mint-pda-kit-recovery/tests.meta
exit "$result"
