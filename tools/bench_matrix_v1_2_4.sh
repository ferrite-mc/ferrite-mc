#!/usr/bin/env bash
# Runs the 13-scenario bot matrix (plus the second 800/view 10 sample) for the v1.2.4 release
# benchmark. Scenario definitions mirror SCENARIOS in tools/bench_metrics_v1_2_4.py.
# Usage: tools/bench_matrix_v1_2_4.sh [OUT_DIR]   (default docs/perf/v1.2.4/raw/full)
# Optional: ONLY="fix800v10 still" to run a subset; BENCH_BIN to override the binary.
# Run it from the repository root on a quiet host, after:
#   cargo build --release -p ferrite-bench --bin ferrite-bench
set -u
OUT="${1:-docs/perf/v1.2.4/raw/full}"
BIN="${BENCH_BIN:-target/release/ferrite-bench}"
mkdir -p "$OUT"
ulimit -n 65535
export FERRITE_VANILLA_ROOT="${FERRITE_VANILLA_ROOT:-$PWD/vanilla/26.3/generated}"

# suffix world bots server_view client_view still stagger_ms forceload
SCENARIOS=(
  "sf100 superflat 100 2 10 0 2 0"
  "sf400 superflat 400 2 10 0 2 0"
  "fix100 fixture 100 2 2 0 2 0"
  "fix400v2 fixture 400 2 2 0 5 0"
  "fix400v6 fixture 400 6 6 0 5 0"
  "fix800v6 fixture 800 6 6 0 5 0"
  "fix400v10 fixture 400 10 10 0 5 0"
  "fix800v10 fixture 800 10 10 0 5 0"
  "fix800v10b fixture 800 10 10 0 5 0"
  "fix200v16 fixture 200 16 16 0 5 0"
  "fix1000v2 fixture 1000 2 2 0 5 0"
  "storm fixture 400 2 2 0 1 0"
  "still fixture 800 6 6 1 5 0"
  "forceload fixture 400 6 6 0 5 10"
)

for row in "${SCENARIOS[@]}"; do
  read -r suffix world bots sview cview still stagger force <<<"$row"
  [ -n "${ONLY:-}" ] && [[ " $ONLY " != *" $suffix "* ]] && continue
  env_args=(BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216
            BOTS_SERVER_VIEW="$sview" BOTS_VIEW="$cview" BOTS_STAGGER_MS="$stagger")
  if [ "$world" = fixture ]; then env_args+=(BOTS_ONLY_FIXTURE=1); else env_args+=(BOTS_ONLY_SUPERFLAT=1); fi
  [ "$still" = 1 ] && env_args+=(BOTS_STILL=1)
  [ "$force" != 0 ] && env_args+=(BOTS_FORCELOAD="$force")
  load="$(cut -d' ' -f1-3 /proc/loadavg)"
  {
    echo "=== $suffix start $(date -u +%Y-%m-%dT%H:%M:%SZ) load=$load ==="
    echo "# env: ${env_args[*]} $BIN --cli $bots"
    env "${env_args[@]}" "$BIN" --cli "$bots" 2>&1
  } >"$OUT/$suffix.log"
  echo "done $suffix (load at start: $load)"
  sleep 20
done
