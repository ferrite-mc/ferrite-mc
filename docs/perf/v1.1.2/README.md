# Ferrite v1.1.2 (MC 26.3 / Proto 777) — Release Benchmark

Measured on **`v1.1.2`** (2026-12-08) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0 Edition 2024
`--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the **full 13-scenario matrix plus the extreme-load, worldgen, status-listener and storage
reruns** — not the seven-scenario core subset. Every scenario is a fresh server, a 30-second walk
after the last join, and one clean run in this session. Raw logs: [`raw/full/`](raw/full/); CSV:
[`worldgen.csv`](worldgen.csv); machine-readable values: [`metrics.json`](metrics.json).

> **Not a matched-load A/B.** The shared host's 1-minute load moved between `5.08` and
> `14.90` across the session (1.1.1: `4.44–16.93`). All 13 runs joined every bot
> and walked to the deadline. Tail values, especially join `p99`, are host-sensitive and are
> published as measured rather than smoothed. The 1.1.1 deltas below are context, not a controlled A/B.

## 1. Full bot matrix (13 scenarios)

### Latency

| Scenario | Bots | View | Join `p50` / `p90` / `p99` / max | Avg MSPT | MSPT `p50` / `p90` / `p99` / `p99.9` / max | Ticks >50 / >100 ms |
|---|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 100 | 2/10 | 3.64 / 4.80 / 6.81 / 7.78 ms | **0.586 ms** | 0.552 / 0.688 / 0.859 / 3.411 / 7.94 ms | 0 / 0 |
| 400 bots · superflat | 400 | 2/10 | 4.03 / 13.90 / 44.38 / 58.05 ms | **1.924 ms** | 1.508 / 1.974 / 7.542 / 8.689 / 47.09 ms | 0 / 0 |
| 100 bots · fixture · v2 | 100 | 2/2 | 3.97 / 5.03 / 7.07 / 9.42 ms | **1.860 ms** | 1.209 / 3.492 / 11.523 / 13.507 / 14.76 ms | 0 / 0 |
| 400 bots · fixture · v2 | 400 | 2/2 | 4.15 / 12.36 / 28.82 / 42.24 ms | **4.673 ms** | 3.540 / 8.633 / 16.607 / 24.183 / 28.20 ms | 0 / 0 |
| 400 bots · fixture · v6 | 400 | 6/6 | 5.44 / 19.19 / 39.39 / 48.21 ms | **11.458 ms** | 10.203 / 16.394 / 32.795 / 40.389 / 45.41 ms | 0 / 0 |
| 800 bots · fixture · v6 | 800 | 6/6 | 20.05 / 568.11 / 859.87 / 977.98 ms | **17.124 ms** | 16.040 / 24.998 / 35.674 / 48.279 / 50.67 ms | 1 / 0 |
| 400 bots · fixture · v10 | 400 | 10/10 | 10.54 / 40.86 / 80.96 / 101.75 ms | **23.482 ms** | 22.011 / 33.931 / 45.745 / 57.693 / 59.09 ms | 5 / 0 |
| 800 bots · fixture · v10 | 800 | 10/10 | 52.84 / 803.50 / 1,255.63 / 1,581.85 ms | **32.963 ms** | 31.998 / 47.490 / 61.936 / 69.482 / 74.66 ms | 42 / 0 |
| 200 bots · fixture · v16 | 200 | 16/16 | 10.70 / 31.58 / 45.02 / 49.41 ms | **17.371 ms** | 16.291 / 24.515 / 36.656 / 42.987 / 47.49 ms | 0 / 0 |
| 1,000 bots · fixture · v2 | 1,000 | 2/2 | 15.95 / 567.23 / 869.78 / 1,248.50 ms | **9.655 ms** | 8.167 / 15.258 / 33.468 / 44.784 / 45.77 ms | 0 / 0 |
| 400 bots · 1 ms join storm · v2 | 400 | 2/2 | 6.22 / 25.43 / 68.11 / 74.99 ms | **4.806 ms** | 3.636 / 8.579 / 19.039 / 22.935 / 52.56 ms | 1 / 0 |
| 800 bots · still · v6 | 800 | 6/6 | 6.46 / 20.62 / 38.85 / 56.62 ms | **9.390 ms** | 8.242 / 12.857 / 25.570 / 33.140 / 42.87 ms | 0 / 0 |
| 400 bots · forceload ×10 · v6 | 400 | 6/6 | 5.50 / 21.98 / 42.29 / 46.97 ms | **11.751 ms** | 10.688 / 16.137 / 32.772 / 39.292 / 61.60 ms | 1 / 0 |

`Ticks >50 / >100 ms` counts region-tick samples over the 50 ms budget and the 100 ms stall
threshold; `p99.9` is the 99.9th percentile of the same samples.

### Memory, CPU and network

| Scenario | End / **peak** RSS | RSS growth | CPU | CPU time | CPU / bot | Received | Per-bot rate | Cache hit | Threads |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 137.7 / **142.6** MiB | 38.9 MiB | 38.3% | 11.6 s | 0.10 s | 2.18 MiB/s | 22.3 KiB/s | 99.3% | 89 |
| 400 bots · superflat | 331.6 / **340.4** MiB | 231.1 MiB | 361.7% | 111.4 s | 0.30 s | 32.81 MiB/s | 84.0 KiB/s | 99.8% | 117 |
| 100 bots · fixture · v2 | 203.1 / **206.4** MiB | 69.4 MiB | 48.3% | 14.6 s | 0.10 s | 3.45 MiB/s | 35.3 KiB/s | 99.0% | 97 |
| 400 bots · fixture · v2 | 476.3 / **492.2** MiB | 337.4 MiB | 366.9% | 117.5 s | 0.30 s | 34.99 MiB/s | 89.6 KiB/s | 99.7% | 150 |
| 400 bots · fixture · v6 | 640.7 / **671.4** MiB | 486.4 MiB | 462.0% | 147.9 s | 0.40 s | 50.15 MiB/s | 128.5 KiB/s | 99.6% | 152 |
| 800 bots · fixture · v6 | 1,042.0 / **1,251.0** MiB | 889.4 MiB | 714.0% | 249.0 s | 0.30 s | 78.61 MiB/s | 100.6 KiB/s | 99.9% | 168 |
| 400 bots · fixture · v10 | 715.1 / **746.6** MiB | 556.7 MiB | 642.0% | 205.8 s | 0.50 s | 72.22 MiB/s | 184.6 KiB/s | 99.8% | 162 |
| 800 bots · fixture · v10 | 1,227.6 / **1,329.1** MiB | 1,064.6 MiB | 711.1% | 249.6 s | 0.30 s | 78.10 MiB/s | 100.0 KiB/s | 99.9% | 155 |
| 200 bots · fixture · v16 | 516.7 / **531.4** MiB | 355.7 MiB | 325.3% | 101.0 s | 0.50 s | 38.06 MiB/s | 195.2 KiB/s | 99.7% | 116 |
| 1,000 bots · fixture · v2 | 1,121.1 / **1,300.3** MiB | 984.6 MiB | 679.1% | 240.6 s | 0.20 s | 63.31 MiB/s | 64.9 KiB/s | 99.8% | 174 |
| 400 bots · 1 ms join storm · v2 | 489.2 / **527.1** MiB | 352.1 MiB | 407.3% | 124.1 s | 0.30 s | 37.34 MiB/s | 95.5 KiB/s | 99.7% | 158 |
| 800 bots · still · v6 | 617.2 / **836.1** MiB | 462.2 MiB | 245.2% | 83.5 s | 0.10 s | 25.91 MiB/s | 33.2 KiB/s | 99.8% | 98 |
| 400 bots · forceload ×10 · v6 | 646.8 / **690.9** MiB | 487.2 MiB | 470.6% | 150.8 s | 0.40 s | 50.52 MiB/s | 129.5 KiB/s | 99.7% | 163 |

Peak RSS is `VmHWM`; end RSS is the final sample. RSS growth is end minus start and includes the
world cache built during the run, so it is not a leak measurement. CPU is process CPU across all
12 vCPUs (100% = one core). Threads are sampled at the end of the walk.

## 2. Delta vs v1.1.1 (seven comparable scenarios)

| Scenario | Avg | `p99` | End RSS | Join `p50` | Join `p99` | Received |
|---|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 6.5% | 0.7% | 6.1% | -1.9% | 27.0% | 0.0% |
| 400 bots · superflat | -11.5% | -40.0% | -2.0% | -1.3% | 37.7% | 0.0% |
| 400 bots · fixture · v6 | -2.6% | -1.8% | -2.0% | -10.9% | -7.0% | -1.0% |
| 800 bots · fixture · v6 | -0.7% | -4.0% | 1.9% | -8.6% | -14.6% | 0.5% |
| 400 bots · fixture · v10 | -0.1% | -3.3% | 1.9% | 15.3% | 6.1% | 0.8% |
| 800 bots · fixture · v10 | 1.8% | 2.4% | 4.3% | -5.4% | 36.0% | 4.1% |
| 1,000 bots · fixture · v2 | -1.7% | -4.6% | 3.0% | -5.5% | -5.0% | -2.7% |

`p99` improved in four of the seven comparable scenarios. The 400-bot superflat tail improved
`12.571 → 7.542 ms` (`-40.0%`), 1,000 bots `35.068 → 33.468 ms` (`-4.6%`), and 800/view 6
`37.154 → 35.674 ms` (`-4.0%`). 800/view 10 moved `60.508 → 61.936 ms` (`+2.4%`) on a busier
window and is **not** claimed as an improvement. Join `p99` was worse for 100-bot superflat and
400-bot superflat on this window; no join-speed claim is made.

## 3. Extreme load (nine runs)

| Scenario | Avg / `p99` / `p99.9` | Join `p50` / `p99` | Peak RSS | CPU | Walked |
|---|---:|---:|---:|---:|---:|
| 200 bots · fixture · v16 | 17.371 / 36.656 / 42.987 ms | 10.70 / 45.02 ms | 531.4 MiB | 325.3% | 200/200 |
| 400 bots · fixture · v6 | 11.458 / 32.795 / 40.389 ms | 5.44 / 39.39 ms | 671.4 MiB | 462.0% | 400/400 |
| 800 bots · fixture · v6 | 17.124 / 35.674 / 48.279 ms | 20.05 / 859.87 ms | 1,251.0 MiB | 714.0% | 800/800 |
| 400 bots · fixture · v10 | 23.482 / 45.745 / 57.693 ms | 10.54 / 80.96 ms | 746.6 MiB | 642.0% | 400/400 |
| 800 bots · fixture · v10 | 32.963 / 61.936 / 69.482 ms | 52.84 / 1,255.63 ms | 1,329.1 MiB | 711.1% | 800/800 |
| 1,000 bots · fixture · v2 | 9.655 / 33.468 / 44.784 ms | 15.95 / 869.78 ms | 1,300.3 MiB | 679.1% | 1,000/1,000 |
| 400 bots · 1 ms join storm · v2 | 4.806 / 19.039 / 22.935 ms | 6.22 / 68.11 ms | 527.1 MiB | 407.3% | 400/400 |
| 800 bots · still · v6 | 9.390 / 25.570 / 33.140 ms | 6.46 / 38.85 ms | 836.1 MiB | 245.2% | 800/800 |
| 400 bots · forceload ×10 · v6 | 11.751 / 32.772 / 39.292 ms | 5.50 / 42.29 ms | 690.9 MiB | 470.6% | 400/400 |

`storm` is 400 bots with a 1 ms stagger; `still` holds 800 bots still; `forceload` runs ten
`/forceload add` + `remove all` cycles while 400 bots walk. Forceload command timings:

- `add 256 chunks`: mean `1.46 ms`, p99 `1.99 ms`, max `4.02 ms` (10 cycles)
- `remove all`: mean `0.57 ms`, p99 `0.99 ms`, max `1.12 ms` (10 cycles)

Walk timer lateness `p99`: 1,000 bots `203.7 ms`, 800/view 10
`318.5 ms`, 800/view 6 `189.3 ms`,
and 800 still `6.4 ms`.

## 4. Tick-stage breakdown (400 bots · fixture · view 6)

`701` region ticks. Self time, sorted; share is of total scoped self time.

| Scope | Self ms | Calls | µs/call | Share |
|---|---:|---:|---:|---:|
| `region-tick/entities` | 2,201.9 | 701 | 3,141.1 | 27.4% |
| `region-tick/track-entities` | 1,878.3 | 701 | 2,679.4 | 23.4% |
| `global-tick/entity-tracking` | 1,282.1 | 701 | 1,829.0 | 16.0% |
| `region-tick/gravity-redstone` | 939.0 | 701 | 1,339.5 | 11.7% |
| `region-tick/buttons-and-block-updates` | 561.2 | 701 | 800.6 | 7.0% |
| `region-tick/finish` | 452.1 | 701 | 645.0 | 5.6% |
| `region-tick/players` | 432.9 | 701 | 617.6 | 5.4% |
| `region-fluids/advance` | 191.8 | 701 | 273.7 | 2.4% |
| `region-tick/containers` | 74.5 | 701 | 106.3 | 0.9% |

The remaining cost is entity ticking/tracking, redstone/gravity, block updates, and the player
chunk-stream path. This is the same shape as 1.1.1; the per-region player snapshot gate mainly
removes redundant inventory walks rather than changing the dominant entity scopes.

## 5. Pure-Rust worldgen (`worldgen_bench`, 256 chunks × 5 reps)

| Threads | Median chunks/s | Min–Max | Speedup | Efficiency | `p50` ms | `p99` ms |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | **15.0** | 11.9–15.5 | 1.00× | 100.0% | 63.60 | 101.51 |
| 2 | **28.5** | 27.3–29.1 | 1.90× | 94.9% | 67.36 | 119.53 |
| 3 | **40.9** | 40.5–41.4 | 2.73× | 91.0% | 70.02 | 111.97 |
| 4 | **52.0** | 49.6–57.0 | 3.47× | 86.7% | 72.88 | 127.87 |
| 5 | **59.5** | 56.7–62.6 | 3.97× | 79.4% | 78.10 | 134.07 |
| 6 | **63.8** | 61.1–65.3 | 4.25× | 70.9% | 91.17 | 149.35 |
| 7 | **69.5** | 68.3–70.8 | 4.63× | 66.2% | 98.30 | 152.34 |
| 8 | **74.4** | 72.7–75.4 | 4.96× | 62.0% | 102.47 | 165.48 |
| 9 | **78.3** | 77.1–78.9 | 5.22× | 58.0% | 106.74 | 188.81 |
| 10 | **85.3** | 79.6–87.8 | 5.69× | 56.9% | 107.32 | 194.67 |
| 11 | **81.1** | 80.1–82.1 | 5.40× | 49.1% | 115.45 | 287.61 |
| 12 | **81.0** | 80.3–84.0 | 5.40× | 45.0% | 125.12 | 305.53 |

12-thread median is **`81.0 ch/s`** (`1.1.1`: `77.8`), with a
`80.3–84.0` spread. Dimension throughput
(128 chunks × 3 reps):

| Dimension | `1T` | `4T` | **`12T`** | `12T` ms/chunk | `12T` `p99` ms |
|---|---:|---:|---:|---:|---:|
| **Overworld** | 14.5 ch/s | 46.4 ch/s | **77.2 ch/s** | 12.95 | 330.62 |
| **Nether** | 37.7 ch/s | 121.9 ch/s | **208.3 ch/s** | 4.80 | 140.07 |
| **End** | 301.2 ch/s | 1,136.2 ch/s | **1,398.8 ch/s** | 0.71 | 25.11 |

## 6. Status listener (`status_load`, 2,000 sequential connections)

| Pipeline | Requests/s | Elapsed | Mean |
|---|---:|---:|---:|
| Pipelined (handshake + status + ping in one write) | **12,239.4** | 0.163 s | 81.7 µs |
| Sequential | 9,864.3 | 0.203 s | 101.4 µs |

Pipelined / sequential = **1.24×**. This rerun is
above 1.1.1's `11,098.0` pipelined and `8,420.2` sequential.

## 7. Storage & hot paths (`flush_bench`, 64 chunks)

| Benchmark | v1.1.2 |
|---|---:|
| Anvil 1-region serial, Zlib / LZ4 | `62.66 / 57.37 ms` |
| Anvil 4-region parallel, Zlib / LZ4 | `60.99 / 56.66 ms` |
| `.fworld` v3 LZ4 | full **`88.75 ms`** · incr `1.87 ms` · cold `0.23 ms` · decode `2.82 ms` · `750 KiB` |
| `.fworld` v3 Zlib | full **`38.90 ms`** · incr `2.10 ms` · cold `0.18 ms` · decode `2.40 ms` · `713 KiB` |
| `.fworld` v3 Gzip | full **`50.19 ms`** · incr `1.97 ms` · cold `0.23 ms` · decode `2.55 ms` · `714 KiB` |
| `.fworld` v3 None | full **`61.13 ms`** · incr `4.52 ms` · cold `2.49 ms` · decode `12.36 ms` · `8646 KiB` |
| 200-player chunk fan-out (`SharedFrame`) | `72.01 ms` → **`0.36 ms`** (**199.2×**) |
| `1,000×` heightmaps (6 kinds) | `16.71 ms` (**16.7 µs/chunk**) |
| `50,000×` lazy DDA raycasts | `2.04 ms` (**40.8 ns/ray**) |

The LZ4 `.fworld` full-save value (`88.75 ms`) is slower than the Zlib value in
this single run while incremental LZ4 stays `1.87 ms`; one run on a shared host is
not enough to call a regression. Anvil parallel LZ4 (`56.66 ms`) is now
slightly faster than serial (`57.37 ms`).

## 8. Cross-server snapshot (100 bots)

| Metric | **Ferrite 1.1.2** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 |
|---|---:|---:|---:|---:|---:|
| 100-bot join `p50` | **`3.64 ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms |
| 100-bot peak `VmRSS` | **`142.6 MiB`** | 2,586 MiB | 2,527 MiB | 625 MiB | 2,095 MiB |

The Ferrite column is this 1.1.2 run. The other four columns are the published **2026-12-01**
external-harness snapshot; that harness is not bundled, so only the Ferrite side was rerun.

## 9. Reproduce

```sh
cargo build --release -p ferrite-server --example worldgen_bench --example status_load --example flush_bench
cargo build --release -p ferrite-bench --bin ferrite-bench

# 13-scenario matrix (order used above)
ulimit -n 65535
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 \
  BOTS_ONLY_SUPERFLAT=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=10 BOTS_STAGGER_MS=2 target/release/ferrite-bench 100
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 \
  BOTS_ONLY_SUPERFLAT=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=10 BOTS_STAGGER_MS=2 target/release/ferrite-bench 400
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 \
  BOTS_ONLY_FIXTURE=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=2 BOTS_STAGGER_MS=2 target/release/ferrite-bench 100
# ... fixture 400/v2, 400/v6, 800/v6, 400/v10, 800/v10, 200/v16, 1000/v2, storm, still, forceload
# Exact env per row is in each raw/full/<id>.log header.

SLP_PIPELINE=1 target/release/examples/status_load 2000
target/release/examples/status_load 2000
target/release/examples/worldgen_bench docs/perf/v1.1.2/worldgen.csv
target/release/examples/flush_bench

python3 tools/bench_charts_v1_1_2.py
```

Common environment: `BOTS_WALK_SECS=30`, `BOTS_SEND_QUEUE_BYTES=16777216`; `ulimit -n 65535`.

## 10. Limits

- Shared host, no CPU pinning, no simultaneous 1.1.1/1.1.2 A/B; load moved `5.08 → 14.90`.
- One run per bot scenario. The earlier 1.1.2 core rerun used per-metric medians; these are single runs.
- Join `p99` is dominated by the staggered login burst, not tick time; it is reported separately.
- The external five-way harness and Pumpkin jar are not bundled; only the Ferrite column was rerun.
- The Windows GUI was compiled for Windows GNU but not run on a Windows host in this session.
