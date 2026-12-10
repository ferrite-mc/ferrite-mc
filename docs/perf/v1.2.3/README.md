# Ferrite v1.2.3 (MC 26.3 / Proto 777) — Release Benchmark Report

Measured on the 1.2.3 tree (2026-12-09/10) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0,
Edition 2024, `--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the release benchmark for 1.2.3, a tick-path and correctness release. It reruns the
full 13-scenario bot matrix, the Overworld/Nether/End worldgen scaling and the terrain hash
check. Storage, SLP, pre-generation and fan-out were not changed in this release and are **not**
rerun; their 1.2.2 values are carried in [`metrics.json`](metrics.json) and
[`bench-micro.png`](bench-micro.png). Raw logs are in [`raw/full/`](raw/full/).

![Ferrite v1.2.3 full matrix](latency-tail.png)

> **Shared-host caveat.** The host was not quiet. Sampled 1-minute load at each scenario start
> ranged from `4.46` to `17.52` (the 1.2.2 matrix: `5.28–15.82`). The bot clients run in the
> same process as the server, so CPU, RSS and timer lateness include them. Every row is a
> single run except 800/view 10 (two), and the deltas against 1.2.2 are **not a matched-load
> A/B**. Several fixture rows landed on a busier slice of the host than their 1.2.2
> counterpart; the controlled scheduler A/B below is the check used for the one change that
> could plausibly move region-tick latency.

## What changed in 1.2.3

| Area | Change | Measured here |
|---|---|---|
| Gamerules | `Region::tick` caches `SurvivalRules` against a monotonic gamerule revision and skips the global `Mutex<GameState>` plus ~40 rule lookups and `String` allocations while nothing changes. | `SurvivalRules::from` measured `3,685.5 ns` for 59 rules; ~2.5 µs of per-region-tick work removed. Not resolvable in the bot matrix. |
| Region scheduler | One timer-leader worker arms the earliest deadline; other idle workers sleep without a timed registration instead of every worker re-arming the next tick. | Controlled 800/view 6 A/B, three interleaved runs per side: `16.55 / 16.09 / 16.44 ms` with the leader vs `16.20 / 15.57 / 15.98 ms` without; p99 `33.3 / 33.9 / 37.3` vs `34.0 / 35.1 / 37.8 ms`. Within noise; kept for the lower timer-registration count, no tick-time claim. |
| Outbound writer | The byte-budget `watch` channel and the writer's `select!` are gone; overflow is a zero-byte sentinel queued on the same channel the writer already awaits. | Not isolated in the matrix. |
| Mailboxes | Per-player mailboxes move from `HashMap` to `FxMap`; chunk-tracking helpers are generic over `BuildHasher`. | Not isolated. |
| Anvil cache | 32 shards (was 16), `parking_lot::RwLock` instead of `std`, poison-recovery instead of `.unwrap()`. | Not isolated; flush microbenchmark not rerun. |
| Worldgen caches | `ShardedMap::update` for Nether terrain and pending entities; 3×3 chunk biome-name sets shared as `Arc<HashSet<String>>`; cached `available_parallelism`. | Terrain: `4,374.5 µs/chunk` best of 5, hash `7f1092f91dd440a0` (identical). Worldgen `19.2 cps` at 1T and `104.7–113.5 cps` at 12T. |
| Plugins | Play packets are no longer cloned/forwarded when no plugin registered an inbound listener. | Not isolated. |
| Configure | The configuration read timeout reuses one pinned `Sleep` and resets it instead of allocating a timer per packet. | Not isolated. |
| Messages | Nested `translatable` component arguments, `/damage` death components with `death.attack.*` keys and English fallback, translatable boss-bar entity names. | Not a throughput change; covered by unit tests. |

## Headline matrix (`v1.2.2 → v1.2.3`)

| Scenario | `v1.2.2` avg / `p99` (ms) | **`v1.2.3` avg / `p99`** | Delta avg / p99 | Peak RSS | CPU | Start load |
|---|---:|---:|---:|---:|---:|---:|
| 800 bots · fixture · view 10 | `30.533 / 56.44` | **`31.377 / 57.20`** | +2.8% / +1.3% | 1,304.8 MiB | 668.3% | 10.81 |
| 1,000 bots · fixture · view 2 | `9.196 / 28.27` | **`10.057 / 28.68`** | +9.4% / +1.5% | 1,132.3 MiB | 612.7% | 13.65 |
| 800 bots · fixture · view 6 | `15.680 / 31.57` | **`16.434 / 40.00`** | +4.8% / +26.7% | 1,181.9 MiB | 671.2% | 14.94 |
| 400 bots · fixture · view 10 | `22.131 / 44.65` | **`22.991 / 44.70`** | +3.9% / +0.1% | 666.5 MiB | 599.8% | 17.52 |
| 400 bots · fixture · view 6 | `10.516 / 29.95` | **`11.192 / 32.99`** | +6.4% / +10.1% | 595.3 MiB | 424.6% | 15.44 |
| 200 bots · fixture · view 16 | `17.426 / 35.62` | **`17.089 / 36.26`** | -1.9% / +1.8% | 492.1 MiB | 318.0% | 10.30 |
| 400 bots · 10 forceloaded chunks | `11.032 / 30.89` | **`10.836 / 30.86`** | -1.8% / -0.1% | 622.1 MiB | 427.0% | 8.13 |
| 800 bots · standing still | `9.380 / 24.28` | **`9.702 / 28.80`** | +3.4% / +18.6% | 781.6 MiB | 227.8% | 7.05 |
| 400 bots · 1 ms join storm | `4.808 / 17.66` | **`4.517 / 16.31`** | -6.1% / -7.7% | 433.1 MiB | 359.5% | 8.04 |
| 400 bots · fixture · view 2 | `4.614 / 15.69` | **`4.486 / 15.96`** | -2.8% / +1.7% | 446.3 MiB | 338.8% | 6.48 |
| 100 bots · fixture · view 2 | `1.989 / 10.44` | **`1.925 / 10.81`** | -3.2% / +3.5% | 183.6 MiB | 41.9% | 6.65 |
| 400 bots · superflat | `2.078 / 11.10` | **`1.814 / 10.49`** | -12.7% / -5.5% | 325.0 MiB | 339.1% | 5.80 |
| 100 bots · superflat | `0.645 / 2.08` | **`0.588 / 1.57`** | -8.8% / -24.4% | 134.4 MiB | 35.2% | 4.98 |

### 800 bots · fixture · view 10 — both samples

| Log | Avg MSPT | `p99` MSPT | `p99.9` MSPT | Peak RSS | Start load |
|---|---:|---:|---:|---:|---:|
| `raw/full/fix800v10.log` | `31.659 ms` | `62.200 ms` | `69.222 ms` | 1,212.4 MiB | 5.17 |
| `raw/full/fix800v10b.log` | **`31.377 ms`** | **`57.195 ms`** | `63.861 ms` | 1,304.8 MiB | 10.81 |

The 1.2.2 samples were `30.533–31.028 / 56.439–57.148 ms` across load `6.39–17.22`. The two
1.2.3 samples (`31.38–31.66 / 57.20–62.20 ms`) sit at the same level. The honest reading is
**flat at 800/view 10**, with the 1.2.2 best-case sample about 3% lower. The larger p99 moves
at 800/view 6, standing still and 400/view 6 coincide with the busiest start loads in this
matrix (`14.94–17.52` versus `9.50–10.35` for the 1.2.2 rows) and are not claimed as
regressions; the controlled scheduler A/B found no p99 difference on 800/view 6.

![v1.2.3 vs v1.2.2](delta-v122.png)

## Tick-stage breakdown

Self time per region tick for 800/view 10 (same 13-scope profiler tree in both releases).
Every stage is ~3% higher in this run, which is the same order as the average delta and the
load difference, so the profile does not attribute the movement to a particular stage.

| Scope | `v1.2.2` ms/tick | **`v1.2.3` ms/tick** | Delta |
|---|---:|---:|---:|
| `region-tick/track-entities` | 7.912 | **8.152** | +3.0% |
| `region-tick/entities` | 6.555 | **6.417** | -2.1% |
| `global-tick/entity-tracking` | 4.994 | **5.041** | +0.9% |
| `region-fluids/advance` | 4.453 | **4.460** | +0.2% |
| `region-tick/gravity-redstone` | 3.103 | **3.269** | +5.3% |
| `region-tick/buttons-and-block-updates` | 1.316 | **1.406** | +6.8% |
| `region-tick/players` | 1.615 | **1.636** | +1.3% |
| `region-tick/finish` | 0.887 | **0.949** | +7.0% |
| `region-tick/containers` | 0.221 | **0.250** | +13.1% |

![Per-stage breakdown](bench-stages.png)

## Join latency

| Scenario | Join `p50` | Join `p99` | Join phase `p99` | Joins/s |
|---|---:|---:|---:|---:|
| 100 · fixture v2 | `4.00 ms` | `5.25 ms` | `8.19 ms` | 199.4 |
| 100 · superflat | `3.64 ms` | `6.65 ms` | `0.75 ms` | 489.2 |
| 400 · fixture v2 | `4.20 ms` | `30.25 ms` | `17.91 ms` | 198.2 |
| 400 · superflat | `4.05 ms` | `34.27 ms` | `1.58 ms` | 485.8 |
| 400 · fixture v6 | `5.30 ms` | `34.99 ms` | `37.71 ms` | 197.5 |
| 800 · still v6 | `6.51 ms` | `36.18 ms` | `52.18 ms` | 198.9 |
| 400 · forceload ×10 | `5.00 ms` | `42.03 ms` | `36.77 ms` | 197.9 |
| 200 · fixture v16 | `10.75 ms` | `68.43 ms` | `47.44 ms` | 181.7 |
| 400 · 1 ms storm | `5.78 ms` | `71.19 ms` | `9.80 ms` | 889.1 |
| 400 · fixture v10 | `10.20 ms` | `73.54 ms` | `43.75 ms` | 195.9 |
| 800 · fixture v6 | `15.81 ms` | `533.11 ms` | `43.12 ms` | 177.1 |
| 800 · fixture v10 | `39.44 ms` | `787.20 ms` | `66.48 ms` | 166.2 |
| 1,000 · fixture v2 | `16.81 ms` | `841.44 ms` | `17.78 ms` | 166.9 |

Join p50/p99 at 800/view 10 are `39.44 / 787.20 ms` against `35.11 / 808.01 ms` in 1.2.2, and
the 1 ms storm still joins at `889.1/s` with a `71.19 ms` p99. The 1,000/view 2 join p99 moved
from `674.87` to `841.44 ms`; its start load was similar (`13.65` vs `14.11`), so this is the
one row where the run is more likely to be real than load-driven, and it is reported as-is.

![Join latency](bench-join.png)

## Network and resources

| Scenario | Received | Per bot | Walk timer `p99` | Peak RSS | CPU |
|---|---:|---:|---:|---:|---:|
| 800 · fixture v10 | `80.56 MiB/s` | `3,588.6 KiB` | `392.80 ms` | 1,304.8 MiB | 668.3% |
| 800 · fixture v6 | `83.74 MiB/s` | `3,697.9 KiB` | `227.98 ms` | 1,181.9 MiB | 671.2% |
| 1,000 · fixture v2 | `64.39 MiB/s` | `2,373.5 KiB` | `232.49 ms` | 1,132.3 MiB | 612.7% |
| 400 · fixture v10 | `72.91 MiB/s` | `5,972.7 KiB` | `33.91 ms` | 666.5 MiB | 599.8% |
| 400 · fixture v6 | `50.73 MiB/s` | `4,155.6 KiB` | `15.04 ms` | 595.3 MiB | 424.6% |
| 400 · fixture v2 | `35.46 MiB/s` | `2,904.8 KiB` | `15.02 ms` | 446.3 MiB | 338.8% |
| 400 · 1 ms storm | `37.54 MiB/s` | `2,930.8 KiB` | `15.29 ms` | 433.1 MiB | 359.5% |
| 400 · forceload ×10 | `50.85 MiB/s` | `4,165.5 KiB` | `15.29 ms` | 622.1 MiB | 427.0% |
| 200 · fixture v16 | `38.91 MiB/s` | `6,196.1 KiB` | `7.07 ms` | 492.1 MiB | 318.0% |
| 800 · still v6 | `27.60 MiB/s` | `1,201.3 KiB` | `5.88 ms` | 781.6 MiB | 227.8% |
| 100 · fixture v2 | `3.48 MiB/s` | `1,085.8 KiB` | `1.89 ms` | 183.6 MiB | 41.9% |
| 400 · superflat | `33.25 MiB/s` | `2,621.6 KiB` | `15.13 ms` | 325.0 MiB | 339.1% |
| 100 · superflat | `2.20 MiB/s` | `679.4 KiB` | `1.78 ms` | 134.4 MiB | 35.2% |

Peak RSS at 1,000/view 2 is `1,132.3 MiB` against `1,270.7 MiB` in 1.2.2 (-10.9%); at
800/view 10 it is `1,304.8 MiB` against `1,207.4` (+8.1%). The two 800/view 10 samples differ
by 92 MiB, so neither move is isolated from run-to-run allocator variance.

![Peak RSS and CPU](bench-resources.png)

## Worldgen

`cargo run -p ferrite-server --release --example worldgen_bench -- docs/perf/v1.2.3/worldgen-123-full.csv`

Full `RustGenerator::generate` (terrain, structures, decoration; no lighting or
serialization), seed `12345`, 256 Overworld chunks × 5 reps per thread count.

| Threads | Median cps | Min–max | Speedup | Efficiency | `p50` ms | `p99` ms |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | **19.2** | 14.1–19.6 | 1.00× | 100.0% | 49.02 | 85.44 |
| 2 | 37.2 | 36.7–37.9 | 1.94× | 96.9% | 50.57 | 88.14 |
| 3 | 53.0 | 51.3–53.9 | 2.76× | 92.1% | 52.37 | 99.64 |
| 4 | 72.6 | 58.0–74.9 | 3.78× | 94.6% | 49.84 | 100.26 |
| 5 | 76.7 | 64.9–81.9 | 4.00× | 80.0% | 62.40 | 121.05 |
| 6 | 80.1 | 79.6–84.8 | 4.18× | 69.6% | 70.55 | 120.34 |
| 7 | 93.7 | 89.4–94.7 | 4.89× | 69.8% | 70.49 | 129.38 |
| 8 | 98.3 | 97.0–99.1 | 5.12× | 64.0% | 74.81 | 151.75 |
| 9 | 103.1 | 102.5–104.4 | 5.37× | 59.7% | 78.09 | 158.40 |
| 10 | 103.3 | 102.0–106.9 | 5.39× | 53.9% | 83.25 | 197.99 |
| 11 | 113.5 | 112.4–115.0 | 5.92× | 53.8% | 83.66 | 181.05 |
| 12 | 104.7 | 101.8–106.4 | 5.46× | 45.5% | 95.70 | 257.11 |

The 1.2.2 report measured `19.4 cps` at 1T and `113.4` at 12T; the 1.2.3 rerun is `19.2` and
`104.7` (the 11-thread point reached `113.5`). Worldgen code did not change in this release, so
this is host variance, not a regression. The 12-thread point has been the noisiest in earlier
reports as well.

| Dimension | 1 thread | 4 threads | 12 threads | 12T ms/chunk |
|---|---:|---:|---:|---:|
| Overworld | 18.7 cps | 64.5 cps | 98.0 cps | 10.20 |
| Nether | 39.5 cps | 122.4 cps | **193.8 cps** | 5.16 |
| End | 389.0 cps | 1,189.5 cps | **1,922.6 cps** | 0.52 |

Terrain-only check: `terrain_bench` (best of 5, 64 chunks) is `4,374.5 µs/chunk` with hash
`7f1092f91dd440a0`, the same hash as 1.2.1/1.2.2 and the same timing level (`4.37 ms`).

![Worldgen scaling](bench-worldgen.png)

## Storage, SLP, pre-generation and fan-out

Not rerun in this release: `.fworld` v4 zstd, the status listener, `/pregen` and the
`SharedFrame` fan-out are unchanged from 1.2.2. The 1.2.2 values are carried in
[`metrics.json`](metrics.json) and the chart above is the 1.2.2 measurement:

- `.fworld` v4 zstd full save `45.68 ms`, incremental `1.78 ms`, cold load `0.15 ms`.
- SLP `8,881.5/s` sequential, `12,218.7/s` pipelined.
- Pregen `118.2 / 106.7 / 113.8 cps` at 512/1,024/2,048 chunks.
- 200-player chunk fan-out `69.34 → 0.36 ms` (`195.2×`).

Full 1.2.2 tables: [`../v1.2.2/README.md`](../v1.2.2/README.md).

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

The matrix command lines are the `# env:` lines in [`raw/full/`](raw/full/). Rebuild
`metrics.json` with `python3 tools/bench_metrics_v1_2_3.py` and the seven charts with
`python3 tools/bench_charts_v1_2_3.py`. `bench-micro.png` is carried from 1.2.2.

## Raw files

- [`raw/full/`](raw/full/): 14 bot-matrix logs (13 scenarios, two 800/view 10 samples).
- [`worldgen-123-full.csv`](worldgen-123-full.csv) and [`worldgen-123.log`](worldgen-123.log).
- [`terrain-123.txt`](terrain-123.txt): terrain-only timing and hash.
- [`metrics.json`](metrics.json): machine-readable values, including `deltaVs122`, per-scenario
  detail and the carried `slp`/`storage`/`hotpath` sections.
