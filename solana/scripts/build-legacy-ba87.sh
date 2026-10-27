#!/usr/bin/env bash
# Rebuild the legacy v1 ("ba87") program artifacts that
# programs/solana/tests/native_lifecycle.rs loads for the legacy-mint
# continuation tests, into solana/target/legacy-ba87/.
#
# Source: commit ba87dc0a7a941d4aad0fe440489c2e64e4a8af38 ("docs: clarify
# caller-repair resource figures", 2026-10-16), the last v1 program state.
#   coremine.json          = solana/idl/coremine.json at that commit (tracked)
#   solana.so              = cargo build-sbf --arch v2, programs/solana
#   coremine_token_gate.so = cargo build-sbf --arch v2, programs/token-gate
#
# The build is byte-reproducible with the pinned toolchain below (verified
# 2026-10-27 on miner-06: all three files match fixtures/legacy-ba87.SHA256SUMS).
#   cargo-build-sbf 4.4.0 (Agave CLI), platform-tools v1.57 (rustc 1.95.0),
#   host rust per solana/rust-toolchain.toml (1.97.1), Cargo.lock at ba87dc0.
# Each program is built from its own manifest (as in /root/fv/cg/cg.sh); a
# workspace-wide `cargo build-sbf --arch v2` emits a stub gate .so.
# Another cargo-build-sbf / platform-tools version will likely produce
# different bytes; the script then fails the checksum check.
#
# Usage (from anywhere in the repo):
#   solana/scripts/build-legacy-ba87.sh            # build + verify
#   LEGACY_BA87_FROM=/srv/coremine-artifacts/legacy-ba87 \
#     solana/scripts/build-legacy-ba87.sh          # copy a cached set + verify
# Then, to run the tests from a clean tree (current programs must also be
# --arch v2; the default arch fails 8 tests with ProgramFailedToComplete):
#   for m in programs/token-gate programs/solana test-programs/advance-proxy \
#            test-programs/faulty-mine; do
#     cargo build-sbf --arch v2 --manifest-path $m/Cargo.toml --sbf-out-dir target/deploy
#   done
#   (cd .. && uv sync --frozen)   # repo-root .venv used by tests/common/fixture.rs
#   cargo test -p solana --test native_lifecycle
# Env: CARGO_BUILD_SBF (default: cargo build-sbf), KEEP_WORKTREE=1.
set -euo pipefail

COMMIT=ba87dc0a7a941d4aad0fe440489c2e64e4a8af38
PIN_SBF_VERSION="cargo-build-sbf 4.4.0"
PIN_PLATFORM_TOOLS="platform-tools v1.57"

repo=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
sums="$repo/solana/fixtures/legacy-ba87.SHA256SUMS"
out="$repo/solana/target/legacy-ba87"

verify() {
  (cd "$1" && sha256sum --check --strict "$sums")
}

mkdir -p "$out"
if [[ -n "${LEGACY_BA87_FROM:-}" ]]; then
  echo "copying legacy-ba87 artifacts from $LEGACY_BA87_FROM"
  verify "$LEGACY_BA87_FROM"
  [[ "$(realpath "$LEGACY_BA87_FROM")" == "$(realpath "$out")" ]] && exit 0
  install -m 0644 "$LEGACY_BA87_FROM"/{coremine.json,solana.so,coremine_token_gate.so} "$out/"
  verify "$out"
  exit 0
fi

sbf=(${CARGO_BUILD_SBF:-cargo build-sbf})
ver=$("${sbf[@]}" --version)
if ! grep -qF "$PIN_SBF_VERSION" <<<"$ver" || ! grep -qF "$PIN_PLATFORM_TOOLS" <<<"$ver"; then
  echo "warning: pinned toolchain is '$PIN_SBF_VERSION' / '$PIN_PLATFORM_TOOLS', found:" >&2
  echo "$ver" >&2
  echo "warning: output may not match the committed checksums" >&2
fi

git -C "$repo" cat-file -e "$COMMIT^{commit}" 2>/dev/null || git -C "$repo" fetch origin "$COMMIT"
wt=$(mktemp -d "${TMPDIR:-/tmp}/legacy-ba87.XXXXXX")
cleanup() {
  [[ "${KEEP_WORKTREE:-0}" == 1 ]] && { echo "worktree kept at $wt"; return; }
  git -C "$repo" worktree remove --force "$wt" 2>/dev/null || rm -rf "$wt"
}
trap cleanup EXIT
git -C "$repo" worktree add --detach "$wt" "$COMMIT" >/dev/null

cd "$wt/solana"
for m in programs/token-gate programs/solana; do
  "${sbf[@]}" --arch v2 --manifest-path "$m/Cargo.toml" --sbf-out-dir target/deploy
done
install -m 0644 idl/coremine.json "$out/coremine.json"
install -m 0644 target/deploy/solana.so target/deploy/coremine_token_gate.so "$out/"
verify "$out"
echo "legacy-ba87 artifacts ready in $out"
