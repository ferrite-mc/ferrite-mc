# Ferrite v1.1.4 (MC 26.3 / Proto 777) — Release Benchmark

Measured on **`v1.1.4`** (2026-12-08) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0 Edition 2024
`--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the **full 13-scenario matrix plus worldgen, status-listener and storage reruns**.
Every scenario is a fresh server, a 30-second walk after the last join, and one clean run in this
session. This is the second 1.1.4 pass, taken in a lower-load window after a process cleanup; the
earlier contended matrix is kept at [`raw/full-contended/`](raw/full-contended/). All 13 runs
exited `0`, joined every bot and walked to the deadline. Raw logs:
[`raw/full/`](raw/full/); CSV: [`worldgen.csv`](worldgen.csv); machine-readable values:
[`metrics.json`](metrics.json).

> **Not a matched-load A/B.** The shared host's 1-minute load moved between `4.12` and
> `17.26` across the session (1.1.3, measured earlier the same day: `5.22–16.64`). Tail
> values, especially join `p99`, are host-sensitive and are published as measured rather than
> smoothed. The 1.1.3 deltas below are context, not a controlled A/B.

<p align="center">
  <img src="bench-overview.png" alt="Ferrite v1.1.4 overview cards: 800 bots view 10 at 30.63 ms, 1,000 bots at 1,385 MiB peak, 81.8 chunks/s worldgen" width="100%">
</p>

<sub>Figure 1. Release headline numbers. Overview chart rendered from [`metrics.json`](metrics.json).</sub>

## 1. Full bot matrix (13 scenarios)

### Latency

| Scenario | Bots | View | Join `p50` / `p90` / `p99` / max | Avg MSPT | MSPT `p50` / `p90` / `p99` / `p99.9` / max | Ticks >50 / >100 ms |
|---|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 100 | 2/10 | 3.81 / 5.37 / 8.31 / 10.87 ms | **0.597 ms** | 0.555 / 0.724 / 0.915 / 3.328 / 8.13 ms | 0 / 0 |
| 400 bots · superflat | 400 | 2/10 | 4.04 / 14.43 / 36.09 / 47.77 ms | **2.127 ms** | 1.538 / 2.067 / 10.322 / 18.492 / 51.34 ms | 1 / 0 |
| 100 bots · fixture · view 2 | 100 | 2/2 | 3.93 / 6.29 / 9.22 / 10.78 ms | **2.137 ms** | 1.391 / 3.825 / 11.224 / 16.461 / 16.63 ms | 0 / 0 |
| 400 bots · fixture · view 2 | 400 | 2/2 | 4.12 / 10.52 / 37.72 / 44.51 ms | **4.468 ms** | 3.468 / 7.003 / 15.667 / 23.067 / 28.88 ms | 0 / 0 |
| 400 bots · fixture · view 6 | 400 | 6/6 | 5.52 / 18.11 / 41.00 / 56.59 ms | **11.020 ms** | 9.771 / 15.471 / 34.392 / 45.604 / 63.78 ms | 1 / 0 |
| 800 bots · fixture · view 6 | 800 | 6/6 | 19.33 / 353.94 / 586.30 / 626.09 ms | **17.912 ms** | 16.737 / 25.734 / 39.533 / 52.876 / 55.95 ms | 3 / 0 |
| 400 bots · fixture · view 10 | 400 | 10/10 | 12.05 / 53.58 / 96.79 / 150.92 ms | **23.212 ms** | 22.061 / 33.785 / 46.510 / 57.700 / 64.79 ms | 5 / 0 |
| 800 bots · fixture · view 10 | 800 | 10/10 | 40.76 / 626.11 / 942.16 / 1,065.21 ms | **30.633 ms** | 29.774 / 42.241 / 54.501 / 58.693 / 63.45 ms | 22 / 0 |
| 200 bots · fixture · view 16 | 200 | 16/16 | 12.05 / 33.13 / 60.05 / 65.71 ms | **17.057 ms** | 15.756 / 24.454 / 37.315 / 46.771 / 54.39 ms | 1 / 0 |
| 1,000 bots · fixture · view 2 | 1000 | 2/2 | 14.33 / 677.83 / 1,051.67 / 1,271.75 ms | **9.213 ms** | 7.875 / 14.414 / 30.225 / 39.581 / 75.14 ms | 1 / 0 |
| 400 bots · 1 ms join storm · view 2 | 400 | 2/2 | 7.57 / 33.60 / 65.45 / 74.25 ms | **5.015 ms** | 3.691 / 9.774 / 18.150 / 27.137 / 57.26 ms | 1 / 0 |
| 800 bots · still · view 6 | 800 | 6/6 | 6.91 / 23.27 / 54.86 / 87.79 ms | **9.312 ms** | 8.062 / 13.418 / 24.252 / 28.355 / 32.44 ms | 0 / 0 |
| 400 bots · forceload ×10 · view 6 | 400 | 6/6 | 5.80 / 22.33 / 47.05 / 60.37 ms | **11.621 ms** | 10.252 / 17.068 / 33.629 / 40.421 / 58.08 ms | 1 / 0 |

<p align="center">
  <img src="latency-tail.png" alt="Average, p99 and p99.9 tick time for all 13 scenarios on a log scale; 800 view 10 averages 30.63 ms with a 58.7 ms p99.9" width="100%">
</p>

<sub>Figure 2. All 13 scenarios on one log scale. The dashed line is the 50 ms tick budget; `p99.9` is the amber triangle.</sub>

`Ticks >50 / >100 ms` counts region-tick samples over the 50 ms budget and the 100 ms stall
threshold; `p99.9` is the 99.9th percentile of the same samples.

### Memory, CPU and network

| Scenario | End / **peak** RSS | RSS growth | CPU | CPU time | CPU / bot | Received | Per-bot rate | Cache hit | Threads |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 128.7 / **137.9** MiB | 33.0 MiB | 40.9% | 12.3 s | 0.10 s | 65.70 MiB | 22.3 KiB/s | 99.2% | 87 |
| 400 bots · superflat | 338.5 / **343.3** MiB | 239.9 MiB | 376.9% | 116.2 s | 0.30 s | 1,011.16 MiB | 84.0 KiB/s | 99.7% | 151 |
| 100 bots · fixture · view 2 | 195.0 / **197.4** MiB | 64.4 MiB | 46.9% | 14.2 s | 0.10 s | 105.23 MiB | 35.7 KiB/s | 98.9% | 85 |
| 400 bots · fixture · view 2 | 470.0 / **492.5** MiB | 334.7 MiB | 386.7% | 123.8 s | 0.30 s | 1,122.68 MiB | 89.8 KiB/s | 99.7% | 145 |
| 400 bots · fixture · view 6 | 632.1 / **673.3** MiB | 479.3 MiB | 472.6% | 151.4 s | 0.40 s | 1,613.50 MiB | 129.1 KiB/s | 99.7% | 164 |
| 800 bots · fixture · view 6 | 1,048.7 / **1,245.5** MiB | 898.9 MiB | 713.4% | 245.2 s | 0.30 s | 2,838.87 MiB | 105.6 KiB/s | 99.8% | 147 |
| 400 bots · fixture · view 10 | 687.8 / **736.6** MiB | 533.1 MiB | 653.4% | 209.8 s | 0.50 s | 2,320.53 MiB | 185.1 KiB/s | 99.7% | 157 |
| 800 bots · fixture · view 10 | 1,033.0 / **1,149.8** MiB | 882.4 MiB | 717.5% | 251.6 s | 0.30 s | 2,656.41 MiB | 96.9 KiB/s | 99.8% | 186 |
| 200 bots · fixture · view 16 | 511.9 / **514.2** MiB | 366.9 MiB | 341.1% | 105.8 s | 0.50 s | 1,197.19 MiB | 197.7 KiB/s | 99.7% | 135 |
| 1,000 bots · fixture · view 2 | 1,206.2 / **1,385.1** MiB | 1,070.0 MiB | 689.0% | 246.2 s | 0.20 s | 2,298.57 MiB | 65.9 KiB/s | 99.8% | 175 |
| 400 bots · 1 ms join storm · view 2 | 459.1 / **487.1** MiB | 333.1 MiB | 389.2% | 118.4 s | 0.30 s | 1,137.08 MiB | 95.8 KiB/s | 99.6% | 120 |
| 800 bots · still · view 6 | 547.1 / **847.8** MiB | 397.7 MiB | 244.8% | 83.3 s | 0.10 s | 871.25 MiB | 32.8 KiB/s | 99.9% | 117 |
| 400 bots · forceload ×10 · view 6 | 656.5 / **690.5** MiB | 507.4 MiB | 489.1% | 156.7 s | 0.40 s | 1,621.61 MiB | 129.7 KiB/s | 99.7% | 182 |

<p align="center">
  <img src="resources.png" alt="Peak RSS from 138 to 1,150 MiB and process CPU from 41% to 718% across the 13 scenarios" width="100%">
</p>

<sub>Figure 3. Peak RSS and process CPU for every scenario, sorted by peak memory. CPU is summed across all 12 vCPUs.</sub>

Peak RSS is `VmHWM`; end RSS is the final sample. RSS growth is end minus start and includes the
world cache built during the run, so it is not a leak measurement. CPU is process CPU across all
12 vCPUs (100% = one core). Threads are sampled at the end of the walk.

## 2. Delta vs v1.1.3 (all 13 scenarios)

| Scenario | Avg | `p99` | End RSS | Join `p50` | Join `p99` | Received |
|---|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | -1.0% | -17.0% | -1.6% | +3.1% | +44.8% | +0.0% |
| 400 bots · superflat | -1.8% | -5.4% | +4.8% | +4.0% | +5.3% | +0.1% |
| 100 bots · fixture · view 2 | +10.2% | +3.8% | +0.3% | +0.2% | +44.8% | +0.0% |
| 400 bots · fixture · view 2 | -8.3% | +2.7% | -0.7% | -3.2% | -7.7% | -0.3% |
| 400 bots · fixture · view 6 | -3.6% | +3.6% | +2.9% | +0.9% | +1.2% | +0.5% |
| 800 bots · fixture · view 6 | +10.9% | +9.0% | +0.1% | -3.9% | -41.3% | +10.6% |
| 400 bots · fixture · view 10 | +0.8% | -0.8% | +0.3% | +8.4% | +3.0% | +0.4% |
| 800 bots · fixture · view 10 | -2.0% | -5.8% | -9.4% | -40.8% | -22.9% | -2.8% |
| 200 bots · fixture · view 16 | +1.1% | +16.3% | -0.8% | +3.2% | -10.5% | +1.4% |
| 1,000 bots · fixture · view 2 | -1.7% | +11.3% | +9.5% | -27.7% | -18.1% | +7.5% |
| 400 bots · 1 ms join storm · view 2 | +2.8% | +9.1% | +1.6% | +12.4% | +2.6% | -0.0% |
| 800 bots · still · view 6 | +6.0% | +2.1% | -0.1% | +7.4% | +27.0% | -0.5% |
| 400 bots · forceload ×10 · view 6 | -1.5% | +0.7% | -2.8% | +4.0% | +8.9% | -0.3% |

<p align="center">
  <img src="delta-v113.png" alt="Diverging bars of average and p99 tick-time change vs v1.1.3 for all 13 scenarios, with improvements and regressions in both directions" width="100%">
</p>

<sub>Figure 4. Every 1.1.3 delta in one view. Green is faster, red is slower; both directions are kept visible.</sub>

**The tick-time result is mixed.** 7 scenarios improved their average
(400 fixture v2 `-8.3%`, 400 fixture v6 `-3.6%`, 800 fixture v10 `-2.0%`, 400 superflat `-1.8%`) and 6 were slower, led by
800 fixture v6 `+10.9%`, 100 fixture v2 `+10.2%`. `p99` improved on 4 rows
(100 superflat (`1.102 → 0.915 ms`), 800 fixture v10 (`57.850 → 54.501 ms`), 400 superflat (`10.908 → 10.322 ms`)) and worsened on 9, including
200 fixture v16 (`32.091 → 37.315 ms`), 1,000 fixture v2 (`27.166 → 30.225 ms`).

**Peak memory moved on the largest runs.** `800 view 10` `1,149.8 MiB` (was `1,325.0`, `-13.2%`), `1,000 view 2` `1,385.1 MiB` (was `1,248.7`, `+10.9%`), `800 view 6` `1,245.5 MiB` (was `1,294.5`, `-3.8%`).

**Join tails fell on all three crowded fixtures.** `1,000-bot` `1,284.39 → 1,051.67 ms` (`-18.1%`), `800 view 10` `1,222.49 → 942.16 ms` (`-22.9%`), `800 view 6` `998.04 → 586.30 ms` (`-41.3%`). Join latency is
dominated by the staggered login burst and the in-process bot CPU, not by tick time; it is
reported separately and no matched-load speedup is claimed.

### Release progression

<p align="center">
  <img src="bench-version-delta.png" alt="Tick time across v0.5.0 through v1.1.4 for 800 bots view 10, 1,000 bots view 2 and 100 bots superflat" width="100%">
</p>

<sub>Figure 5. Nine releases on the same shared host. Each point is the published median; the final point is this rerun.</sub>

800/view 10 has fallen from `58.50 ms` at v0.5.0 to `30.63 ms` here, with the
largest single drop between v1.0.6 and v1.0.9 (`46.43 → 32.30 ms`). The 1,000-bot line has stayed
in the `8.7–10.6 ms` band across the same releases, and 100-bot superflat remains sub-millisecond.
All three 1.1.4 points are at or below 1.1.3 in this rerun. These points were collected on the same shared host but months apart, so treat the
direction as the signal, not the exact spacing between two arbitrary releases.

## 3. Tick-stage breakdown (400 bots · fixture · view 6)

`701` region ticks. Self time, sorted; share is of the sum of the 12
retained top-level scopes (`7,867.3 ms`).

| Scope | Self ms | Calls | µs/call | Share |
|---|---:|---:|---:|---:|
| `region-tick/entities` | 2,073.7 | 701 | 2,958.2 | 26.4% |
| `region-tick/track-entities` | 1,861.6 | 701 | 2,655.7 | 23.7% |
| `global-tick/entity-tracking` | 1,347.2 | 701 | 1,921.9 | 17.1% |
| `region-tick/gravity-redstone` | 955.6 | 701 | 1,363.2 | 12.1% |
| `region-tick/buttons-and-block-updates` | 542.1 | 701 | 773.3 | 6.9% |
| `region-tick/players` | 442.6 | 701 | 631.4 | 5.6% |
| `region-tick/finish` | 373.4 | 701 | 532.7 | 4.7% |
| `region-fluids/advance` | 155.3 | 701 | 221.5 | 2.0% |
| `region-tick/containers` | 92.7 | 701 | 132.2 | 1.2% |
| `region-tick/hoppers` | 13.8 | 701 | 19.7 | 0.2% |
| `region-tick/vaults` | 7.7 | 701 | 11.0 | 0.1% |
| `region-fluids/updates` | 1.6 | 701 | 2.3 | 0.0% |

<p align="center">
  <img src="tick-stages.png" alt="Horizontal bars of region-tick self time; entities and track-entities each take about a quarter of scoped self time" width="100%">
</p>

<sub>Figure 6. Tick-stage self time for 400 bots, fixture, view 6. The two entity stages dominate the scoped total.</sub>

Entity ticking/tracking, redstone/gravity and block updates remain dominant. This release does not
change those stages; the prefetch work is in the join/chunk-delivery path.

## 4. Pure-Rust worldgen (`worldgen_bench`, 256 chunks × 5 reps)

| Threads | Median chunks/s | Min–Max | Speedup | Efficiency | `p50` ms | `p99` ms |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | **15.1** | 11.7–15.3 | 1.00× | 100.0% | 63.44 | 100.33 |
| 2 | **28.5** | 27.9–29.1 | 1.89× | 94.6% | 67.30 | 109.92 |
| 3 | **40.4** | 39.9–41.1 | 2.68× | 89.4% | 69.95 | 119.37 |
| 4 | **52.7** | 51.4–57.0 | 3.50× | 87.4% | 71.20 | 120.91 |
| 5 | **60.2** | 53.3–62.5 | 4.00× | 79.9% | 77.78 | 142.97 |
| 6 | **64.7** | 61.5–65.5 | 4.29× | 71.6% | 90.88 | 146.99 |
| 7 | **67.3** | 65.9–69.1 | 4.47× | 63.9% | 99.89 | 156.21 |
| 8 | **73.3** | 71.7–74.2 | 4.86× | 60.8% | 104.27 | 170.06 |
| 9 | **79.8** | 74.3–81.1 | 5.30× | 58.9% | 105.12 | 179.38 |
| 10 | **80.3** | 78.3–85.6 | 5.33× | 53.3% | 111.40 | 226.74 |
| 11 | **81.6** | 80.0–82.0 | 5.42× | 49.3% | 117.76 | 270.73 |
| 12 | **81.8** | 80.2–83.0 | 5.43× | 45.3% | 121.94 | 311.40 |

12-thread median is **`81.8 ch/s`** (`1.1.3`: `80.1`) on a busier window. Dimension
throughput (128 chunks × 3 reps):

| Dimension | `1T` | `4T` | **`12T`** | `12T` ms/chunk | `12T` `p99` ms |
|---|---:|---:|---:|---:|---:|
| **Overworld** | 14.4 ch/s | 49.3 ch/s | **75.6 ch/s** | 13.22 | 318.31 |
| **Nether** | 40.9 ch/s | 141.1 ch/s | **203.9 ch/s** | 4.90 | 149.94 |
| **End** | 293.9 ch/s | 1,099.0 ch/s | **1,300.5 ch/s** | 0.77 | 29.57 |

<p align="center">
  <img src="bench-worldgen.png" alt="Overworld thread scaling from 15.1 to 81.8 chunks/s and per-dimension throughput: Overworld 75.6, Nether 203.9, End 1,300.5 chunks/s" width="100%">
</p>

<sub>Figure 7. Overworld scaling with 1–12 threads and 12-thread throughput by dimension (log scale).</sub>

The movement from 1.1.3 (`80.1 / 73.8 / 182.4 / 1,399.7 ch/s`) is within the shared host's
run-to-run spread. No worldgen change was made in 1.1.4 and none is claimed.

## 5. Status listener (`status_load`, 2,000 connections)

| Pipeline | Requests/s | Elapsed | Mean |
|---|---:|---:|---:|
| Pipelined (handshake + status + ping in one write) | **10,937.0** | 0.183 s | 91.4 µs |
| Sequential | 8,628.6 | 0.232 s | 115.9 µs |

Pipelined / sequential = **1.27×**. The absolute
values are below 1.1.3's `11,885.1` / `8,916.6` on a busier window; no SLP change was made.

## 6. Storage & hot paths (`flush_bench`, 64 chunks)

| Benchmark | v1.1.4 |
|---|---:|
| Anvil 1-region serial, Zlib / LZ4 | `64.97 / 57.74 ms` |
| Anvil 4-region parallel, Zlib / LZ4 | `61.14 / 55.07 ms` |
| `.fworld` v3 LZ4 | full **`54.86 ms`** · incr `1.36 ms` · cold `0.20 ms` · decode `1.19 ms` · `751 KiB` |
| `.fworld` v3 Zlib | full **`56.03 ms`** · incr `2.14 ms` · cold `0.22 ms` · decode `2.30 ms` · `714 KiB` |
| `.fworld` v3 Gzip | full **`51.76 ms`** · incr `2.44 ms` · cold `0.19 ms` · decode `3.69 ms` · `715 KiB` |
| `.fworld` v3 None | full **`40.53 ms`** · incr `4.72 ms` · cold `2.27 ms` · decode `10.27 ms` · `8,646 KiB` |
| 200-player chunk fan-out (`SharedFrame`) | `70.88 ms` → **`0.36 ms`** (**194.7×**) |
| `1,000×` heightmaps (6 kinds) | `15.03 ms` (**15.0 µs/chunk**) |
| `50,000×` lazy DDA raycasts | `2.45 ms` (**49.0 ns/ray**) |

<p align="center">
  <img src="storage.png" alt="Full save times for Anvil and .fworld codecs, plus .fworld incremental, cold-load and decode times" width="100%">
</p>

<sub>Figure 8. Full-save comparison (Anvil vs .fworld) and the .fworld incremental/cold/decode paths. Cold load stays near 0.2 ms.</sub>

Single run per benchmark on a shared host; the movement from 1.1.3 (LZ4 full save `53.34 ms`,
Zlib `50.38 ms`, Gzip `36.24 ms`) is not attributed to a change.

## 7. Cross-server snapshot (100 bots)

| Metric | **Ferrite 1.1.4** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 |
|---|---:|---:|---:|---:|---:|
| 100-bot join `p50` | **`3.81 ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms |
| 100-bot peak `VmRSS` | **`137.9 MiB`** | 2,586 MiB | 2,527 MiB | 625 MiB | 2,095 MiB |

<p align="center">
  <img src="bench-servers.png" alt="Ferrite 1.1.4 joins in 3.81 ms and peaks at 137.9 MiB, versus Paper, Folia, Pumpkin and Vanilla" width="100%">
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

<sub>Figure 10. Bot-count and server-view scaling. Every average stays below the 50 ms budget; the 1,000-bot run peaks at 30.2 ms p99.</sub>

<p align="center">
  <img src="extreme-views.png" alt="Tick cost at 400 and 800 bots for view 6 and 10, plus 200 bots at view 16" width="100%">
</p>

<sub>Figure 11. View-distance cost at fixed bot counts.</sub>

<p align="center">
  <img src="extreme-joins.png" alt="Join p50 and p99 for superflat baselines, a 400-bot 1 ms storm, 800 still bots and 1,000 bots at view 2" width="100%">
</p>

<sub>Figure 12. Login latency. The 1 ms storm keeps `p50` at 7.57 ms and `p99` at 65.4 ms; the 1,000-bot burst dominates `p99` at 1,052 ms.</sub>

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

- Shared host, no CPU pinning, no simultaneous 1.1.3/1.1.4 A/B; load moved `4.12 → 17.26`.
- One run per bot scenario. Raw logs and `metrics.json` are committed next to this report.
- The earlier 1.1.4 pass, taken while other host tenants were busier, is archived at
  [`raw/full-contended/`](raw/full-contended/) and is not the source of these values.
- The tick-time result is mixed and is not presented as a speedup. The prefetch change targets the
  join/chunk-delivery path; its effect is not isolated by this matrix.
- Join `p99` is dominated by the staggered login burst, not tick time; it is reported separately.
- The external five-way harness and Pumpkin jar are not bundled; only the Ferrite column was rerun.
- The Windows GUI was compiled but not run on a Windows host in this session.
