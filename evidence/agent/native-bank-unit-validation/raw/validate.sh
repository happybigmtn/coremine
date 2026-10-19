#!/bin/bash
set -euo pipefail
TASK_REPO=/home/r/Projects/coremine-native-bank-units-20261019
TASK_LOG=/home/r/.cache/prrp-tmp/prrp-build-fleet-20261014/coremine-native-bank-units-20261019
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export PATH="$TASK_HOST:/usr/bin:/bin"
export RUSTC="$TASK_HOST/rustc"
export CARGO_NET_OFFLINE=true CARGO_HOME=/home/r/.cargo CARGO_BUILD_JOBS=2
export CARGO_TARGET_DIR="$TASK_REPO/solana/target"
export RUSTUP_TOOLCHAIN=1.97.1 TMPDIR=/home/r/.cache/prrp-tmp/cm-su
test ! -e "$TASK_LOG/phase.exit"
test "$(git -C "$TASK_REPO" rev-parse HEAD)" = fa309611d364242c5669595b5f3784c3248e3413
cd "$TASK_REPO"
git diff --exit-code HEAD > "$TASK_LOG/before.diff"
git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/before-source.sha256"
sha256sum --check "$TASK_LOG/inputs.expected.sha256" > "$TASK_LOG/inputs-before.check"
finish() {
 local result=$? integrity=0
 set +e
 cd "$TASK_REPO"
 git diff --exit-code HEAD > "$TASK_LOG/after.diff" || integrity=1
 git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/after-source.sha256" || integrity=1
 cmp "$TASK_LOG/before-source.sha256" "$TASK_LOG/after-source.sha256" > "$TASK_LOG/source-comparison.txt" 2>&1 || integrity=1
 sha256sum --check "$TASK_LOG/inputs.expected.sha256" > "$TASK_LOG/inputs-after.check" || integrity=1
 printf 'child_or_stage_exit=%s\nintegrity_exit=%s\n' "$result" "$integrity" > "$TASK_LOG/phase.exit"
 trap - EXIT
 if [ "$integrity" -ne 0 ]; then exit 70; fi
 exit "$result"
}
trap finish EXIT
printf '%q ' timeout --kill-after=15 600 "$TASK_HOST/cargo" test --offline --locked --jobs 2 --manifest-path solana/programs/solana/Cargo.toml --test native_client native_bank_observations_ -- --test-threads=1 > "$TASK_LOG/command.txt"
printf '\n' >> "$TASK_LOG/command.txt"
result=0
TIMEFORMAT='elapsed_seconds=%R'
{ time timeout --kill-after=15 600 "$TASK_HOST/cargo" test --offline --locked --jobs 2 --manifest-path solana/programs/solana/Cargo.toml --test native_client native_bank_observations_ -- --test-threads=1 > "$TASK_LOG/stdout" 2> "$TASK_LOG/stderr"; } 2> "$TASK_LOG/meta" || result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/meta"
exit "$result"
