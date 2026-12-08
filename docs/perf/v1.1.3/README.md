# Ferrite v1.1.3 (MC 26.3 / Proto 777) — Release Benchmark

Measured on **`v1.1.3`** (2026-12-08) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0 Edition 2024
`--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the **full 13-scenario matrix plus the worldgen, status-listener and storage reruns**.
Every scenario is a fresh server, a 30-second walk after the last join, and one clean run in this
session. Raw logs: [`raw/full/`](raw/full/); CSV: [`worldgen.csv`](worldgen.csv);
machine-readable values: [`metrics.json`](metrics.json).

> **Not a matched-load A/B.** The shared host's 1-minute load moved between `5.22` and `16.64`
> across the session (1.1.2, measured earlier the same day: `5.08–14.90`). All 13 runs joined every
> bot and walked to the deadline. Tail values, especially join `p99` and `p99.9`, are host-sensitive
> and are published as measured rather than smoothed. The 1.1.2 deltas below are context, not a
> controlled A/B.

<p align="center">
  <img src="bench-overview.png" alt="Ferrite v1.1.3 overview cards: 800 bots view 10 at 31.24 ms, 1,000 bots at 1,249 MiB peak, 80.1 chunks/s worldgen" width="100%">
</p>

<sub>Figure 1. Release headline numbers. Overview chart rendered from [`metrics.json`](metrics.json).</sub>

## 1. Full bot matrix (13 scenarios)

### Latency

| Scenario | Bots | View | Join `p50` / `p90` / `p99` / max | Avg MSPT | MSPT `p50` / `p90` / `p99` / `p99.9` / max | Ticks >50 / >100 ms |
|---|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 100 | 2/10 | 3.69 / 4.92 / 5.74 / 6.31 ms | **0.603 ms** | 0.560 / 0.714 / 1.102 / 2.324 / 9.35 ms | 0 / 0 |
| 400 bots · superflat | 400 | 2/10 | 3.88 / 17.12 / 34.26 / 51.25 ms | **2.166 ms** | 1.568 / 2.063 / 10.908 / 17.979 / 50.80 ms | 1 / 0 |
| 100 bots · fixture · view 2 | 100 | 2/2 | 3.92 / 5.04 / 6.37 / 6.82 ms | **1.940 ms** | 1.260 / 3.710 / 10.810 / 16.126 / 19.40 ms | 0 / 0 |
| 400 bots · fixture · view 2 | 400 | 2/2 | 4.26 / 11.29 / 40.84 / 48.98 ms | **4.873 ms** | 3.737 / 9.145 / 15.255 / 19.684 / 25.73 ms | 0 / 0 |
| 400 bots · fixture · view 6 | 400 | 6/6 | 5.48 / 20.39 / 40.50 / 53.09 ms | **11.434 ms** | 10.174 / 15.908 / 33.208 / 38.030 / 58.28 ms | 1 / 0 |
| 800 bots · fixture · view 6 | 800 | 6/6 | 20.11 / 650.04 / 998.04 / 1,406.80 ms | **16.154 ms** | 15.277 / 22.498 / 36.273 / 50.984 / 68.53 ms | 2 / 0 |
| 400 bots · fixture · view 10 | 400 | 10/10 | 11.12 / 54.20 / 94.00 / 105.29 ms | **23.027 ms** | 21.860 / 32.504 / 46.868 / 62.343 / 62.34 ms | 6 / 0 |
| 800 bots · fixture · view 10 | 800 | 10/10 | 68.80 / 573.50 / 1,222.49 / 1,461.96 ms | **31.244 ms** | 30.353 / 43.152 / 57.850 / 72.625 / 84.72 ms | 27 / 0 |
| 200 bots · fixture · view 16 | 200 | 16/16 | 11.68 / 35.71 / 67.08 / 69.48 ms | **16.874 ms** | 15.665 / 24.288 / 32.091 / 52.281 / 54.79 ms | 2 / 0 |
| 1,000 bots · fixture · view 2 | 1,000 | 2/2 | 19.83 / 663.37 / 1,284.39 / 1,603.52 ms | **9.376 ms** | 8.017 / 14.924 / 27.166 / 52.915 / 71.32 ms | 2 / 0 |
| 400 bots · 1 ms join storm · view 2 | 400 | 2/2 | 6.74 / 24.41 / 63.79 / 66.02 ms | **4.878 ms** | 3.755 / 8.754 / 16.632 / 22.143 / 25.64 ms | 0 / 0 |
| 800 bots · still · view 6 | 800 | 6/6 | 6.43 / 20.18 / 43.18 / 65.09 ms | **8.784 ms** | 7.549 / 12.853 / 23.764 / 26.858 / 37.01 ms | 0 / 0 |
| 400 bots · forceload ×10 · view 6 | 400 | 6/6 | 5.57 / 20.10 / 43.19 / 49.89 ms | **11.799 ms** | 10.594 / 17.482 / 33.379 / 41.324 / 55.70 ms | 1 / 0 |

<p align="center">
  <img src="latency-tail.png" alt="Average, p99 and p99.9 tick time for all 13 scenarios on a log scale; 800 view 10 averages 31.24 ms with a 72.6 ms p99.9" width="100%">
</p>

<sub>Figure 2. All 13 scenarios on one log scale. The dashed line is the 50 ms tick budget; `p99.9` is the amber triangle.</sub>

`Ticks >50 / >100 ms` counts region-tick samples over the 50 ms budget and the 100 ms stall
threshold; `p99.9` is the 99.9th percentile of the same samples.

### Memory, CPU and network

| Scenario | End / **peak** RSS | RSS growth | CPU | CPU time | CPU / bot | Received | Per-bot rate | Cache hit | Threads |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | 130.8 / **139.9** MiB | 32.0 MiB | 40.4% | 12.2 s | 0.10 s | 65.72 MiB | 22.3 KiB/s | 99.2% | 89 |
| 400 bots · superflat | 323.0 / **330.6** MiB | 222.9 MiB | 365.5% | 112.7 s | 0.30 s | 1,011.04 MiB | 83.9 KiB/s | 99.8% | 130 |
| 100 bots · fixture · view 2 | 194.4 / **199.4** MiB | 63.6 MiB | 45.7% | 13.8 s | 0.10 s | 105.21 MiB | 35.6 KiB/s | 98.6% | 82 |
| 400 bots · fixture · view 2 | 473.2 / **497.1** MiB | 350.7 MiB | 375.9% | 120.4 s | 0.30 s | 1,126.59 MiB | 90.1 KiB/s | 99.7% | 161 |
| 400 bots · fixture · view 6 | 614.1 / **664.5** MiB | 468.9 MiB | 468.1% | 149.9 s | 0.40 s | 1,606.58 MiB | 128.4 KiB/s | 99.7% | 145 |
| 800 bots · fixture · view 6 | 1,047.8 / **1,294.5** MiB | 900.8 MiB | 700.7% | 246.1 s | 0.30 s | 2,621.44 MiB | 95.6 KiB/s | 99.9% | 189 |
| 400 bots · fixture · view 10 | 685.8 / **734.0** MiB | 525.7 MiB | 643.3% | 206.1 s | 0.50 s | 2,306.45 MiB | 184.3 KiB/s | 99.5% | 153 |
| 800 bots · fixture · view 10 | 1,140.5 / **1,325.0** MiB | 991.2 MiB | 703.7% | 248.9 s | 0.30 s | 2,754.61 MiB | 99.7 KiB/s | 99.9% | 166 |
| 200 bots · fixture · view 16 | 516.1 / **520.3** MiB | 364.8 MiB | 341.1% | 105.8 s | 0.50 s | 1,181.49 MiB | 195.0 KiB/s | 99.6% | 136 |
| 1,000 bots · fixture · view 2 | 1,102.0 / **1,248.7** MiB | 967.1 MiB | 669.9% | 242.3 s | 0.20 s | 2,167.43 MiB | 61.4 KiB/s | 99.8% | 155 |
| 400 bots · 1 ms join storm · view 2 | 451.8 / **473.8** MiB | 320.3 MiB | 401.6% | 122.3 s | 0.30 s | 1,138.94 MiB | 95.8 KiB/s | 99.7% | 115 |
| 800 bots · still · view 6 | 547.8 / **840.3** MiB | 393.4 MiB | 252.1% | 85.8 s | 0.10 s | 877.31 MiB | 33.0 KiB/s | 99.8% | 103 |
| 400 bots · forceload ×10 · view 6 | 675.5 / **722.8** MiB | 529.1 MiB | 458.0% | 146.7 s | 0.40 s | 1,627.56 MiB | 130.1 KiB/s | 99.8% | 193 |

<p align="center">
  <img src="resources.png" alt="Peak RSS from 140 to 1,325 MiB and process CPU from 40% to 704% across the 13 scenarios" width="100%">
</p>

<sub>Figure 3. Peak RSS and process CPU for every scenario, sorted by peak memory. CPU is summed across all 12 vCPUs.</sub>

Peak RSS is `VmHWM`; end RSS is the final sample. RSS growth is end minus start and includes the
world cache built during the run, so it is not a leak measurement. CPU is process CPU across all
12 vCPUs (100% = one core). Threads are sampled at the end of the walk. Forceload command timings
(10 cycles): `add 256 chunks` mean `1.15 ms`, p99 `1.77 ms`, max `3.44 ms`; `remove all` mean
`0.83 ms`, p99 `2.16 ms`, max `2.66 ms`.

## 2. Delta vs v1.1.2 (all 13 scenarios)

| Scenario | Avg | `p99` | End RSS | Join `p50` | Join `p99` | Received |
|---|---:|---:|---:|---:|---:|---:|
| 100 bots · superflat | +2.9% | +28.3% | -5.0% | +1.4% | -15.7% | +0.0% |
| 400 bots · superflat | +12.6% | +44.6% | -2.6% | -3.8% | -22.8% | -0.1% |
| 100 bots · fixture · view 2 | +4.3% | -6.2% | -4.3% | -1.2% | -9.9% | +0.9% |
| 400 bots · fixture · view 2 | +4.3% | -8.1% | -0.7% | +2.6% | +41.7% | +0.6% |
| 400 bots · fixture · view 6 | -0.2% | +1.3% | -4.2% | +0.7% | +2.8% | +0.0% |
| 800 bots · fixture · view 6 | -5.7% | +1.7% | +0.6% | +0.3% | +16.1% | -5.0% |
| 400 bots · fixture · view 10 | -1.9% | +2.5% | -4.1% | +5.5% | +16.1% | -0.3% |
| 800 bots · fixture · view 10 | **-5.2%** | **-6.6%** | -7.1% | +30.2% | -2.6% | -0.3% |
| 200 bots · fixture · view 16 | -2.9% | -12.5% | -0.1% | +9.2% | +49.0% | +0.1% |
| 1,000 bots · fixture · view 2 | **-2.9%** | **-18.8%** | -1.7% | +24.3% | +47.7% | -5.4% |
| 400 bots · 1 ms join storm · view 2 | +1.5% | -12.6% | -7.6% | +8.3% | -6.3% | +0.2% |
| 800 bots · still · view 6 | **-6.5%** | **-7.1%** | -11.2% | -0.5% | +11.1% | -0.6% |
| 400 bots · forceload ×10 · view 6 | +0.4% | +1.9% | +4.4% | +1.4% | +2.1% | +0.6% |

<p align="center">
  <img src="delta-v112.png" alt="Diverging bars of average and p99 tick-time change vs v1.1.2 for all 13 scenarios; 1,000 bots p99 drops 18.8%, 400 superflat p99 rises 44.6%" width="100%">
</p>

<sub>Figure 4. Every 1.1.2 delta in one view. Green is faster, red is slower; the small superflat regressions are kept visible.</sub>

The 800-bot view-10 average moved `32.963 → 31.244 ms` (`-5.2%`) and its `p99`
`61.936 → 57.850 ms` (`-6.6%`); the 1,000-bot `p99` moved `33.468 → 27.166 ms` (`-18.8%`) and
800 still `25.570 → 23.764 ms` (`-7.1%`). Those are the loads this release's tracking changes
target. The 400-bot superflat average rose `1.924 → 2.166 ms` and its `p99`
`7.542 → 10.908 ms`; the 100-bot `p99` rose `0.859 → 1.102 ms`. The later runs also saw a higher
1-minute load (`14–16.6`), and `p99.9` was worse on several rows (for example 1,000 bots
`44.784 → 52.915 ms`). **No matched-load speedup is claimed**: the small superflat change is
reported as measured and is not attributed to a change.

### Release progression

<p align="center">
  <img src="bench-version-delta.png" alt="Tick time across v0.5.0 through v1.1.3 for 800 bots view 10, 1,000 bots view 2 and 100 bots superflat" width="100%">
</p>

<sub>Figure 5. Eight releases on the same shared host. Each point is the published median; the final point is this rerun.</sub>

800/view 10 has fallen from `58.50 ms` at v0.5.0 to `31.24 ms` here, with the largest single drop
between v1.0.6 and v1.0.9 (`46.43 → 32.30 ms`). The 1,000-bot line has stayed in the `8.7–10.6 ms`
band across the same releases, and 100-bot superflat remains sub-millisecond. These points were
collected on the same shared host but months apart; treat the direction as the signal, not the
exact spacing between two arbitrary releases.

## 3. Tick-stage breakdown (400 bots · fixture · view 6)

`701` region ticks. Self time, sorted; share is of total scoped self time (only the 12 largest
top-level scopes are retained).

| Scope | Self ms | Calls | µs/call | Share |
|---|---:|---:|---:|---:|
| `region-tick/entities` | 2,150.2 | 701 | 3,067.3 | 26.4% |
| `region-tick/track-entities` | 1,985.6 | 701 | 2,832.5 | 24.4% |
| `global-tick/entity-tracking` | 1,365.9 | 701 | 1,948.5 | 16.8% |
| `region-tick/gravity-redstone` | 1,007.7 | 701 | 1,437.6 | 12.4% |
| `region-tick/buttons-and-block-updates` | 557.9 | 701 | 795.9 | 6.8% |
| `region-tick/players` | 448.8 | 701 | 640.3 | 5.5% |
| `region-tick/finish` | 365.2 | 701 | 521.0 | 4.5% |
| `region-fluids/advance` | 167.5 | 701 | 238.9 | 2.1% |
| `region-tick/containers` | 89.2 | 701 | 127.2 | 1.1% |
| `region-tick/vaults` | 6.8 | 701 | 9.7 | 0.1% |
| `region-tick/fire` | 2.7 | 701 | 3.8 | 0.0% |
| `region-fluids/updates` | 1.4 | 701 | 2.0 | 0.0% |

<p align="center">
  <img src="tick-stages.png" alt="Horizontal bars of region-tick self time; entities and track-entities each take about a quarter of scoped self time" width="100%">
</p>

<sub>Figure 6. Tick-stage self time for 400 bots, fixture, view 6. The two entity stages account for roughly half of the scoped total.</sub>

Entity ticking/tracking, redstone/gravity and block updates remain dominant. The 1.1.3 changes
trim per-tick bookkeeping inside those scopes (viewer index, remote chunk-set snapshots, static
observer scans, plate probes, publish buffers) rather than removing a whole stage.

## 4. Pure-Rust worldgen (`worldgen_bench`, 256 chunks × 5 reps)

| Threads | Median chunks/s | Min–Max | Speedup | Efficiency | `p50` ms | `p99` ms |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | **15.0** | 11.5–15.6 | 1.00× | 100.0% | 63.85 | 99.21 |
| 2 | **28.4** | 27.6–29.9 | 1.89× | 94.4% | 67.12 | 106.99 |
| 3 | **40.2** | 39.8–43.6 | 2.69× | 89.6% | 71.48 | 121.98 |
| 4 | **51.6** | 49.4–52.3 | 3.45× | 86.2% | 74.15 | 128.36 |
| 5 | **57.6** | 54.0–61.2 | 3.85× | 77.0% | 86.60 | 138.58 |
| 6 | **64.8** | 60.5–66.2 | 4.33× | 72.1% | 91.42 | 144.74 |
| 7 | **71.7** | 67.5–72.7 | 4.80× | 68.6% | 97.25 | 152.04 |
| 8 | **74.3** | 73.1–74.5 | 4.97× | 62.1% | 103.45 | 169.91 |
| 9 | **77.4** | 71.3–78.5 | 5.17× | 57.5% | 108.11 | 195.78 |
| 10 | **78.9** | 75.7–81.8 | 5.28× | 52.8% | 113.69 | 272.26 |
| 11 | **80.1** | 78.8–83.4 | 5.36× | 48.7% | 117.67 | 264.95 |
| 12 | **80.1** | 79.0–82.9 | 5.35× | 44.6% | 129.72 | 302.20 |

12-thread median is **`80.1 ch/s`** (`1.1.2`: `81.0`) on a busier window. Dimension throughput
(128 chunks × 3 reps):

| Dimension | `1T` | `4T` | **`12T`** | `12T` ms/chunk | `12T` `p99` ms |
|---|---:|---:|---:|---:|---:|
| **Overworld** | 14.7 ch/s | 47.8 ch/s | **73.8 ch/s** | 13.55 | 319.75 |
| **Nether** | 39.6 ch/s | 115.4 ch/s | **182.4 ch/s** | 5.48 | 159.17 |
| **End** | 288.6 ch/s | 998.6 ch/s | **1,399.7 ch/s** | 0.71 | 22.95 |

<p align="center">
  <img src="bench-worldgen.png" alt="Overworld thread scaling from 15 to 80 chunks/s and per-dimension throughput: Overworld 73.8, Nether 182.4, End 1,399.7 chunks/s" width="100%">
</p>

<sub>Figure 7. Overworld scaling with 1–12 threads and 12-thread throughput by dimension (log scale).</sub>

The 1.1.2 values were `77.2 / 208.3 / 1,398.8 ch/s`; the End is unchanged, the Overworld and
Nether moved down with host load. This run is not evidence of a worldgen change, and none was made.

## 5. Status listener (`status_load`, 2,000 sequential connections)

| Pipeline | Requests/s | Elapsed | Mean |
|---|---:|---:|---:|
| Pipelined (handshake + status + ping in one write) | **11,885.1** | 0.168 s | 84.1 µs |
| Sequential | 8,916.6 | 0.224 s | 112.2 µs |

Pipelined / sequential = **1.33×**. The absolute values are below 1.1.2's `12,239.4` / `9,864.3`
on the busier window; no SLP change was made in 1.1.3.

## 6. Storage & hot paths (`flush_bench`, 64 chunks)

| Benchmark | v1.1.3 |
|---|---:|
| Anvil 1-region serial, Zlib / LZ4 | `63.68 / 57.21 ms` |
| Anvil 4-region parallel, Zlib / LZ4 | `64.01 / 53.60 ms` |
| `.fworld` v3 LZ4 | full **`53.34 ms`** · incr `1.27 ms` · cold `0.21 ms` · decode `1.28 ms` · `751 KiB` |
| `.fworld` v3 Zlib | full **`50.38 ms`** · incr `2.41 ms` · cold `0.20 ms` · decode `2.39 ms` · `714 KiB` |
| `.fworld` v3 Gzip | full **`36.24 ms`** · incr `1.94 ms` · cold `0.22 ms` · decode `2.43 ms` · `715 KiB` |
| `.fworld` v3 None | full **`53.80 ms`** · incr `4.23 ms` · cold `2.07 ms` · decode `9.29 ms` · `8646 KiB` |
| 200-player chunk fan-out (`SharedFrame`) | `71.45 ms` → **`0.35 ms`** (**206.3×**) |
| `1,000×` heightmaps (6 kinds) | `16.55 ms` (**16.5 µs/chunk**) |
| `50,000×` lazy DDA raycasts | `2.10 ms` (**41.9 ns/ray**) |

<p align="center">
  <img src="storage.png" alt="Full save times for Anvil and .fworld codecs, plus .fworld incremental, cold-load and decode times" width="100%">
</p>

<sub>Figure 8. Full-save comparison (Anvil vs .fworld) and the .fworld incremental/cold/decode paths. Cold load stays near 0.2 ms.</sub>

Single run per benchmark on a shared host; the movement from 1.1.2 (LZ4 full save `88.75 ms`)
is not attributed to a change.

## 7. Cross-server snapshot (100 bots)

| Metric | **Ferrite 1.1.3** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 |
|---|---:|---:|---:|---:|---:|
| 100-bot join `p50` | **`3.69 ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms |
| 100-bot peak `VmRSS` | **`139.9 MiB`** | 2,586 MiB | 2,527 MiB | 625 MiB | 2,095 MiB |

<p align="center">
  <img src="bench-servers.png" alt="Ferrite 1.1.3 joins in 3.69 ms and peaks at 139.9 MiB, versus Paper, Folia, Pumpkin and Vanilla" width="100%">
</p>

<sub>Figure 9. 100-bot join latency and peak RSS, log scale. Only the Ferrite column is rerun; the other four are the 2026-12-01 snapshot.</sub>

The Ferrite column is this 1.1.3 run. The other four columns are the published **2026-12-01**
external-harness snapshot; that harness is not bundled, so only the Ferrite side was rerun.

## 8. Extreme load

The same matrix viewed by server view distance and login pattern. All runs are 30-second walks
with every bot joined; the full per-scenario numbers are in section 1.

<p align="center">
  <img src="extreme-scaling.png" alt="Average and p99 MSPT from 200 bots at view 16 through 1,000 bots at view 2" width="100%">
</p>

<sub>Figure 10. Bot-count and server-view scaling. Every average stays below the 50 ms budget; the 1,000-bot run peaks at 27.2 ms p99.</sub>

<p align="center">
  <img src="extreme-views.png" alt="Tick cost at 400 and 800 bots for view 6 and 10, plus 200 bots at view 16" width="100%">
</p>

<sub>Figure 11. View-distance cost at fixed bot counts.</sub>

<p align="center">
  <img src="extreme-joins.png" alt="Join p50 and p99 for superflat baselines, a 400-bot 1 ms storm, 800 still bots and 1,000 bots at view 2" width="100%">
</p>

<sub>Figure 12. Login latency. The 1 ms storm keeps `p50` at 6.74 ms and `p99` at 63.8 ms; the 1,000-bot burst dominates `p99` at 1,284 ms.</sub>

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
target/release/examples/worldgen_bench docs/perf/v1.1.3/worldgen.csv
target/release/examples/flush_bench

python3 tools/bench_charts_v1_1_3.py
```

Common environment: `BOTS_WALK_SECS=30`, `BOTS_SEND_QUEUE_BYTES=16777216`; `ulimit -n 65535`.

## 10. Limits

- Shared host, no CPU pinning, no simultaneous 1.1.2/1.1.3 A/B; load moved `5.22 → 16.64`.
- One run per bot scenario. Raw logs and `metrics.json` are committed next to this report.
- Join `p99` is dominated by the staggered login burst, not tick time; it is reported separately.
- The external five-way harness and Pumpkin jar are not bundled; only the Ferrite column was rerun.
- The Windows GUI was compiled but not run on a Windows host in this session.
- `p99.9` moved up on several scenarios while the host load was at its highest; no tail claim is
  made beyond the `p99` values called out above.
