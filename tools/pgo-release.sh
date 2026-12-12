#!/usr/bin/env bash
# [PATCH NOTE: PGO-RELEASE-PIPELINE]
# Profile-Guided Optimization (PGO) release build pipeline for the production `ferrite-server` binary.
#
# Verified in docs/handoff/2026-11-29-current-state.md to reduce mean MSPT by ~12-13% across
# 400-bot and 800-bot workloads while preserving portable x86_64 binaries (AVX2 is dispatched
# safely at runtime via `is_x86_feature_detected!("avx2")`, no `-Ctarget-cpu=native` lock-in).
#
# Usage:
#   source tools/env.sh
#   tools/pgo-release.sh [OUT_DIR]          # default OUT_DIR: target/pgo-release
#
# Prerequisites:
#   rustup component add llvm-tools-preview
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
case "${1:-}" in
    "") out="$root/target/pgo-release" ;;
    /*) out="$1" ;;
    *)  out="$root/$1" ;;
esac
bots="${PGO_TRAIN_BOTS:-300}"
walk_secs="${PGO_WALK_SECS:-30}"
rm -rf "$out/data"
mkdir -p "$out/data"

profdata="$(find "${RUSTUP_HOME:-$HOME/.rustup}/toolchains" -name 'llvm-profdata*' -type f | head -1)"
if [ -z "$profdata" ]; then
    echo "llvm-profdata not found: run 'rustup component add llvm-tools-preview'" >&2
    exit 1
fi

cd "$root"
ulimit -n 65535 2>/dev/null || true

echo "[1/4] Building instrumented training binary (examples/bots)..."
RUSTFLAGS="-Cprofile-generate=$out/data" CARGO_TARGET_DIR="$out/gen" \
    cargo build --release -p ferrite-server --example bots --example worldgen_1t

echo "[2/4] Collecting PGO profile with $bots walking bots (${walk_secs}s)..."
if ! BOTS_STAGGER_MS=5 BOTS_VIEW=6 BOTS_FORCELOAD=10 BOTS_WALK_SECS="$walk_secs" \
    "$out/gen/release/examples/bots" "$bots" > "$out/train.log" 2>&1; then
    tail -n 40 "$out/train.log" >&2 || true
    exit 1
fi
# The bots run on superflat, which never generates terrain: without this pass the
# world generator has all-zero counters and is optimized as cold code.
"$out/gen/release/examples/worldgen_1t" 256 2 4

echo "[3/4] Merging LLVM profile data..."
"$profdata" merge -o "$out/data/merged.profdata" "$out/data"

echo "[4/4] Building PGO-optimized production ferrite-server binary (runtime AVX2 enabled)..."
RUSTFLAGS="-Cprofile-use=$out/data/merged.profdata -Cllvm-args=-pgo-warn-missing-function" \
    CARGO_TARGET_DIR="$out/use" \
    cargo build --release -p ferrite-server --bin ferrite-server

cp "$out/use/release/ferrite-server" "$out/ferrite-server-pgo"
echo "Built PGO-optimized server: $out/ferrite-server-pgo"
