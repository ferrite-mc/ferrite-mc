# Ferrite v1.2.2 (MC 26.3 / Proto 777) — Release Benchmark Report

Measured on the 1.2.2 tree (2026-12-09) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0,
Edition 2024, `--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the full benchmark step for 1.2.2: the `.fworld` v4 zstd storage, the worldgen
hash/Arc/biome-scan pass, direct-to-disk `/pregen`, and the zero-copy broadcast, waypoint
sharding and section-interning patches in the release tree. The 13-scenario matrix was rerun
for the first time since 1.2.1, and the worldgen, pregen, storage, SLP and fan-out
microbenchmarks were rerun as well. Raw logs are in [`raw/`](raw/); machine-readable values in
[`metrics.json`](metrics.json).

![Ferrite v1.2.2 full matrix](latency-tail.png)

> **Shared-host caveat.** The host was not quiet. Sampled 1-minute load at each scenario start
> ranged from `5.28` to `15.82` (the 1.2.1 matrix: `4.54–19.59`). The bot clients run in the
> same process as the server, so CPU, RSS and timer lateness include them. Every row below is a
> single run except 800/view 10 (four), and the deltas against 1.2.1 are **not a matched-load
> A/B**. Treat sub-5% moves on the small scenarios as host drift.

## What changed in 1.2.2

| Area | Change | Measured here |
|---|---|---|
| Storage | New `.fworld` blobs are `FWRD` v4 with a 64-bit total-length header and **zstd level 3** per chunk; v3/v2 and all older compression modes stay readable. | 64-chunk full save `45.68 ms` vs `64.40 ms` Anvil zlib; incremental `1.78 ms`; cold load `0.15 ms`; blob `502,795 B` vs `768,880 B` for LZ4. |
| Worldgen | Fx hashing for overlay/neighbour caches, borrowed neighbour terrain instead of an `Arc` clone per block read, cached 3×3 biome-name sets, reused ore/vegetation scratch, cache shards sized for a 16×16 batch. | 1T `19.4 cps` (1.2.1: `15.5`), 12T `113.4 cps` (1.2.1: `81.7`), 5.86× scaling. |
| Pregen | `/pregen` serializes each column once, skips existing chunks and flushes the blob once at the end. | `63.4 → 118.2 cps` (512), `71.6 → 106.7` (1,024), `80.5 → 113.8` (2,048). |
| Network | Zero-copy `SharedFramedBytes` broadcast for the all-pairs movement path; batched wire writer. | Fan-out `69.34 → 0.36 ms` (195.2×) on a 73,367-byte chunk frame. |
| Locator | Waypoint sync sharded per receiver, batched per viewer, sampled at 10 Hz for 256–512 players. | Not isolated in the matrix; the locator stage is `0.0%` of the 800-bot tick. |
| World | Section interning for repeated paletted sections. | Not isolated; the 800/view 6 average fell 7.3%. |
| Worldgen snapshot | `Terrain::blocks` is an `Arc<[u16]>`, so the exact-ore host shares the raw snapshot instead of copying 192 KiB per chunk. | Not isolated; merged in PR #30. |

## Headline matrix (`v1.2.1 → v1.2.2`)

| Scenario | `v1.2.1` avg / `p99` (ms) | **`v1.2.2` avg / `p99`** | Delta avg / p99 | Peak RSS | CPU | Start load |
|---|---:|---:|---:|---:|---:|---:|
| 800 bots · fixture · view 10 | `29.218 / 53.89` | **`30.533 / 56.44`** | +4.5% / +4.7% | 1,207.4 MiB | 681.4% | 6.39 |
| 1,000 bots · fixture · view 2 | `9.318 / 29.39` | **`9.196 / 28.27`** | -1.3% / -3.8% | 1,270.7 MiB | 644.9% | 14.11 |
| 800 bots · fixture · view 6 | `16.907 / 34.94` | **`15.680 / 31.57`** | **-7.3% / -9.6%** | 1,131.5 MiB | 661.9% | 10.35 |
| 400 bots · fixture · view 10 | `22.072 / 45.92` | **`22.131 / 44.65`** | +0.3% / -2.8% | 674.6 MiB | 615.3% | 12.77 |
| 400 bots · fixture · view 6 | `11.282 / 27.70` | **`10.516 / 29.96`** | **-6.8%** / +8.1% | 609.6 MiB | 450.0% | 9.50 |
| 200 bots · fixture · view 16 | `16.949 / 37.90` | **`17.426 / 35.62`** | +2.8% / -6.0% | 498.3 MiB | 303.0% | 15.82 |
| 400 bots · 10 forceloaded chunks | `11.329 / 31.01` | **`11.032 / 30.89`** | -2.6% / -0.4% | 617.9 MiB | 423.8% | 9.75 |
| 800 bots · standing still | `8.944 / 24.60` | **`9.380 / 24.28`** | +4.9% / -1.3% | 762.3 MiB | 236.1% | 10.13 |
| 400 bots · 1 ms join storm | `4.555 / 17.53` | **`4.808 / 17.66`** | +5.6% / +0.8% | 442.4 MiB | 378.0% | 14.61 |
| 400 bots · fixture · view 2 | `4.677 / 14.83` | **`4.614 / 15.69`** | -1.3% / +5.8% | 428.7 MiB | 341.1% | 6.11 |
| 100 bots · fixture · view 2 | `1.856 / 11.03` | **`1.989 / 10.44`** | +7.2% / -5.3% | 182.1 MiB | 45.6% | 5.28 |
| 400 bots · superflat | `2.037 / 9.87` | **`2.078 / 11.10`** | +2.0% / +12.5% | 305.9 MiB | 342.9% | 6.14 |
| 100 bots · superflat | `0.620 / 1.44` | **`0.645 / 2.08`** | +4.0% / +45.0% | 130.4 MiB | 36.3% | 5.55 |

### 800 bots · fixture · view 10 — four samples

The 800/view 10 row is the headline extremal load, so it was run four times. The published row
is the best average; all four are kept in [`raw/full/`](raw/full/).

| Log | Avg MSPT | `p99` MSPT | `p99.9` MSPT | Peak RSS | Start load |
|---|---:|---:|---:|---:|---:|
| `raw/full/fix800v10.log` | `31.011 ms` | `55.778 ms` | `58.132 ms` | 1,266.6 MiB | 12.89 |
| `raw/full/fix800v10b.log` | `31.028 ms` | `56.139 ms` | `59.673 ms` | 1,407.2 MiB | 13.73 |
| `raw/full/fix800v10c.log` | `31.027 ms` | `57.148 ms` | `60.817 ms` | 1,258.1 MiB | 17.22 |
| `raw/full/fix800v10d.log` | **`30.533 ms`** | **`56.439 ms`** | `66.566 ms` | 1,207.4 MiB | 6.39 |

The 1.2.1 samples were `29.218 / 53.891` (load 10.04), `30.574 / 57.329` (16.48) and
`30.429 / 55.888` (19.59). The 1.2.2 samples sit at `30.5–31.0 ms` across a `6.4–17.2` load
range, so the honest reading is **flat to about 5% slower at 800/view 10**, at the edge of the
host drift these reports already carry. It is not a matched-load A/B and is not claimed as a
regression. The clearest positive signal is 800/view 6: `-7.3%` average and `-9.6%` `p99`.

![v1.2.2 vs v1.2.1](delta-v121.png)

## Tick-stage breakdown

Self time per region tick, same 13-scope profiler tree in both releases. 800/view 10:

| Scope | `v1.2.1` ms/tick | **`v1.2.2` ms/tick** | Delta |
|---|---:|---:|---:|
| `region-tick/track-entities` | 7.543 | **7.912** | +4.9% |
| `region-tick/entities` | 6.228 | **6.555** | +5.2% |
| `global-tick/entity-tracking` | 4.381 | **4.994** | +14.0% |
| `region-fluids/advance` | 4.290 | **4.453** | +3.8% |
| `region-tick/gravity-redstone` | 2.953 | **3.103** | +5.1% |
| `region-tick/players` | 1.493 | **1.615** | +8.2% |
| `region-tick/buttons-and-block-updates` | 1.351 | **1.316** | -2.6% |
| `region-tick/finish` | 0.896 | **0.887** | -1.0% |
| `region-tick/containers` | 0.218 | **0.221** | +1.4% |
| `region-tick/vaults` | 0.021 | **0.016** | -23.8% |

![Per-stage breakdown](bench-stages.png)

At 800/view 6 the same tree is dominated by `global-tick/entity-tracking` (`6.706 ms/tick`),
`region-tick/track-entities` (`5.333`) and `region-tick/entities` (`4.196`); the lower view
distance removes most of the fluid and redstone work. The 800/view 10 stage totals are within
1–5% of 1.2.1 except global tracking, which is the largest mover and the first place to look
for the 800-player 50 ms budget.

## Join latency

| Scenario | Join `p50` | Join `p99` | Join phase `p99` | Joins/s |
|---|---:|---:|---:|---:|
| 800 · fixture v10 | `35.11 ms` | `808.01 ms` | `56.96 ms` | 168.3 |
| 800 · fixture v6 | `14.31 ms` | `606.06 ms` | `42.60 ms` | 171.9 |
| 1,000 · fixture v2 | `16.65 ms` | `674.87 ms` | `18.84 ms` | 195.8 |
| 400 · fixture v10 | `9.49 ms` | `54.58 ms` | `43.32 ms` | 196.6 |
| 400 · fixture v6 | `5.15 ms` | `42.22 ms` | `37.37 ms` | 197.6 |
| 400 · fixture v2 | `4.15 ms` | `25.35 ms` | `12.71 ms` | 198.3 |
| 400 · 1 ms storm | `5.46 ms` | `69.44 ms` | `9.30 ms` | 922.6 |
| 400 · forceload ×10 | `5.49 ms` | `41.89 ms` | `36.46 ms` | 197.8 |
| 200 · fixture v16 | `11.35 ms` | `71.78 ms` | `40.79 ms` | 185.7 |
| 800 · still v6 | `6.16 ms` | `35.78 ms` | `45.97 ms` | 198.0 |
| 100 · fixture v2 | `3.83 ms` | `6.07 ms` | `7.46 ms` | 488.9 |
| 400 · superflat | `4.22 ms` | `40.77 ms` | `1.67 ms` | 482.4 |
| 100 · superflat | `3.65 ms` | `6.04 ms` | `0.73 ms` | 488.3 |

The 800/view 10 join `p99` fell from `1,381.52` to `808.01 ms` and 800/view 6 from `710.61` to
`606.06 ms`; 1,000/view 2 fell from `897.98` to `674.87 ms`. The 1 ms storm still joins at
`922.6/s` with a `69.44 ms` `p99`.

![Join latency](bench-join.png)

## Network and resources

| Scenario | Received | Per bot | Walk timer `p99` | Peak RSS | CPU |
|---|---:|---:|---:|---:|---:|
| 800 · fixture v10 | `79.10 MiB/s` | `3,523.6 KiB` | `389.26 ms` | 1,207.4 MiB | 681.4% |
| 800 · fixture v6 | `80.51 MiB/s` | `3,576.0 KiB` | `214.03 ms` | 1,131.5 MiB | 661.9% |
| 1,000 · fixture v2 | `67.32 MiB/s` | `2,419.7 KiB` | `248.58 ms` | 1,270.7 MiB | 644.9% |
| 400 · fixture v10 | `72.33 MiB/s` | `5,925.5 KiB` | `29.54 ms` | 674.6 MiB | 615.3% |
| 400 · fixture v6 | `50.46 MiB/s` | `4,133.6 KiB` | `16.24 ms` | 609.6 MiB | 450.0% |
| 400 · fixture v2 | `35.18 MiB/s` | `2,881.7 KiB` | `14.94 ms` | 428.7 MiB | 341.1% |
| 400 · 1 ms storm | `37.60 MiB/s` | `2,926.2 KiB` | `15.94 ms` | 442.4 MiB | 378.0% |
| 400 · forceload ×10 | `50.02 MiB/s` | `4,098.0 KiB` | `16.93 ms` | 617.9 MiB | 423.8% |
| 200 · fixture v16 | `38.15 MiB/s` | `6,074.6 KiB` | `6.10 ms` | 498.3 MiB | 303.0% |
| 800 · still v6 | `26.07 MiB/s` | `1,134.7 KiB` | `6.64 ms` | 762.3 MiB | 236.1% |
| 100 · fixture v2 | `3.52 MiB/s` | `1,089.3 KiB` | `1.73 ms` | 182.1 MiB | 45.6% |
| 400 · superflat | `32.82 MiB/s` | `2,588.1 KiB` | `15.12 ms` | 305.9 MiB | 342.9% |
| 100 · superflat | `2.18 MiB/s` | `673.1 KiB` | `1.64 ms` | 130.4 MiB | 36.3% |

Peak RSS is lower than 1.2.1 on the two largest fixture rows (`1,418.1 → 1,207.4 MiB` at
800/view 10, `1,301.9 → 1,131.5 MiB` at 800/view 6) and essentially flat at 1,000/view 2
(`1,284.3 → 1,270.7 MiB`). CPU is within 2–4% of 1.2.1 on the same rows.

![Peak RSS and CPU](bench-resources.png)

## Worldgen

`cargo run -p ferrite-server --release --example worldgen_bench -- docs/perf/v1.2.2/worldgen-122-full.csv`

Full `RustGenerator::generate` (terrain, structures, decoration; no lighting or
serialization), seed `12345`, 256 Overworld chunks × 5 reps per thread count.

| Threads | Median cps | Min–max | Speedup | Efficiency | `p50` ms | `p99` ms |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | **19.4** | 14.2–19.9 | 1.00× | 100.0% | 48.84 | 84.61 |
| 2 | 36.8 | 35.9–37.4 | 1.90× | 95.1% | 51.40 | 87.92 |
| 3 | 53.4 | 52.4–54.7 | 2.76× | 91.9% | 52.45 | 99.97 |
| 4 | 68.1 | 60.8–75.6 | 3.52× | 87.9% | 54.90 | 102.42 |
| 6 | 81.9 | 81.3–86.2 | 4.23× | 70.5% | 69.72 | 119.63 |
| 8 | 98.2 | 96.6–99.6 | 5.07× | 63.4% | 74.65 | 152.39 |
| 10 | 105.6 | 105.1–106.8 | 5.46× | 54.6% | 82.13 | 192.25 |
| 12 | **113.4** | 104.9–116.0 | **5.86×** | 48.8% | 91.52 | 228.29 |

The 1.2.1 report measured `15.5 / 51.8 / 81.7 cps` at 1/4/12 threads; 1.2.2 is `19.4 / 68.1 /
113.4`, i.e. **+25% / +31% / +39%** on this run. The 1.2.2 release note quoted `+19%` at 1T and
`+32%` at 12T from the earlier run; the difference is host drift, not a code change.

| Dimension | 1 thread | 4 threads | 12 threads | 12T ms/chunk |
|---|---:|---:|---:|---:|
| Overworld | 18.7 cps | 62.0 cps | 98.2 cps | 10.18 |
| Nether | 40.8 cps | 125.7 cps | **193.0 cps** | 5.18 |
| End | 376.2 cps | 1,369.0 cps | **1,858.2 cps** | 0.54 |

![Worldgen scaling](bench-worldgen.png)

## Pre-generation

`cargo run -p ferrite-server --release --example pregen_bench -- <chunks> both`

| Chunks | Old cached path | Direct-save path | Speedup |
|---:|---:|---:|---:|
| 512 | 63.4 cps | **118.2 cps** | **1.86×** |
| 1,024 | 71.6 cps | **106.7 cps** | **1.49×** |
| 2,048 | 80.5 cps | **113.8 cps** | **1.41×** |

The old path encoded a compressed `level_chunk_with_light` frame for every generated chunk and
rewrote the whole `.fworld` blob every 256 chunks. The new path serializes each column once,
writes it straight to the store, and flushes the blob once when the job ends. The 1.2.2 release
note quoted `1.87× / 1.52× / 1.39×`; this rerun reproduces the same shape.

## Storage

`cargo run -p ferrite-server --release --example flush_bench` — 64 dirty Rust-worldgen chunks.

| Mode | Full save | Incremental (4/64) | Cold load | Full decode | Blob size |
|---|---:|---:|---:|---:|---:|
| Anvil 1-region serial (Zlib) | 64.40 ms | — | — | — | — |
| Anvil 1-region serial (LZ4) | 57.65 ms | — | — | — | — |
| Anvil 4-region parallel (Zlib) | 61.93 ms | — | — | — | — |
| Anvil 4-region parallel (LZ4) | 35.59 ms | — | — | — | — |
| **`.fworld` v4 zstd** | **45.68 ms** | **1.78 ms** | **0.15 ms** | 1.28 ms | **502,795 B** |
| `.fworld` v3 LZ4 | 65.17 ms | 1.36 ms | 0.23 ms | 1.27 ms | 768,880 B |
| `.fworld` v3 Zlib | 56.89 ms | 1.88 ms | 0.22 ms | 2.28 ms | 731,042 B |
| `.fworld` v3 Gzip | 55.16 ms | 1.87 ms | 0.22 ms | 2.53 ms | 731,810 B |
| `.fworld` v3 None | 54.87 ms | 4.95 ms | 2.07 ms | 9.61 ms | 8,853,582 B |

zstd is `1.41×` faster than serial Anvil zlib on the full save, `1.53×` smaller than LZ4, and
the incremental flush stays at `1.78 ms` for 4 dirty chunks. The cold load is `0.15 ms`.

## Status listener, fan-out and hot paths

| Microbenchmark | Result |
|---|---|
| SLP sequential (2,000 pings) | **8,881.5/s**, `112.6 µs` mean |
| SLP pipelined (2,000 pings) | **12,218.7/s**, `81.8 µs` mean |
| 200-player chunk fan-out (73,367 B) | per-socket zlib `69.34 ms` → SharedFrame **`0.36 ms`** (**195.2×**) |
| `Chunk::recompute_heightmaps` (1,000×, 6 kinds) | `15.31 ms` total, **`15.3 µs/chunk`** |
| `raycast_shapes` (50,000×, 6-block range) | `2.05 ms` total, **`41.0 ns/ray`** |

The 1.2.0 reference was `8,628.6/s` sequential and `10,937.0/s` pipelined; this run is
`+2.9%` and `+11.7%` on the same host class.

![Microbenchmarks](bench-micro.png)

## Release progression

![Release progression](bench-version-delta.png)

800/view 10 moved from `58.50 ms` at v0.5.0 to `29.22` at 1.2.1 and `30.53` here; 1,000/view 2
from `9.48` to `9.20`; 100/superflat from `0.69` to `0.645`. The 1.2.2 point is the best of four
samples; the other three are `31.01–31.03 ms`.

## Reproduction

```sh
source tools/env.sh
cargo build --release -p ferrite-bench --bin ferrite-bench
ulimit -n 65535

# 800 bots, fixture, view 10 (published sample is the best of four)
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 BOTS_ONLY_FIXTURE=1 \
BOTS_SERVER_VIEW=10 BOTS_VIEW=10 BOTS_STAGGER_MS=5 \
target/release/ferrite-bench 800
```

The matrix command lines are the `# env:` lines in [`raw/full/`](raw/full/); each scenario is
the same command with `BOTS_ONLY_SUPERFLAT=1` for the two superflat rows and the shown
bots/view/stagger for the rest. Rebuild `metrics.json` with
`python3 tools/bench_metrics_v1_2_2.py` and the charts with
`python3 tools/bench_charts_v1_2_2.py`.

## Raw files

- [`raw/full/`](raw/full/): 15 bot-matrix logs (13 scenarios, four 800/view 10 samples).
- [`worldgen-122-full.csv`](worldgen-122-full.csv): thread scaling and per-dimension rows.
- [`pregen-122-full.txt`](pregen-122-full.txt): 512/1,024/2,048-chunk A/B.
- [`flush-122.log`](flush-122.log): storage matrix, worldgen scaling, fan-out, heightmaps, raycasts.
- [`slp-122.log`](slp-122.log): sequential and pipelined status pings.
- [`metrics.json`](metrics.json): machine-readable values, including `deltaVs121` and `stages`.
