#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_NET_OFFLINE=true
unset COREMINE_TEST_SBF_DIR COREMINE_TEST_IDL_DIR COREMINE_TEST_RESULT_DIR COREMINE_TEST_MINER_DIR
unset RUSTUP_TOOLCHAIN RUSTC RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS

if ! command -v anchor >/dev/null; then
  echo "Anchor CLI 2.0.0-rc.2 is required" >&2
  exit 1
fi
anchor_version="$(anchor --version)"
if [[ "$anchor_version" != "anchor-cli 2.0.0-rc.2" && "$anchor_version" != "anchor 2.0.0-rc.2" ]]; then
  echo "expected Anchor CLI 2.0.0-rc.2, found $anchor_version" >&2
  exit 1
fi
if [[ ! -x node_modules/.bin/tsx ]]; then
  echo "install the locked Node dependencies before running this test" >&2
  exit 1
fi
if ! command -v cargo-build-sbf >/dev/null; then
  echo "cargo-build-sbf 4.4.0 is required" >&2
  exit 1
fi
sbf_version="$(cargo-build-sbf --version | head -1)"
if [[ "$sbf_version" != "cargo-build-sbf 4.4.0" ]]; then
  echo "expected cargo-build-sbf 4.4.0, found $sbf_version" >&2
  exit 1
fi

scratch="$(mktemp -d "${TMPDIR:-/tmp}/coremine-worker-build.XXXXXXXX")"
trap 'rm -rf -- "$scratch"' EXIT
mkdir -p "$scratch"/{reference,deploy,result,miner}
export CARGO_TARGET_DIR="$scratch/target"

source_digest() {
  {
    find programs test-programs client tests idl configs tools ../perp_miner/src \
      -type f ! -path '*/target/*' -print0
    printf '%s\0' Cargo.toml Cargo.lock Anchor.toml rust-toolchain.toml package.json package-lock.json \
      ../perp_miner/Makefile ../docs/specs/perp-mining-vectors/vectors.json
  } | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d ' ' -f1
}

before="$(source_digest)"
echo "selected source digest: $before"
echo "$anchor_version"
node --version
cargo +1.97.1 --version
cargo-build-sbf --version
sha256sum Cargo.lock package-lock.json test-programs/advance-proxy/Cargo.lock

anchor idl build -p solana --out "$scratch/reference/coremine.json" \
  --out-ts "$scratch/reference/coremine.ts" -- --lib --offline --locked
anchor idl build -p coremine_token_gate --out "$scratch/reference/token-gate.json" \
  --out-ts "$scratch/reference/token-gate.ts" -- --lib --offline --locked
node --import tsx tools/check-worker-build.ts --idl-only \
  --mining-reference-idl "$scratch/reference/coremine.json" \
  --gate-reference-idl "$scratch/reference/token-gate.json"
for name in coremine token-gate; do
  if ! cmp -s "$scratch/reference/$name.ts" "idl/$name.ts"; then
    echo "$name generated TypeScript IDL differs from the checked-in type helper" >&2
    exit 1
  fi
done
npm run check

tools/build-sbf.sh "$scratch/deploy"
cargo build-sbf --arch v2 --tools-version v1.57 \
  --manifest-path test-programs/advance-proxy/Cargo.toml --sbf-out-dir "$scratch/deploy" -- --locked
sha256sum "$scratch/deploy/coremine_advance_proxy.so"

export COREMINE_TEST_SBF_DIR="$scratch/deploy"
export COREMINE_TEST_IDL_DIR="$scratch/reference"
export COREMINE_TEST_RESULT_DIR="$scratch/result"
export COREMINE_TEST_MINER_DIR="$scratch/miner"
cargo +1.97.1 test --offline --locked -p solana --test native_client \
  native_worker_classic_two_epochs_with_kill_and_resume -- --exact

test -s "$scratch/result/worker-build-check.json" || {
  echo "the worker fixture did not complete the build and IDL check" >&2
  exit 1
}
cat "$scratch/result/worker-build-check.json"
printf '\n'
after="$(source_digest)"
if [[ "$before" != "$after" ]]; then
  echo "selected source inputs changed during the test" >&2
  exit 1
fi
