#!/bin/bash
set -euo pipefail
TASK_REPO=/home/r/Projects/coremine-native-bank-composed-20261019
TASK_LOG=/home/r/.cache/prrp-tmp/prrp-build-fleet-20261014/coremine-native-bank-lock-resolution-20261019
TASK_CARGO=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin/cargo
export PATH=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin:/usr/bin:/bin
export CARGO_NET_OFFLINE=true
export CARGO_HOME=/home/r/.cargo
export RUSTUP_TOOLCHAIN=1.97.1
export TMPDIR=/home/r/.cache/prrp-tmp/cm-su
test ! -e "$TASK_LOG/phase.exit"
test "$(git -C "$TASK_REPO" rev-parse HEAD)" = 4ae6e2b91d7eb87b5074aa5390520fa7381b7697
cd "$TASK_REPO"
git diff --exit-code HEAD > "$TASK_LOG/before.diff"
git ls-files -z ':!:solana/Cargo.lock' | xargs -0 sha256sum > "$TASK_LOG/before-source.sha256"
finish() {
 local result=$? integrity=0
 set +e
 cd "$TASK_REPO"
 git ls-files -z ':!:solana/Cargo.lock' | xargs -0 sha256sum > "$TASK_LOG/after-source.sha256" || integrity=1
 cmp "$TASK_LOG/before-source.sha256" "$TASK_LOG/after-source.sha256" > "$TASK_LOG/source-comparison.txt" 2>&1 || integrity=1
 cp solana/Cargo.lock "$TASK_LOG/after.Cargo.lock"
 git diff -- solana/Cargo.lock > "$TASK_LOG/lock.diff"
 printf 'child_or_stage_exit=%s\nintegrity_exit=%s\n' "$result" "$integrity" > "$TASK_LOG/phase.exit"
 trap - EXIT
 if [ "$integrity" -ne 0 ]; then exit 70; fi
 exit "$result"
}
trap finish EXIT
cd "$TASK_REPO/solana"
printf '%q ' timeout 120 "$TASK_CARGO" update --offline --workspace > "$TASK_LOG/command.txt"
printf '\n' >> "$TASK_LOG/command.txt"
result=0
TIMEFORMAT='elapsed_seconds=%R'
{ time timeout 120 "$TASK_CARGO" update --offline --workspace > "$TASK_LOG/stdout" 2> "$TASK_LOG/stderr"; } 2> "$TASK_LOG/meta" || result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/meta"
exit "$result"
