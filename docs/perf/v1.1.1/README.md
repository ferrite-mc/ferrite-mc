# Ferrite v1.1.1 (MC 26.3 / Proto 777) — Release Benchmark

Measured on **`v1.1.1`** (2026-12-08) on the shared 12-vCPU `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`,
62 GiB RAM, Linux, Rust 1.100.0 Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).
Raw logs, the worldgen CSV and the machine-readable values live in [`raw/`](raw/) and [`metrics.json`](metrics.json).

> **This is a release rerun, not an A/B.** The 13-scenario matrix was run twice: four low-view
> scenarios at 1-minute load `4.4–6.2`, then nine scenarios repeated after a Windows cross-build
> pushed the shared host to load `6.7–16.9`. All 13 runs joined every bot and walked to the deadline.
> The v1.1.1 patch changes worldgen noise batching and structure caches; this matrix did not isolate
> a consistent speedup, and several `p99` values moved the other way. They are published as measured.

![Ferrite v1.1.1 benchmark overview](bench-overview.png)

## 1. Bot matrix (13 scenarios, 30 s walk)

| Scenario | Bots | View | Join `p50` / `p99` | Avg MSPT | `p99` MSPT | Max MSPT | Peak RSS | CPU | Received | Cache |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat · v2 | 100 | 2/10 | 3.71 / 5.36 ms | **0.550 ms** | 0.853 ms | 1.896 ms | 129.8 MiB | 40.9% | 2.18 MiB/s | 99.3% |
| 400 bots · superflat · v2 | 400 | 2/10 | 4.08 / 32.22 ms | **2.173 ms** | 12.571 ms | 51.937 ms | 338.4 MiB | 354.0% | 32.80 MiB/s | 99.9% |
| 100 bots · fixture · v2 | 100 | 2/2 | 3.92 / 7.48 ms | **1.871 ms** | 9.280 ms | 16.134 ms | 203.2 MiB | 49.1% | 3.54 MiB/s | 99.0% |
| 400 bots · fixture · v2 | 400 | 2/2 | 4.30 / 31.00 ms | **4.712 ms** | 16.645 ms | 29.796 ms | 486.4 MiB | 367.4% | 35.20 MiB/s | 99.7% |
| 400 bots · fixture · v6 | 400 | 6/6 | 6.10 / 42.35 ms | **11.760 ms** | 33.412 ms | 60.214 ms | 653.8 MiB | 453.0% | 50.68 MiB/s | 99.7% |
| 800 bots · fixture · v6 | 800 | 6/6 | 21.95 / 1007.14 ms | **17.250 ms** | 37.154 ms | 61.129 ms | 1022.7 MiB | 674.7% | 78.25 MiB/s | 99.9% |
| 400 bots · fixture · v10 | 400 | 10/10 | 9.14 / 76.34 ms | **23.502 ms** | 47.306 ms | 66.394 ms | 702.0 MiB | 631.6% | 71.68 MiB/s | 99.7% |
| 800 bots · fixture · v10 | 800 | 10/10 | 55.84 / 923.01 ms | **32.389 ms** | 60.508 ms | 108.059 ms | 1176.6 MiB | 696.8% | 75.05 MiB/s | 99.9% |
| 200 bots · fixture · v16 | 200 | 16/16 | 11.22 / 54.60 ms | **17.013 ms** | 36.888 ms | 58.125 ms | 537.0 MiB | 341.9% | 38.87 MiB/s | 99.7% |
| 1,000 bots · fixture · v2 | 1,000 | 2/2 | 16.88 / 915.62 ms | **9.818 ms** | 35.068 ms | 72.101 ms | 1088.8 MiB | 684.6% | 65.08 MiB/s | 99.9% |
| 400 bots · 1 ms join storm · v2 | 400 | 2/2 | 6.18 / 72.06 ms | **5.297 ms** | 20.792 ms | 51.273 ms | 489.6 MiB | 379.4% | 37.48 MiB/s | 99.8% |
| 800 bots · still · v6 | 800 | 6/6 | 6.95 / 41.25 ms | **9.306 ms** | 27.184 ms | 44.374 ms | 624.1 MiB | 245.6% | 26.00 MiB/s | 99.8% |
| 400 bots · forceload ×10 · v6 | 400 | 6/6 | 5.76 / 49.48 ms | **11.588 ms** | 33.436 ms | 59.602 ms | 669.3 MiB | 459.4% | 50.68 MiB/s | 99.8% |

`storm` is a 400-bot join with a 1 ms stagger; `still` holds 800 bots still; `forceload` forces ten chunk-load cycles. The four low-view runs (superflat 100/400, fixture 100/400v2) are from the first pass; the other nine are the clean rerun.

![Ferrite v1.1.1 tick latency and join latency](bench-bots.png)

![Ferrite v1.1.1 extreme-load view scaling](extreme-scaling.png)

![Ferrite v1.1.1 view-distance scaling](extreme-views.png)

![Ferrite v1.1.1 join storm and idle baseline](extreme-joins.png)

## 2. Delta vs v1.1.0 (six published scenarios)

| Scenario | v1.1.0 avg / `p99` | **v1.1.1 avg / `p99`** | Avg | `p99` | Peak RSS | Join `p50` / `p99` | Received |
|---|---:|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | `0.590 / 0.858 ms` | **`0.550 / 0.853 ms`** | -6.8% | -0.6% | -4.9% | 3.71 / 5.36 ms | +0.0% |
| 400 bots · superflat | `1.835 / 11.265 ms` | **`2.173 / 12.571 ms`** | +18.4% | +11.6% | -0.2% | 4.08 / 32.22 ms | +0.0% |
| 400 bots · fixture · view 6 | `11.399 / 32.313 ms` | **`11.760 / 33.412 ms`** | +3.2% | +3.4% | +6.1% | 6.10 / 42.35 ms | +0.8% |
| 800 bots · fixture · view 6 | `17.136 / 36.939 ms` | **`17.250 / 37.154 ms`** | +0.7% | +0.6% | +3.3% | 21.95 / 1007.14 ms | +1.8% |
| 800 bots · fixture · view 10 | `32.192 / 56.595 ms` | **`32.389 / 60.508 ms`** | +0.6% | +6.9% | +9.7% | 55.84 / 923.01 ms | -3.9% |
| 1,000 bots · fixture · view 2 | `9.673 / 29.232 ms` | **`9.818 / 35.068 ms`** | +1.5% | +20.0% | -2.3% | 16.88 / 915.62 ms | +1.0% |

Only the 100-bot superflat improved on both average (`-6.8%`) and `p99` (`-0.6%`). The 400-bot superflat average rose `18.4%`, and the 1,000-bot `p99` rose `20.0%`. The host load was not matched between the two releases, so none of these is attributed to the patch.

![Ferrite release progression to v1.1.1](bench-version-delta.png)

## 3. Tick-stage breakdown (400 bots · fixture · view 6)

`701` region ticks, `9,575.0 ms` scoped. Percentages exceed 100% because regions tick concurrently. Self time, not inclusive time:

| Scope | Self ms | Calls | µs/call | Share of scoped |
|---|---:|---:|---:|---:|
| `region-tick/entities` | 2322.7 | 701 | 3313.4 | 24.3% |
| `region-tick/track-entities` | 1869.5 | 701 | 2666.8 | 19.5% |
| `global-tick/entity-tracking` | 1270.2 | 701 | 1812.0 | 13.3% |
| `region-tick/gravity-redstone` | 969.9 | 701 | 1383.6 | 10.1% |
| `region-tick/buttons-and-block-updates` | 569.7 | 701 | 812.7 | 5.9% |
| `region-random` | 508.7 | 701 | 725.6 | 5.3% |
| `region-tick/players` | 478.7 | 701 | 682.9 | 5.0% |
| `region-tick/finish` | 419.6 | 701 | 598.6 | 4.4% |
| `region-tick/players/chunk-stream` | 381.7 | 235,214 | 1.6 | 4.0% |

The largest self-time scopes are entity ticking and entity tracking, followed by global entity tracking, redstone/gravity and block updates. Raw timing block: [`raw/fix400v6.log`](raw/fix400v6.log).

## 4. Pure-Rust worldgen (`worldgen_bench`, 256 chunks × 5 reps)

| Threads | Median chunks/s | Min–Max | Speedup | Efficiency | ms/chunk | `p50` ms | `p99` ms |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 15.2 | 11.9–15.5 | 1.00× | 100.0% | 65.95 | 63.58 | 101.20 |
| 2 | 28.9 | 28.4–29.2 | 1.90× | 95.0% | 34.63 | 66.52 | 107.64 |
| 3 | 40.9 | 38.5–41.3 | 2.69× | 89.7% | 24.47 | 69.39 | 120.13 |
| 4 | 53.1 | 49.3–57.2 | 3.49× | 87.2% | 18.85 | 72.38 | 126.53 |
| 5 | 57.3 | 54.6–60.4 | 3.77× | 75.4% | 17.46 | 85.46 | 144.63 |
| 6 | 62.2 | 60.0–65.2 | 4.09× | 68.2% | 16.07 | 95.12 | 149.98 |
| 7 | 69.7 | 68.6–70.9 | 4.59× | 65.6% | 14.34 | 97.80 | 151.86 |
| 8 | 74.4 | 73.4–75.6 | 4.89× | 61.1% | 13.44 | 102.69 | 165.50 |
| 9 | 81.7 | 77.8–84.0 | 5.38× | 59.8% | 12.24 | 104.02 | 176.69 |
| 10 | 79.2 | 78.9–81.0 | 5.21× | 52.1% | 12.63 | 111.58 | 226.51 |
| 11 | 81.9 | 80.0–83.6 | 5.39× | 49.0% | 12.21 | 114.54 | 279.10 |
| 12 | 77.8 | 76.3–81.8 | 5.12× | 42.7% | 12.85 | 128.44 | 336.95 |

`12T` measured `77.8 ch/s`, below the `9T` median (`81.7`) and the v1.1.0 `82.0`; the spread is host noise, not a claimed regression or speedup. Dimension throughput (128 chunks × 3 reps):

| Dimension | `1T` | `4T` | **`12T`** | `12T` ms/chunk | `12T` `p99` ms |
|---|---:|---:|---:|---:|---:|
| **Overworld** | 14.6 ch/s | 49.1 ch/s | **74.1 ch/s** | 13.49 | 340.88 |
| **Nether** | 41.7 ch/s | 129.0 ch/s | **187.5 ch/s** | 5.33 | 152.67 |
| **End** | 292.4 ch/s | 898.2 ch/s | **1361.4 ch/s** | 0.73 | 24.93 |

The v1.1.1 batch-noise path did not produce a measurable gain on this bench. Raw CSV: [`raw/worldgen.csv`](raw/worldgen.csv).

![Ferrite v1.1.1 worldgen scaling and dimension throughput](bench-worldgen.png)

## 5. Status listener (`status_load`, 2,000 sequential connections)

| Pipeline | Requests/s | Elapsed | Mean |
|---|---:|---:|---:|
| Pipelined (handshake + status + ping in one write) | **11,098.0** | 0.180 s | 90.1 µs |
| Sequential | 8,420.2 | 0.238 s | 118.8 µs |

Pipelined / sequential = **1.32×**. Raw: [`raw/slp-pipeline.log`](raw/slp-pipeline.log), [`raw/slp-sequential.log`](raw/slp-sequential.log).

## 6. Storage & microbenchmarks (`flush_bench`, 64 chunks)

| Benchmark | v1.1.1 |
|---|---:|
| Anvil 1-region serial, Zlib / LZ4 | `74.68 / 55.04 ms` |
| Anvil 4-region parallel, Zlib / LZ4 | `78.71 / 82.42 ms` |
| `.fworld` v3 LZ4 | full **`53.43 ms`** · incr `1.50 ms` · cold `0.20 ms` · decode `1.19 ms` · `751 KiB` |
| `.fworld` v3 Zlib | full **`55.78 ms`** · incr `2.08 ms` · cold `0.20 ms` · decode `2.37 ms` · `714 KiB` |
| `.fworld` v3 Gzip | full **`54.32 ms`** · incr `1.90 ms` · cold `0.20 ms` · decode `2.50 ms` · `715 KiB` |
| `.fworld` v3 None | full **`58.79 ms`** · incr `4.41 ms` · cold `2.02 ms` · decode `9.45 ms` · `8646 KiB` |
| 200-player chunk fan-out (`SharedFrame`) | `70.83 ms` → **`0.40 ms`** (**175.7×**) |
| `1,000×` heightmaps (6 kinds) | `16.07 ms` (**16.1 µs/chunk**) |
| `50,000×` lazy DDA raycasts | `2.12 ms` (**42.4 ns/ray**) |

Anvil parallel LZ4 measured `82.42 ms`, slower than serial LZ4 in this run; one run on a shared host is not enough to call it a regression. Raw: [`raw/flush.log`](raw/flush.log).

## 7. Reproduce

```sh
cargo build --release -p ferrite-server --example worldgen_bench --example status_load --example flush_bench
cargo build --release -p ferrite-bench --bin ferrite-bench

# Low-view half
target/release/ferrite-bench 100  # BOTS_ONLY_SUPERFLAT=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=10 BOTS_STAGGER_MS=2
target/release/ferrite-bench 400  # same, 400
target/release/ferrite-bench 100  # BOTS_ONLY_FIXTURE=1 BOTS_SERVER_VIEW=2 BOTS_VIEW=2 BOTS_STAGGER_MS=2
target/release/ferrite-bench 400  # fixture view 2, stagger 5

# Clean half (nine scenarios)
BOTS_ONLY_FIXTURE=1 BOTS_SERVER_VIEW=6 BOTS_VIEW=6 BOTS_STAGGER_MS=5 target/release/ferrite-bench 400
# ... 800/v6, 400/v10, 800/v10, 200/v16, 1000/v2, storm, still, forceload

SLP_PIPELINE=1 target/release/examples/status_load 2000
target/release/examples/status_load 2000
target/release/examples/worldgen_bench docs/perf/v1.1.1/worldgen.csv
target/release/examples/flush_bench

# Charts (reads docs/perf/v1.1.1/metrics.json)
python3 tools/bench_charts_v1_1_1.py
```

Common environment: `BOTS_WALK_SECS=30`, `BOTS_SEND_QUEUE_BYTES=16777216`; `ulimit -n 65535`.

## 8. Limits

- Shared host, no CPU pinning, no simultaneous v1.1.0 A/B. Load moved `4.44 → 16.93` across the session.
- The nine clean reruns used the same binary as the four low-view runs but a later, busier window.
- Windows GUI stop/progress and the WebView dashboard were compiled for Windows GNU but not run on a Windows host in this session.
- Only the Ferrite 100-bot join/RSS figures were remeasured for 1.1.1. The other-server columns in the README comparison are the 2026-12-01 external-harness snapshot; a full 5-way rerun needs the external harness and a Pumpkin jar, neither of which is bundled.

