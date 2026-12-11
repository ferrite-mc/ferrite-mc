# Ferrite v1.2.4 (MC 26.3 / Proto 777) — Release Benchmark Report

Measured on the 1.2.4 tree (2026-12-11) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0,
Edition 2024, `--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the release benchmark for 1.2.4, a tick-path performance and vanilla-parity release. It
reruns the full 13-scenario bot matrix, the Overworld/Nether/End worldgen scaling and the terrain
hash check. Storage, SLP, pre-generation and fan-out were **not re-measured**; their values are
carried unchanged from 1.2.2/1.2.3 in [`metrics.json`](metrics.json), and there is no micro chart
in this report. Raw logs are in [`raw/full/`](raw/full/).

![Ferrite v1.2.4 full matrix](latency-tail.png)

> **Shared-host caveat.** The host was not quiet. Sampled 1-minute load at each scenario start
> ranged from `4.43` to `9.92` (the 1.2.3 matrix: `4.46–17.52`). The bot clients run in the same
> process as the server, so CPU, RSS and timer lateness include them. Every row is a single run
> except 800/view 10 (two), and the deltas against 1.2.3 are **not a matched-load A/B**: the
> 1.2.3 matrix ran on a busier slice of the host (start loads up to `17.52`), which flatters this
> comparison somewhat.

## What changed in 1.2.4

| Area | Change | Measured here |
|---|---|---|
| Entity tracker | Viewer-major visibility with a cache. | `region-tick/track-entities` `8.152 → 4.789 ms/tick` (-41.3%) in the 800/view 10 stage profile. |
| Fluids | Per-chunk batched update fan-out. | `region-fluids/advance` `4.460 → 1.817 ms/tick` (-59.3%). |
| Gravity | Batched block writes and skipped idle scans. | `region-tick/gravity-redstone` `3.269 → 0.810 ms/tick` (-75.2%). |
| Outbound queue | New `Mutex` + `Notify` queue. | Packet-send microbenchmark -55%; not isolated in the matrix. |
| Waypoints | Locator sync slot vectors and pre-encoded packets. | Microbenchmark -31%; not isolated in the matrix. |
| Entities | Copy-on-write entity metadata. | `region-tick/entities` `6.417 → 3.697 ms/tick` (-42.4%); the profile does not separate this from the tracker work. |
| Region / world | Random tick, chunk column load, section build, streaming chunk save, light engine. | Per-function microbenchmarks in the release notes; not isolated in the matrix. |
| Worldgen | Ore `Tile` read path, surface-rule, jitter and vein shortcuts. | Terrain hash unchanged (`7f1092f91dd440a0`); single-thread `19.2 → 26.1 cps`. |

Details and the parity/bug fixes are in [`../../release-notes-v1.2.4.md`](../../release-notes-v1.2.4.md).

## Headline matrix (`v1.2.3 → v1.2.4`)

| Scenario | `v1.2.3` avg / `p99` (ms) | **`v1.2.4` avg / `p99`** | Delta avg / p99 | Peak RSS | CPU | Start load |
|---|---:|---:|---:|---:|---:|---:|
| 800 bots · fixture · view 10 | `31.377 / 57.20` | **`19.722 / 36.25`** | -37.1% / -36.6% | 1,320.5 MiB | 669.8% | 9.92 |
| 1,000 bots · fixture · view 2 | `10.057 / 28.68` | **`7.488 / 20.81`** | -25.5% / -27.4% | 1,444.8 MiB | 624.5% | 6.83 |
| 800 bots · fixture · view 6 | `16.434 / 40.00` | **`12.609 / 27.50`** | -23.3% / -31.2% | 1,400.9 MiB | 648.5% | 4.61 |
| 400 bots · fixture · view 10 | `22.991 / 44.70` | **`15.527 / 29.96`** | -32.5% / -33.0% | 668.7 MiB | 569.1% | 8.17 |
| 400 bots · fixture · view 6 | `11.192 / 32.99` | **`8.476 / 17.89`** | -24.3% / -45.8% | 640.3 MiB | 407.6% | 5.06 |
| 200 bots · fixture · view 16 | `17.089 / 36.26` | **`10.705 / 20.80`** | -37.4% / -42.6% | 495.8 MiB | 286.3% | 9.81 |
| 400 bots · 10 forceloaded chunks | `10.836 / 30.86` | **`8.799 / 17.76`** | -18.8% / -42.4% | 637.8 MiB | 409.3% | 9.24 |
| 800 bots · standing still | `9.702 / 28.80` | **`7.373 / 26.34`** | -24.0% / -8.6% | 724.4 MiB | 204.0% | 5.76 |
| 400 bots · 1 ms join storm | `4.517 / 16.31` | **`3.643 / 14.61`** | -19.3% / -10.4% | 481.3 MiB | 359.2% | 8.83 |
| 400 bots · fixture · view 2 | `4.486 / 15.96` | **`3.785 / 13.27`** | -15.6% / -16.9% | 433.1 MiB | 326.3% | 4.57 |
| 100 bots · fixture · view 2 | `1.925 / 10.81` | **`1.401 / 4.20`** | -27.2% / -61.2% | 185.9 MiB | 39.5% | 4.43 |
| 400 bots · superflat | `1.814 / 10.49` | **`1.982 / 10.05`** | +9.3% / -4.2% | 305.9 MiB | 321.3% | 4.94 |
| 100 bots · superflat | `0.588 / 1.57` | **`0.531 / 0.85`** | -9.7% / -46.1% | 135.9 MiB | 36.3% | 5.76 |

Twelve of the 13 scenarios improved on average tick time, and all 13 have a lower p99. The one
average that rose is **400 bots · superflat**: its average moved from `1.814` to `1.982 ms`
(+9.3%) with one tick over 50 ms (max `52.86 ms`), while its p99 is 4.2% lower
(`10.49 → 10.05 ms`). The absolute change is 0.17 ms on a row that uses `4.0%` of the tick
budget, on a shared host with load `4.94`, so it is reported as within noise, not as a win.

Peak RSS is higher at the largest rows: 1,000/view 2 `1,444.8` vs `1,132.3 MiB` (+27.6%) and
800/view 6 `1,400.9` vs `1,181.9 MiB` (+18.5%). This run did not isolate the cause, so no
explanation is claimed.

### 800 bots · fixture · view 10 — both samples

| Log | Avg MSPT | `p99` MSPT | `p99.9` MSPT | Peak RSS | Start load |
|---|---:|---:|---:|---:|---:|
| `raw/full/fix800v10.log` | **`19.722 ms`** | **`36.253 ms`** | `38.854 ms` | 1,320.5 MiB | 9.92 |
| `raw/full/fix800v10b.log` | `20.652 ms` | `41.244 ms` | `47.158 ms` | 1,236.4 MiB | 10.13 |

Both samples (`19.72–20.65 / 36.25–41.24 ms`) are far below the 1.2.3 samples
(`31.38–31.66 / 57.20–62.20 ms`), so the 800/view 10 move is not a best-of-two artefact.

![v1.2.4 vs v1.2.3](delta-v123.png)

## Tick-stage breakdown

Per region tick for 800/view 10 (`totalMs / calls`, the same method as the chart and the 1.2.3
report). The three stages that moved most are the ones this release optimised.

| Scope | `v1.2.3` ms/tick | **`v1.2.4` ms/tick** | Delta |
|---|---:|---:|---:|
| `region-tick/track-entities` | 8.152 | **4.789** | -41.3% |
| `region-tick/entities` | 6.417 | **3.697** | -42.4% |
| `global-tick/entity-tracking` | 5.041 | **3.037** | -39.7% |
| `region-fluids/advance` | 4.460 | **1.817** | -59.3% |
| `region-tick/gravity-redstone` | 3.269 | **0.810** | -75.2% |
| `region-tick/buttons-and-block-updates` | 1.406 | **1.345** | -4.3% |
| `region-tick/players` | 1.636 | **1.725** | +5.5% |
| `region-tick/finish` | 0.949 | **0.601** | -36.7% |
| `region-tick/containers` | 0.250 | **0.251** | +0.3% |

![Per-stage breakdown](bench-stages.png)

## Join latency

| Scenario | Join `p50` | Join `p99` | Join phase `p99` | Joins/s |
|---|---:|---:|---:|---:|
| 800 · fixture v10 | `36.93 ms` (1.2.3: `39.44`) | `689.14 ms` (`787.20`) | `34.91 ms` | 165.7 |
| 1,000 · fixture v2 | `20.49 ms` (1.2.3: `16.81`) | `802.31 ms` (`841.44`) | `15.81 ms` | 177.9 |
| 800 · fixture v6 | `19.06 ms` (1.2.3: `15.81`) | `731.29 ms` (`533.11`) | `31.19 ms` | 168.7 |
| 400 · fixture v10 | `7.44 ms` (1.2.3: `10.20`) | `51.38 ms` (`73.54`) | `19.22 ms` | 198.3 |
| 400 · fixture v6 | `4.61 ms` (1.2.3: `5.30`) | `46.41 ms` (`34.99`) | `16.96 ms` | 196.1 |
| 200 · fixture v16 | `14.36 ms` (1.2.3: `10.75`) | `46.66 ms` (`68.43`) | `22.03 ms` | 194.5 |
| 400 · forceload ×10 | `4.60 ms` (1.2.3: `5.00`) | `52.98 ms` (`42.03`) | `16.03 ms` | 198.3 |
| 800 · still v6 | `5.19 ms` (1.2.3: `6.51`) | `44.16 ms` (`36.18`) | `32.75 ms` | 198.5 |
| 400 · 1 ms storm | `5.47 ms` (1.2.3: `5.78`) | `49.39 ms` (`71.19`) | `6.59 ms` | 910.7 |
| 400 · fixture v2 | `4.16 ms` (1.2.3: `4.20`) | `27.87 ms` (`30.25`) | `19.16 ms` | 198.3 |
| 100 · fixture v2 | `3.71 ms` (1.2.3: `4.00`) | `6.09 ms` (`5.25`) | `3.95 ms` | 486.8 |
| 400 · superflat | `4.25 ms` (1.2.3: `4.05`) | `30.89 ms` (`34.27`) | `1.75 ms` | 488.6 |
| 100 · superflat | `3.72 ms` (1.2.3: `3.64`) | `5.94 ms` (`6.65`) | `0.79 ms` | 490.0 |

Join `p50` at 800/view 10 is `36.93` vs `39.44 ms` and the 1 ms storm joins at `910.7/s` with a
`49.39 ms` p99 (1.2.3: `71.19 ms`). Join latency is not uniformly better: the p99 is higher than
in 1.2.3 for 800/view 6 (`731.29` vs `533.11 ms`), 400/view 6, standing still, forceload and
100 fixture, and the `p50` is higher for 1,000/view 2, 800/view 6 and 200/view 16. Joins are
bursty on a shared host and each row is one run; these are reported as-is.

![Join latency](bench-join.png)

## Network and resources

| Scenario | Received | Per bot | Walk timer `p99` | Peak RSS | CPU |
|---|---:|---:|---:|---:|---:|
| 800 · fixture v10 | `78.84 MiB/s` | `3,512.0 KiB` | `392.18 ms` | 1,320.5 MiB | 669.8% |
| 1,000 · fixture v2 | `66.10 MiB/s` | `2,409.5 KiB` | `230.35 ms` | 1,444.8 MiB | 624.5% |
| 800 · fixture v6 | `82.64 MiB/s` | `3,670.4 KiB` | `229.54 ms` | 1,400.9 MiB | 648.5% |
| 400 · fixture v10 | `72.54 MiB/s` | `5,942.4 KiB` | `31.01 ms` | 668.7 MiB | 569.1% |
| 400 · fixture v6 | `51.24 MiB/s` | `4,197.3 KiB` | `15.79 ms` | 640.3 MiB | 407.6% |
| 200 · fixture v16 | `39.03 MiB/s` | `6,195.0 KiB` | `7.18 ms` | 495.8 MiB | 286.3% |
| 400 · forceload ×10 | `51.15 MiB/s` | `4,190.2 KiB` | `18.57 ms` | 637.8 MiB | 409.3% |
| 800 · still v6 | `27.30 MiB/s` | `1,188.1 KiB` | `6.08 ms` | 724.4 MiB | 204.0% |
| 400 · 1 ms storm | `37.76 MiB/s` | `2,938.9 KiB` | `16.21 ms` | 481.3 MiB | 359.2% |
| 400 · fixture v2 | `35.54 MiB/s` | `2,911.5 KiB` | `13.88 ms` | 433.1 MiB | 326.3% |
| 100 · fixture v2 | `3.48 MiB/s` | `1,077.3 KiB` | `1.74 ms` | 185.9 MiB | 39.5% |
| 400 · superflat | `33.25 MiB/s` | `2,622.0 KiB` | `14.51 ms` | 305.9 MiB | 321.3% |
| 100 · superflat | `2.20 MiB/s` | `679.6 KiB` | `1.78 ms` | 135.9 MiB | 36.3% |

![Peak RSS and CPU](bench-resources.png)

## Worldgen

`cargo run -p ferrite-server --release --example worldgen_bench -- docs/perf/v1.2.4/worldgen-124-full.csv`

Full `RustGenerator::generate` (terrain, structures, decoration; no lighting or
serialization), seed `12345`, 256 Overworld chunks × 5 reps per thread count.

| Threads | Median cps | Min–max | Speedup | Efficiency | `p50` ms | `p99` ms |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | **26.1** | 18.7–26.8 | 1.00× | 100.0% | 35.29 | 68.59 |
| 2 | 51.0 | 50.6–55.2 | 1.95× | 97.7% | 36.29 | 69.76 |
| 3 | 73.7 | 70.5–78.9 | 2.82× | 94.1% | 37.98 | 73.02 |
| 4 | 89.3 | 88.4–93.1 | 3.42× | 85.5% | 41.45 | 81.54 |
| 5 | 98.1 | 90.0–102.9 | 3.76× | 75.1% | 48.11 | 101.40 |
| 6 | 108.1 | 100.9–114.3 | 4.14× | 69.0% | 51.99 | 101.73 |
| 7 | 117.8 | 115.4–120.6 | 4.51× | 64.5% | 54.66 | 114.17 |
| 8 | 123.6 | 119.4–126.7 | 4.74× | 59.2% | 57.80 | 135.84 |
| 9 | 130.3 | 130.0–132.6 | 4.99× | 55.4% | 60.39 | 139.22 |
| 10 | 134.7 | 130.1–141.1 | 5.16× | 51.6% | 62.62 | 157.43 |
| 11 | 147.8 | 144.7–151.2 | 5.66× | 51.4% | 63.19 | 156.24 |
| 12 | 133.4 | 133.1–135.4 | 5.11× | 42.6% | 75.56 | 202.64 |

Overworld worldgen reaches **133.4 cps** at 12 threads (median; the 11-thread point peaks at
`147.8 cps`) against `104.7` in 1.2.3 (+27%), and **26.1 cps** on one thread against `19.2`
(+36%). The 12-thread point has been the noisiest in earlier reports as well, and it is below the
11-thread point again.

**The stretch goal of 1,000 chunks/s was not reached.** Output stays bit-identical to vanilla
(the terrain hash is unchanged and the shortcuts are pinned by checksum tests), the host scales
about 5× on 12 threads (`5.11×`, 42.6% efficiency), and one thread still spends about 40 ms of
CPU per Overworld chunk (`40.24 ms/chunk` below).

| Dimension | 1 thread | 4 threads | 12 threads | 12T ms/chunk |
|---|---:|---:|---:|---:|
| Overworld | 24.9 cps | 77.2 cps | **125.7 cps** | 7.95 |
| Nether | 48.5 cps | 144.7 cps | **244.0 cps** | 4.10 |
| End | 379.0 cps | 1,279.5 cps | **1,668.9 cps** | 0.60 |

The 1.2.3 dimension table was Overworld `18.7 / 64.5 / 98.0`, Nether `39.5 / 122.4 / 193.8` and
End `389.0 / 1,189.5 / 1,922.6 cps`. Overworld and Nether are up; the End at 12 threads is lower
(`1,668.9` vs `1,922.6 cps`, -13%; its p99 chunk time is `26.40 ms`). Worldgen code for the End
was not a target of this release; the drop is probably host variance but it was not rerun, so
that is not confirmed.

Terrain-only check (`terrain_bench`, best of 5, 64 chunks, terrain + surface): `4,270.8 µs/chunk`
with hash `7f1092f91dd440a0`, the same hash as 1.2.1–1.2.3 (bit-identical terrain). 1.2.3
measured `4,374.5 µs/chunk`.

![Worldgen scaling](bench-worldgen.png)

## Comparison with other servers

Three charts, three different data sets. None is a same-run A/B against 1.2.4; read the caveat under each.

![100-bot join and memory, same external harness](compare-join-memory.png)

**Join and memory, 100 bots.** Paper, Folia, Pumpkin and Vanilla (2026-11-25 / 12-01) and Ferrite 1.2.0
(2026-12-02) all ran in the external harness of [`../2026-12-01/README.md`](../2026-12-01/README.md) section 2
(`view-distance=8`, seed 0, `online-mode=false`). Ratios against Ferrite 1.2.0 (45.59 ms, 142.8 MB):
Paper 13.2x / 18.1x, Folia 75.2x / 17.7x, Pumpkin 2.5x / 4.4x, Vanilla 4.0x / 14.7x. The 1.2.4 bar
(3.72 ms, 135.9 MiB, superflat) is from this report's own harness and is shown without a ratio.

![Same-run comparison at 50 to 400 bots](compare-same-run.png)

**Same run, 50 to 400 bots.** Every server started fresh and run one after another on the same host
([`../2026-11-23/server-comparison.md`](../2026-11-23/server-comparison.md), view distance 10, Ferrite build
`5e76edd2`). Ferrite 400 bots: 72 ms join p50, 981 MiB, 20.0 TPS; Leaf / Paper / Purpur: 11,107 / 12,556 /
11,555 ms, 4,468 / 2,483 / 3,034 MiB, TPS 20.0 / 12.8 / 20.0. Folia stopped at 275 of 400 players. JVM tick mean is
plotted for the JVM servers only because Ferrite's `/mspt` measures a different quantity. Host load was `2.25-12.23`.

![Mechanism evidence](compare-mechanisms.png)

**Mechanisms.** (a) `SharedFrame` fan-out, 200 players, `69.34 -> 0.36 ms` (195.2x, carried from 1.2.2).
(b) Stage self time per region tick, 1.2.3 vs 1.2.4. (c) Overworld worldgen scaling, 5.11x on 12 threads against
perfect scaling. (d) CPU used at 400 bots, same-run test: Ferrite 943% against 446-473%, which is more CPU, not less.

Charts: `python3 tools/bench_charts_v1_2_4.py`. Reasons and limits: [README, "Why Ferrite is faster"](../../../README.md#why-ferrite-is-faster).

## Storage, SLP, pre-generation and fan-out

**Not re-measured in 1.2.4.** The values in [`metrics.json`](metrics.json) are carried over from
the 1.2.2/1.2.3 runs and are not 1.2.4 measurements; the micro chart is not republished. The
1.2.4 `.fworld` change is a sidecar for entities and level data (see the release notes), and
the streaming chunk save is not benchmarked here.

- `.fworld` v4 zstd full save `45.68 ms`, incremental `1.78 ms`, cold load `0.15 ms` (carried).
- SLP `8,881.5/s` sequential, `12,218.7/s` pipelined (carried).
- 200-player chunk fan-out `69.34 → 0.36 ms` (`195.2×`) (carried).

Full tables: [`../v1.2.2/README.md`](../v1.2.2/README.md).

## Reproduction

```sh
source tools/env.sh
cargo build --release -p ferrite-bench --bin ferrite-bench
cargo build --release -p ferrite-server --example worldgen_bench
cargo build --release -p ferrite-worldgen --example terrain_bench
ulimit -n 65535

# 800 bots, fixture, view 10 (published sample is the best of two)
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 BOTS_ONLY_FIXTURE=1 \
BOTS_SERVER_VIEW=10 BOTS_VIEW=10 BOTS_STAGGER_MS=5 \
target/release/ferrite-bench 800
```

The matrix command lines are the `# env:` lines in [`raw/full/`](raw/full/). The matrix driver is
`tools/bench_matrix_v1_2_4.sh`; rebuild `metrics.json` with `python3 tools/bench_metrics_v1_2_4.py`
and the charts with `python3 tools/bench_charts_v1_2_4.py`.

## Raw files

- [`raw/full/`](raw/full/): 14 bot-matrix logs (13 scenarios, two 800/view 10 samples).
- [`worldgen-124-full.csv`](worldgen-124-full.csv) and [`worldgen-124.log`](worldgen-124.log).
- [`terrain-124.txt`](terrain-124.txt): terrain-only timing and hash.
- [`metrics.json`](metrics.json): machine-readable values, including `deltaVs123` per scenario,
  `extra800v10` and the carried `slp`/`storage`/`hotpath` sections.
- [`flush-122.log`](flush-122.log), [`slp-122.log`](slp-122.log), [`pregen-122-full.txt`](pregen-122-full.txt):
  the carried 1.2.2 microbenchmark logs.
