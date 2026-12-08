# Ferrite v1.1.4 (MC 26.3 / Proto 777) — Release Benchmark

Measured on **`v1.1.4`** (2026-12-08) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0 Edition 2024
`--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the **full 13-scenario matrix plus worldgen, status-listener and storage reruns**.
Every scenario is a fresh server, a 30-second walk after the last join, and one clean run in this
session. All 13 runs exited `0`, joined every bot and walked to the deadline. Raw logs:
[`raw/full/`](raw/full/); CSV: [`worldgen.csv`](worldgen.csv); machine-readable values:
[`metrics.json`](metrics.json).

> **Not a matched-load A/B.** The shared host's 1-minute load moved between `4.46` and
> `17.69` across the session (1.1.3, measured earlier the same day: `5.22–16.64`). Tail
> values, especially join `p99`, are host-sensitive and are published as measured rather than
> smoothed. The 1.1.3 deltas below are context, not a controlled A/B.

<p align="center">
  <img src="bench-overview.png" alt="Ferrite v1.1.4 overview cards: 800 bots view 10 at 32.76 ms, 1,000 bots at 1,224 MiB peak, 82.2 chunks/s worldgen" width="100%">
</p>

<sub>Figure 1. Release headline numbers. Overview chart rendered from [`metrics.json`](metrics.json).</sub>

## 1. Full bot matrix (13 scenarios)

### Latency

| Scenario | Bots | View | Join `p50` / `p90` / `p99` / max | Avg MSPT | MSPT `p50` / `p90` / `p99` / `p99.9` / max | Ticks >50 / >100 ms |
|---|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 100 | 2/10 | 3.79 / 5.94 / 9.89 / 12.72 ms | **0.595 ms** | 0.558 / 0.721 / 0.854 / 2.745 / 10.46 ms | 0 / 0 |
| 400 bots · superflat | 400 | 2/10 | 4.23 / 17.58 / 51.93 / 56.13 ms | **2.146 ms** | 1.528 / 1.984 / 11.240 / 24.971 / 58.58 ms | 1 / 0 |
| 100 bots · fixture · view 2 | 100 | 2/2 | 4.00 / 5.77 / 10.63 / 11.84 ms | **1.822 ms** | 1.165 / 3.389 / 10.220 / 15.014 / 17.32 ms | 0 / 0 |
| 400 bots · fixture · view 2 | 400 | 2/2 | 4.15 / 10.52 / 43.20 / 51.69 ms | **4.802 ms** | 3.689 / 8.441 / 15.357 / 19.290 / 27.27 ms | 0 / 0 |
| 400 bots · fixture · view 6 | 400 | 6/6 | 5.53 / 17.09 / 37.72 / 68.14 ms | **11.727 ms** | 10.685 / 16.471 / 34.796 / 39.996 / 64.26 ms | 1 / 0 |
| 800 bots · fixture · view 6 | 800 | 6/6 | 24.97 / 449.39 / 1,426.98 / 1,611.56 ms | **16.694 ms** | 16.252 / 24.076 / 33.978 / 40.639 / 42.80 ms | 0 / 0 |
| 400 bots · fixture · view 10 | 400 | 10/10 | 11.77 / 47.89 / 92.53 / 98.98 ms | **23.157 ms** | 21.708 / 33.341 / 46.477 / 70.568 / 76.10 ms | 4 / 0 |
| 800 bots · fixture · view 10 | 800 | 10/10 | 62.42 / 748.62 / 1,096.03 / 1,650.28 ms | **32.760 ms** | 31.667 / 45.448 / 61.099 / 67.995 / 79.06 ms | 31 / 0 |
| 200 bots · fixture · view 16 | 200 | 16/16 | 13.12 / 44.69 / 75.09 / 80.30 ms | **17.070 ms** | 15.649 / 24.120 / 34.180 / 44.955 / 50.45 ms | 1 / 0 |
| 1,000 bots · fixture · view 2 | 1000 | 2/2 | 15.58 / 450.08 / 708.76 / 806.02 ms | **9.748 ms** | 8.505 / 15.474 / 29.747 / 41.980 / 60.34 ms | 1 / 0 |
| 400 bots · 1 ms join storm · view 2 | 400 | 2/2 | 6.58 / 25.08 / 79.30 / 84.83 ms | **4.952 ms** | 3.679 / 9.874 / 18.879 / 22.257 / 54.75 ms | 1 / 0 |
| 800 bots · still · view 6 | 800 | 6/6 | 6.63 / 21.68 / 45.03 / 57.88 ms | **9.367 ms** | 8.121 / 13.486 / 26.203 / 36.477 / 48.55 ms | 0 / 0 |
| 400 bots · forceload ×10 · view 6 | 400 | 6/6 | 5.13 / 20.25 / 45.49 / 58.24 ms | **11.756 ms** | 10.713 / 16.659 / 31.004 / 37.856 / 53.45 ms | 1 / 0 |

<p align="center">
  <img src="latency-tail.png" alt="Average, p99 and p99.9 tick time for all 13 scenarios on a log scale; 800 view 10 averages 32.76 ms with a 68.0 ms p99.9" width="100%">
</p>

<sub>Figure 2. All 13 scenarios on one log scale. The dashed line is the 50 ms tick budget; `p99.9` is the amber triangle.</sub>

`Ticks >50 / >100 ms` counts region-tick samples over the 50 ms budget and the 100 ms stall
threshold; `p99.9` is the 99.9th percentile of the same samples.

### Memory, CPU and network

| Scenario | End / **peak** RSS | RSS growth | CPU | CPU time | CPU / bot | Received | Per-bot rate | Cache hit | Threads |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 134.8 / **139.0** MiB | 37.9 MiB | 38.5% | 11.6 s | 0.10 s | 65.72 MiB | 22.3 KiB/s | 99.2% | 85 |
| 400 bots · superflat | 339.3 / **358.3** MiB | 243.7 MiB | 374.6% | 115.5 s | 0.30 s | 1,011.19 MiB | 84.0 KiB/s | 99.7% | 185 |
| 100 bots · fixture · view 2 | 194.4 / **194.4** MiB | 69.9 MiB | 50.8% | 15.3 s | 0.20 s | 104.18 MiB | 35.3 KiB/s | 98.6% | 88 |
| 400 bots · fixture · view 2 | 455.7 / **479.5** MiB | 318.7 MiB | 353.9% | 113.3 s | 0.30 s | 1,119.18 MiB | 89.5 KiB/s | 99.6% | 178 |
| 400 bots · fixture · view 6 | 630.2 / **673.2** MiB | 479.7 MiB | 453.2% | 145.2 s | 0.40 s | 1,610.88 MiB | 128.9 KiB/s | 99.7% | 156 |
| 800 bots · fixture · view 6 | 983.7 / **1,188.6** MiB | 836.7 MiB | 681.8% | 242.9 s | 0.30 s | 2,538.50 MiB | 91.3 KiB/s | 99.9% | 162 |
| 400 bots · fixture · view 10 | 694.0 / **719.6** MiB | 543.0 MiB | 652.2% | 208.8 s | 0.50 s | 2,286.95 MiB | 183.0 KiB/s | 99.8% | 163 |
| 800 bots · fixture · view 10 | 1,159.8 / **1,279.5** MiB | 1,016.0 MiB | 725.3% | 253.2 s | 0.30 s | 2,723.42 MiB | 99.9 KiB/s | 99.9% | 163 |
| 200 bots · fixture · view 16 | 522.3 / **526.2** MiB | 373.1 MiB | 334.5% | 103.9 s | 0.50 s | 1,202.59 MiB | 198.0 KiB/s | 99.7% | 114 |
| 1,000 bots · fixture · view 2 | 1,066.6 / **1,223.9** MiB | 935.2 MiB | 690.1% | 247.2 s | 0.20 s | 2,166.00 MiB | 62.0 KiB/s | 99.8% | 184 |
| 400 bots · 1 ms join storm · view 2 | 490.7 / **496.2** MiB | 358.0 MiB | 382.5% | 116.6 s | 0.30 s | 1,135.13 MiB | 95.3 KiB/s | 99.6% | 135 |
| 800 bots · still · view 6 | 579.0 / **818.0** MiB | 429.4 MiB | 240.1% | 81.8 s | 0.10 s | 873.22 MiB | 32.9 KiB/s | 99.8% | 100 |
| 400 bots · forceload ×10 · view 6 | 627.1 / **681.7** MiB | 480.1 MiB | 461.8% | 147.9 s | 0.40 s | 1,605.47 MiB | 128.4 KiB/s | 99.7% | 170 |

<p align="center">
  <img src="resources.png" alt="Peak RSS from 139 to 1,280 MiB and process CPU from 38% to 725% across the 13 scenarios" width="100%">
</p>

<sub>Figure 3. Peak RSS and process CPU for every scenario, sorted by peak memory. CPU is summed across all 12 vCPUs.</sub>

Peak RSS is `VmHWM`; end RSS is the final sample. RSS growth is end minus start and includes the
world cache built during the run, so it is not a leak measurement. CPU is process CPU across all
12 vCPUs (100% = one core). Threads are sampled at the end of the walk.

## 2. Delta vs v1.1.3 (all 13 scenarios)

| Scenario | Avg | `p99` | End RSS | Join `p50` | Join `p99` | Received |
|---|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | -1.3% | -22.5% | +3.1% | +2.7% | +72.2% | +0.0% |
| 400 bots · superflat | -0.9% | +3.0% | +5.0% | +9.0% | +51.6% | +0.1% |
| 100 bots · fixture · view 2 | -6.1% | -5.5% | +0.0% | +2.0% | +66.9% | -0.9% |
| 400 bots · fixture · view 2 | -1.5% | +0.7% | -3.7% | -2.5% | +5.8% | -0.6% |
| 400 bots · fixture · view 6 | +2.6% | +4.8% | +2.6% | +0.9% | -6.9% | +0.4% |
| 800 bots · fixture · view 6 | +3.3% | -6.3% | -6.1% | +24.2% | +43.0% | -4.5% |
| 400 bots · fixture · view 10 | +0.6% | -0.8% | +1.2% | +5.8% | -1.6% | -0.7% |
| 800 bots · fixture · view 10 | +4.9% | +5.6% | +1.7% | -9.3% | -10.3% | +0.2% |
| 200 bots · fixture · view 16 | +1.2% | +6.5% | +1.2% | +12.3% | +11.9% | +1.5% |
| 1,000 bots · fixture · view 2 | +4.0% | +9.5% | -3.2% | -21.4% | -44.8% | +1.0% |
| 400 bots · 1 ms join storm · view 2 | +1.5% | +13.5% | +8.6% | -2.3% | +24.3% | -0.5% |
| 800 bots · still · view 6 | +6.6% | +10.3% | +5.7% | +3.1% | +4.3% | -0.3% |
| 400 bots · forceload ×10 · view 6 | -0.4% | -7.1% | -7.2% | -8.0% | +5.3% | -1.3% |

<p align="center">
  <img src="delta-v113.png" alt="Diverging bars of average and p99 tick-time change vs v1.1.3 for all 13 scenarios; 100 superflat p99 drops 22.5%, 400 join storm p99 rises 13.5%" width="100%">
</p>

<sub>Figure 4. Every 1.1.3 delta in one view. Green is faster, red is slower; both directions are kept visible.</sub>

**The tick-time result is mixed.** Five scenarios improved their average
(`100 superflat` `-1.3%`,
`400 superflat` `-0.9%`,
`100 fixture v2` `-6.1%`,
`400 fixture v2` `-1.5%`,
`forceload` `-0.4%`) and eight were slower, with the
largest average regression at `800 still`
(`+6.6%`) and `800 view 10`
(`+4.9%`). `p99` improved on five rows, including
`100 superflat` (`1.102 → 0.854 ms`), `800 view 6`
(`36.273 → 33.978 ms`) and `forceload` (`33.379 → 31.004 ms`),
and worsened on seven, including `400 join storm`
(`16.632 → 18.879 ms`).

**Peak memory fell on the largest runs.** `800 view 10` peaked at
`1,279.5 MiB` (was `1,325.0`, `-3.4%`),
`1,000 view 2` at `1,223.9 MiB` (was `1,248.7`,
`-2.0%`) and `800 view 6` at
`1,188.6 MiB` (was `1,294.5`, `-8.2%`).

**Join tails moved in both directions.** The `1,000`-bot join `p99` fell
`1,284.39 → 708.76 ms` (`-44.8%`) and
`800 view 10` fell `1,222.49 → 1,096.03 ms`
(`-10.3%`), while `800 view 6` rose
`998.04 → 1,426.98 ms` (`+43.0%`). Join latency is
dominated by the staggered login burst and the in-process bot CPU, not by tick time; it is
reported separately and no matched-load speedup is claimed.

### Release progression

<p align="center">
  <img src="bench-version-delta.png" alt="Tick time across v0.5.0 through v1.1.4 for 800 bots view 10, 1,000 bots view 2 and 100 bots superflat" width="100%">
</p>

<sub>Figure 5. Nine releases on the same shared host. Each point is the published median; the final point is this rerun.</sub>

800/view 10 has fallen from `58.50 ms` at v0.5.0 to `32.76 ms` here, with the
largest single drop between v1.0.6 and v1.0.9 (`46.43 → 32.30 ms`). The 1,000-bot line has stayed
in the `8.7–10.6 ms` band across the same releases, and 100-bot superflat remains sub-millisecond.
The 1.1.4 point is slightly above 1.1.3 on the two crowded fixtures and slightly below on
superflat; these points were collected on the same shared host but months apart, so treat the
direction as the signal, not the exact spacing between two arbitrary releases.

## 3. Tick-stage breakdown (400 bots · fixture · view 6)

`701` region ticks. Self time, sorted; share is of the sum of the 12
retained top-level scopes (`8,258.1 ms`).

| Scope | Self ms | Calls | µs/call | Share |
|---|---:|---:|---:|---:|
| `region-tick/entities` | 2,196.1 | 701 | 3,132.9 | 26.6% |
| `region-tick/track-entities` | 2,102.3 | 701 | 2,999.0 | 25.5% |
| `global-tick/entity-tracking` | 1,332.7 | 701 | 1,901.1 | 16.1% |
| `region-tick/gravity-redstone` | 944.9 | 701 | 1,347.9 | 11.4% |
| `region-tick/buttons-and-block-updates` | 565.1 | 701 | 806.2 | 6.8% |
| `region-tick/players` | 437.1 | 701 | 623.5 | 5.3% |
| `region-tick/finish` | 382.5 | 701 | 545.7 | 4.6% |
| `region-fluids/advance` | 176.9 | 701 | 252.3 | 2.1% |
| `region-tick/containers` | 93.1 | 701 | 132.8 | 1.1% |
| `region-tick/hoppers` | 19.2 | 701 | 27.4 | 0.2% |
| `region-tick/vaults` | 6.6 | 701 | 9.4 | 0.1% |
| `region-fluids/updates` | 1.5 | 701 | 2.2 | 0.0% |

<p align="center">
  <img src="tick-stages.png" alt="Horizontal bars of region-tick self time; entities and track-entities each take about a quarter of scoped self time" width="100%">
</p>

<sub>Figure 6. Tick-stage self time for 400 bots, fixture, view 6. The two entity stages dominate the scoped total.</sub>

Entity ticking/tracking, redstone/gravity and block updates remain dominant. This release does not
change those stages; the prefetch work is in the join/chunk-delivery path.

## 4. Pure-Rust worldgen (`worldgen_bench`, 256 chunks × 5 reps)

| Threads | Median chunks/s | Min–Max | Speedup | Efficiency | `p50` ms | `p99` ms |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | **15.2** | 11.4–15.2 | 1.00× | 100.0% | 63.33 | 97.28 |
| 2 | **28.7** | 28.5–28.8 | 1.89× | 94.7% | 66.38 | 106.95 |
| 3 | **40.0** | 39.7–44.0 | 2.64× | 87.9% | 71.43 | 116.96 |
| 4 | **50.6** | 49.8–51.4 | 3.34× | 83.4% | 74.73 | 128.79 |
| 5 | **60.1** | 53.3–61.5 | 3.96× | 79.2% | 79.13 | 143.87 |
| 6 | **64.3** | 60.9–65.4 | 4.23× | 70.6% | 90.50 | 146.46 |
| 7 | **70.0** | 66.0–73.8 | 4.61× | 65.9% | 96.83 | 156.43 |
| 8 | **74.8** | 73.6–75.6 | 4.93× | 61.6% | 103.37 | 167.03 |
| 9 | **78.0** | 76.2–78.9 | 5.14× | 57.1% | 107.17 | 187.70 |
| 10 | **81.0** | 78.8–82.0 | 5.33× | 53.3% | 111.37 | 240.56 |
| 11 | **80.9** | 79.1–82.3 | 5.33× | 48.5% | 117.83 | 273.91 |
| 12 | **82.2** | 79.4–83.2 | 5.42× | 45.2% | 123.52 | 307.42 |

12-thread median is **`82.2 ch/s`** (`1.1.3`: `80.1`) on a busier window. Dimension
throughput (128 chunks × 3 reps):

| Dimension | `1T` | `4T` | **`12T`** | `12T` ms/chunk | `12T` `p99` ms |
|---|---:|---:|---:|---:|---:|
| **Overworld** | 14.6 ch/s | 45.6 ch/s | **76.3 ch/s** | 13.10 | 329.51 |
| **Nether** | 37.9 ch/s | 118.4 ch/s | **183.1 ch/s** | 5.46 | 167.24 |
| **End** | 308.7 ch/s | 967.1 ch/s | **1,376.6 ch/s** | 0.73 | 29.63 |

<p align="center">
  <img src="bench-worldgen.png" alt="Overworld thread scaling from 15.2 to 82.2 chunks/s and per-dimension throughput: Overworld 76.3, Nether 183.1, End 1,376.6 chunks/s" width="100%">
</p>

<sub>Figure 7. Overworld scaling with 1–12 threads and 12-thread throughput by dimension (log scale).</sub>

The movement from 1.1.3 (`80.1 / 73.8 / 182.4 / 1,399.7 ch/s`) is within the shared host's
run-to-run spread. No worldgen change was made in 1.1.4 and none is claimed.

## 5. Status listener (`status_load`, 2,000 connections)

| Pipeline | Requests/s | Elapsed | Mean |
|---|---:|---:|---:|
| Pipelined (handshake + status + ping in one write) | **10,413.5** | 0.192 s | 96.0 µs |
| Sequential | 8,412.5 | 0.238 s | 118.9 µs |

Pipelined / sequential = **1.24×**. The absolute
values are below 1.1.3's `11,885.1` / `8,916.6` on a busier window; no SLP change was made.

## 6. Storage & hot paths (`flush_bench`, 64 chunks)

| Benchmark | v1.1.4 |
|---|---:|
| Anvil 1-region serial, Zlib / LZ4 | `69.21 / 55.17 ms` |
| Anvil 4-region parallel, Zlib / LZ4 | `72.39 / 53.71 ms` |
| `.fworld` v3 LZ4 | full **`39.14 ms`** · incr `1.32 ms` · cold `0.21 ms` · decode `1.22 ms` · `751 KiB` |
| `.fworld` v3 Zlib | full **`65.53 ms`** · incr `2.07 ms` · cold `0.23 ms` · decode `2.41 ms` · `714 KiB` |
| `.fworld` v3 Gzip | full **`55.59 ms`** · incr `1.92 ms` · cold `0.23 ms` · decode `2.44 ms` · `715 KiB` |
| `.fworld` v3 None | full **`54.29 ms`** · incr `4.69 ms` · cold `2.42 ms` · decode `12.25 ms` · `8,646 KiB` |
| 200-player chunk fan-out (`SharedFrame`) | `69.33 ms` → **`0.35 ms`** (**196.7×**) |
| `1,000×` heightmaps (6 kinds) | `14.95 ms` (**15.0 µs/chunk**) |
| `50,000×` lazy DDA raycasts | `2.05 ms` (**41.0 ns/ray**) |

<p align="center">
  <img src="storage.png" alt="Full save times for Anvil and .fworld codecs, plus .fworld incremental, cold-load and decode times" width="100%">
</p>

<sub>Figure 8. Full-save comparison (Anvil vs .fworld) and the .fworld incremental/cold/decode paths. Cold load stays near 0.2 ms.</sub>

Single run per benchmark on a shared host; the movement from 1.1.3 (LZ4 full save `53.34 ms`,
Zlib `50.38 ms`, Gzip `36.24 ms`) is not attributed to a change.

## 7. Cross-server snapshot (100 bots)

| Metric | **Ferrite 1.1.4** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 |
|---|---:|---:|---:|---:|---:|
| 100-bot join `p50` | **`3.79 ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms |
| 100-bot peak `VmRSS` | **`139.0 MiB`** | 2,586 MiB | 2,527 MiB | 625 MiB | 2,095 MiB |

<p align="center">
  <img src="bench-servers.png" alt="Ferrite 1.1.4 joins in 3.79 ms and peaks at 139.0 MiB, versus Paper, Folia, Pumpkin and Vanilla" width="100%">
</p>

<sub>Figure 9. 100-bot join latency and peak RSS, log scale. Only the Ferrite column is rerun; the other four are the 2026-12-01 snapshot.</sub>

The Ferrite column is this 1.1.4 run. The other four columns are the published **2026-12-01**
external-harness snapshot; that harness is not bundled, so only the Ferrite side was rerun.

## 8. Extreme load

The same matrix viewed by server view distance and login pattern. All runs are 30-second walks
with every bot joined; the full per-scenario numbers are in section 1.

<p align="center">
  <img src="extreme-scaling.png" alt="Average and p99 MSPT from 200 bots at view 16 through 1,000 bots at view 2" width="100%">
</p>

<sub>Figure 10. Bot-count and server-view scaling. Every average stays below the 50 ms budget; the 1,000-bot run peaks at 29.7 ms p99.</sub>

<p align="center">
  <img src="extreme-views.png" alt="Tick cost at 400 and 800 bots for view 6 and 10, plus 200 bots at view 16" width="100%">
</p>

<sub>Figure 11. View-distance cost at fixed bot counts.</sub>

<p align="center">
  <img src="extreme-joins.png" alt="Join p50 and p99 for superflat baselines, a 400-bot 1 ms storm, 800 still bots and 1,000 bots at view 2" width="100%">
</p>

<sub>Figure 12. Login latency. The 1 ms storm keeps `p50` at 6.58 ms and `p99` at 79.3 ms; the 1,000-bot burst dominates `p99` at 709 ms.</sub>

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
target/release/examples/worldgen_bench docs/perf/v1.1.4/worldgen.csv
target/release/examples/flush_bench

python3 tools/bench_metrics_v1_1_4.py
python3 tools/bench_charts_v1_1_4.py
```

Common environment: `BOTS_WALK_SECS=30`, `BOTS_SEND_QUEUE_BYTES=16777216`; `ulimit -n 65535`.

## 10. Limits

- Shared host, no CPU pinning, no simultaneous 1.1.3/1.1.4 A/B; load moved `4.46 → 17.69`.
- One run per bot scenario. Raw logs and `metrics.json` are committed next to this report.
- The tick-time result is mixed and is not presented as a speedup. The prefetch change targets the
  join/chunk-delivery path; its effect is not isolated by this matrix.
- Join `p99` is dominated by the staggered login burst, not tick time; it is reported separately.
- The external five-way harness and Pumpkin jar are not bundled; only the Ferrite column was rerun.
- The Windows GUI was compiled but not run on a Windows host in this session.
