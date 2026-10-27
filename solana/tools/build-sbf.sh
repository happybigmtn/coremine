#!/usr/bin/env bash
# Builds the Mine and Gate programs exactly as the repository pins them:
# SBPF v2, platform tools v1.57 (Rust 1.95.0-dev), cargo-build-sbf 4.4.0 from the
# Agave 4.3 release, locked dependencies and rustup's `cargo` first on PATH.
# `anchor build` (Anchor 2.0.0-rc.2) cannot do this: it fixes platform tools v1.52
# and SBPF v3 and rejects --arch v2 and --tools-version.
# Usage: solana/tools/build-sbf.sh [out-dir]   (default: solana/target/deploy)
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$here/target/deploy}"
export PATH="$HOME/.cargo/bin:$PATH"
want="cargo-build-sbf 4.4.0"
have="$(cargo-build-sbf --version | head -1)"
[ "$have" = "$want" ] || { echo "expected $want, found $have" >&2; exit 1; }
for program in token-gate solana; do
  cargo build-sbf --arch v2 --tools-version v1.57 --manifest-path "$here/programs/$program/Cargo.toml" \
    --sbf-out-dir "$out" -- --locked
done
sha256sum "$out/coremine_token_gate.so" "$out/solana.so"
