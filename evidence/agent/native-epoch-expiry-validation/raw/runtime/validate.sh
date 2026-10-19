#!/bin/bash
# PREPARED ONLY: Root must release each stage after both original Source CLEAR.
set -euo pipefail
TASK_REPO=/home/r/Projects/coremine-native-epoch-expiry-units-20261019
TASK_LOG=/home/r/.cache/prrp-tmp/prrp-build-fleet-20261014/coremine-native-epoch-expiry-units-20261019
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin"
export RUSTC="$TASK_HOST/rustc"
export CARGO_NET_OFFLINE=true CARGO_HOME=/home/r/.cargo CARGO_BUILD_JOBS=2
export CARGO_TARGET_DIR="$TASK_REPO/solana/target"
export RUSTUP_TOOLCHAIN=1.97.1 TMPDIR=/home/r/.cache/prrp-tmp/cm-su TSX_DISABLE_CACHE=1
test ! -e "$TASK_LOG/runtime/phase.exit"
test "$(git -C "$TASK_REPO" rev-parse HEAD)" = 800d5ca47e0733441f6c2685c51083d76f3545ff
cmp "$TASK_LOG/strict/phase.exit" <(printf 'child_or_stage_exit=0\nintegrity_exit=0\n')
cd "$TASK_REPO"
git diff --exit-code HEAD > "$TASK_LOG/runtime/before.diff"
git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/runtime/before-source.sha256"
cmp "$TASK_LOG/strict/after-source.sha256" "$TASK_LOG/runtime/before-source.sha256"
sha256sum --check "$TASK_LOG/inputs.expected.sha256" > "$TASK_LOG/runtime/inputs-before.check"
sha256sum --check "$TASK_LOG/cache.expected.sha256" > "$TASK_LOG/runtime/cache-before.check"
finish() {
 local result=$? integrity=0
 set +e
 cd "$TASK_REPO"
 git diff --exit-code HEAD > "$TASK_LOG/runtime/after.diff" || integrity=1
 git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/runtime/after-source.sha256" || integrity=1
 cmp "$TASK_LOG/runtime/before-source.sha256" "$TASK_LOG/runtime/after-source.sha256" > "$TASK_LOG/runtime/source-comparison.txt" 2>&1 || integrity=1
 sha256sum --check "$TASK_LOG/inputs.expected.sha256" > "$TASK_LOG/runtime/inputs-after.check" || integrity=1
 sha256sum --check "$TASK_LOG/cache.expected.sha256" > "$TASK_LOG/runtime/cache-after.check" || integrity=1
 printf 'child_or_stage_exit=%s\nintegrity_exit=%s\n' "$result" "$integrity" > "$TASK_LOG/runtime/phase.exit"
 trap - EXIT
 if [ "$integrity" -ne 0 ]; then exit 70; fi
 exit "$result"
}
trap finish EXIT
printf '%q ' timeout --kill-after=15 180 "$TASK_HOST/cargo" test --offline --locked --jobs 2 --manifest-path solana/programs/solana/Cargo.toml --test native_client finite_epoch_ -- --test-threads=1 --nocapture > "$TASK_LOG/runtime/command.txt"
printf '\n' >> "$TASK_LOG/runtime/command.txt"
result=0
TIMEFORMAT='elapsed_seconds=%R'
{ time timeout --kill-after=15 180 "$TASK_HOST/cargo" test --offline --locked --jobs 2 --manifest-path solana/programs/solana/Cargo.toml --test native_client finite_epoch_ -- --test-threads=1 --nocapture > "$TASK_LOG/runtime/stdout" 2> "$TASK_LOG/runtime/stderr"; } 2> "$TASK_LOG/runtime/meta" || result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/runtime/meta"
exit "$result"
