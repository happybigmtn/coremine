#!/usr/bin/bash
set -eu
cd /home/r/Projects/coremine-native-tip-route-20261017/solana
export PATH=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin:/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 CARGO_TARGET_DIR="$PWD/target" RUSTC=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin/rustc
unset RUSTUP_TOOLCHAIN RUSTFLAGS
TIMEFORMAT='elapsed_seconds=%R'
set +e
{ time cargo test --offline --locked -p solana --test native_lifecycle native_recipient_authorized_tip_and_route -- --nocapture > ../evidence/solana/native-tip-route/red.stdout 2> ../evidence/solana/native-tip-route/red.stderr; } 2> ../evidence/solana/native-tip-route/red.meta
result=$?
printf 'exit=%s\n' "$result" >> ../evidence/solana/native-tip-route/red.meta
exit "$result"
