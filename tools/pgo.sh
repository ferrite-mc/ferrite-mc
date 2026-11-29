#!/usr/bin/env bash
# Profile-guided build of the in-process bot benchmark (and the code it exercises).
#
#   source tools/env.sh
#   tools/pgo.sh [OUT_DIR]          # default OUT_DIR: target/pgo
#
# 1. builds `examples/bots` instrumented, 2. trains it on a walking/forceload workload that is
# different from the measured one (still, view 10) so the profile does not just memorise the
# benchmark, 3. merges the profile, 4. rebuilds with `-Cprofile-use`.
# The result is `$OUT_DIR/bots-pgo`. Profiles are tied to the exact source: rerun after code
# changes instead of reusing an old `merged.profdata`.
#
# Needs `rustup component add llvm-tools-preview`. Nothing here changes the repository build.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$root/target/pgo}"
bots="${PGO_TRAIN_BOTS:-300}"
mkdir -p "$out/data"

profdata="$(find "${RUSTUP_HOME:-$HOME/.rustup}/toolchains" -name 'llvm-profdata*' -type f | head -1)"
if [ -z "$profdata" ]; then
    echo "llvm-profdata not found: run 'rustup component add llvm-tools-preview'" >&2
    exit 1
fi

cd "$root"
ulimit -n 65535 2>/dev/null || true

RUSTFLAGS="-Cprofile-generate=$out/data" CARGO_TARGET_DIR="$out/gen" \
    cargo build --release -p ferrite-server --example bots

BOTS_STAGGER_MS=5 BOTS_VIEW=6 BOTS_FORCELOAD=10 BOTS_WALK_SECS=30 \
    "$out/gen/release/examples/bots" "$bots" > "$out/train.log" 2>&1

"$profdata" merge -o "$out/data/merged.profdata" "$out/data"

RUSTFLAGS="-Cprofile-use=$out/data/merged.profdata" CARGO_TARGET_DIR="$out/use" \
    cargo build --release -p ferrite-server --example bots

cp "$out/use/release/examples/bots" "$out/bots-pgo"
echo "built $out/bots-pgo"
