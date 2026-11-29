#!/usr/bin/env bash
set -euo pipefail

# Profile-Guided Optimization (PGO) build pipeline for ferrite-server.
# Usage: ./tools/pgo-build.sh [target-cpu]   (default: native)
TARGET_CPU="${1:-native}"
PGO_DIR="${TMPDIR:-/tmp}/ferrite-pgo-data"
MERGED_PROF="${TMPDIR:-/tmp}/ferrite-pgo.profdata"

rm -rf "$PGO_DIR" "$MERGED_PROF"
mkdir -p "$PGO_DIR"

echo "[1/3] Building instrumented binaries (target-cpu=${TARGET_CPU})..."
RUSTFLAGS="-C target-cpu=${TARGET_CPU} -C profile-generate=${PGO_DIR}"   cargo build --release -p ferrite-server -p ferrite-worldgen -p ferrite-world

echo "[2/3] Collecting representative workload profiles..."
MIMALLOC_LARGE_OS_PAGES=1 cargo test --release -p ferrite-worldgen -- --nocapture || true
MIMALLOC_LARGE_OS_PAGES=1 cargo test --release -p ferrite-world -- --nocapture || true
MIMALLOC_LARGE_OS_PAGES=1 cargo test --release -p ferrite-protocol -- --nocapture || true

echo "[3/3] Merging profile data and building PGO-optimized ferrite-server..."
LLVM_PROFDATA="${LLVM_PROFDATA:-llvm-profdata}"
"$LLVM_PROFDATA" merge -o "$MERGED_PROF" "$PGO_DIR"

RUSTFLAGS="-C target-cpu=${TARGET_CPU} -C profile-use=${MERGED_PROF} -C llvm-args=-pgo-warn-missing-function"   cargo build --release -p ferrite-server

echo "Done! Run with HugePages enabled:"
echo "  MIMALLOC_LARGE_OS_PAGES=1 target/release/ferrite-server --headless --storage fworld --lighting-pool"
