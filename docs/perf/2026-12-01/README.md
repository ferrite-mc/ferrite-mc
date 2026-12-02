# Ferrite `v1.2.0` (MC 26.3) — Comprehensive Benchmark Report (2026-12-02)

Measured on `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz` (12 logical CPUs, 62 GiB RAM, Linux, OpenJDK `25.0.5.1`, `rustc` Edition 2024 with `lto = "fat"`, `codegen-units = 1`, `mimalloc`).
All servers were tested on **Minecraft Java 26.3 (Protocol 777)** with `online-mode = false`, `compression-threshold = 256`, `view-distance = 8` (comparison harness) or `view-distance = 10` (`bots` E2E).

![Ferrite vs Pumpkin, Folia, Paper, Vanilla 26.3 Detailed Comparison](bench-servers.png)
![Bot concurrency](bench-bots.png)
![Worldgen scaling](bench-worldgen.png)
![Engine hot paths](bench-hotpaths.png)

Charts are rendered by [`tools/bench_charts.py`](../../../tools/bench_charts.py) from the values in
this report. The older `detailed-comparison.png` remains as a historical image.

## 1. Optimization Summary (`v1.0` → `v1.1.0` → Latest `main`)

| Optimization | Target Crate / File | Measured Impact |
|---|---|---|
| **Lazy `RuntimeRegistry` block tables + `Arc<BlockState>`** | [registry.rs](../../../crates/ferrite-world/src/registry.rs) | Idle RSS `188.7 MB → 81.7 MB →` **`44.0 MB`** (`-76.7%`, **32.9% lower than Pumpkin**); Cold Boot `670.3 ms → 108.2 ms →` **`69.0 ms`** (`-89.7%`, **2.11× faster than Pumpkin**) |
| **Lazy `cached_vanilla()` on first `LoginStart`** | [lib.rs](../../../crates/ferrite-net/src/lib.rs) | Zero idle synchronized-registry RAM; first login overlaps registry load with auth/compression |
| **Lazy parallel worldgen feature & dimension loading** | [rust_gen.rs](../../../crates/ferrite-server/src/game/rust_gen.rs), [rust_ore_features.rs](../../../crates/ferrite-server/src/game/rust_ore_features.rs) | Eliminated 13× redundant JSON parses; parallel 17-step table load via `std::thread::scope` |
| **Dense slot `SeenSet` + zero-alloc flat `framed_moves_buf` + `Outbound::FramedBytes`** | [global.rs](../../../crates/ferrite-server/src/game/global.rs), [game.rs](../../../crates/ferrite-net/src/game.rs), [lib.rs](../../../crates/ferrite-net/src/lib.rs) | Eliminated per-pair UUID hashing, ~2,400/tick `Arc<SharedFrame>` allocs, and cross-core refcount contention; 400-bot `global-tick/entity-tracking` `1,552.9 ms →` **`1,357.3 ms`** (`-12.6%`) / `superflat` **`1,233.7 ms`** (`-11.2%`) |
| **Pooled `TrackScratch` + single-thread viewer batching** | [tracker.rs](../../../crates/ferrite-entity/src/tracker.rs) | 400-bot `region-tick/track-entities` `646.6 ms →` **`320.1 ms`** (**2.02× faster / -50.5%**) |
| **Lock-free `ride::RIDE_COUNT` + `Player.shoulder_loaded` + `TickBlocks` portal/egg + bitset pressure plates** | [ride.rs](../../../crates/ferrite-server/src/game/ride.rs), [region.rs](../../../crates/ferrite-server/src/game/region.rs), [redstone.rs](../../../crates/ferrite-server/src/game/redstone.rs), [mob_spawner.rs](../../../crates/ferrite-server/src/game/mob_spawner.rs) | 400-bot `fixture` avg MSPT `4.517 ms →` **`3.944 ms`** (`-12.7%`), `region-tick/players` self `635 ms →` **`562.2 ms`** (`-11.5%`) |

## 2. Detailed 5-Way Server Comparison (`seed=0` Wild World, `view-distance=8`)

| Metric | **Ferrite (Latest `main`)** | **Folia 26.3** *(12-01)* | Pumpkin 0.2.2 *(11-25)* | Paper 26.3 *(11-25)* | Vanilla 26.3 *(11-25)* |
|---|---:|---:|---:|---:|---:|
| **Cold Boot Ready (3-run median)** | **`69.0 ms`** *(67.6–91.6)* | 11,645.8 ms *(11,637–12,124)* | 145.6 ms | 13,331.4 ms | 9,106.0 ms |
| **Idle `VmRSS` / Threads** | **`44.0 MB`** *(52 th)* | 2,254.8 MB *(75 th)* | 65.6 MB | 2,209.9 MB | 1,735.9 MB |
| **SLP `c=1` (1 proc, 400 reqs)** † | **`3,384.4/s`** *(p50 0.204 / p99 0.314 ms)* | 1,425.3/s *(p50 0.592 / p99 1.031 ms)* | 3,492.1/s *(p50 0.228)* | 976.5/s *(p50 0.902)* | 1,139.6/s *(p50 0.747)* |
| **SLP `c=32` (4 procs, 4k reqs)** | **`14,854.8/s`** *(p50 1.367 / p99 2.350 ms)* | 8,643.2/s *(p50 2.574 / p99 9.333 ms)* | — | — | — |
| **SLP `c=64` (1 proc, 4k reqs)** | **`6,493.4/s`** *(p50 5.793 / p99 11.753 ms)* | 5,531.1/s *(p50 7.188 / p99 16.070 ms)* | 6,241.0/s *(p50 7.278)* | 4,917.3/s *(p50 10.247)* | 5,131.0/s *(p50 8.791)* |
| **SLP `c=64` (4 procs, 8k reqs)** | **`16,069.5/s`** *(p50 2.592 / p99 3.720 ms)* | 13,098.6/s *(p50 3.337 / p99 8.311 ms)* | — | — | — |
| **SLP `c=256` (4 procs, 12k reqs)** | **`13,176.5/s`** *(p50 9.052 / p99 41.270 ms)* | 13,663.7/s *(p50 10.697 ms)* | — | — | — |
| **20 Bots Peak RSS / Join `p50` (`p99`)** † | **`129.8 MB`** / 53.1 ms *(70.2 ms)* | 2,450.9 MB / 2,886.0 ms *(11-25)* | 225.3 MB / **28.6 ms** | 2,460.9 MB / 1,491.6 ms | 1,899.1 MB / 1,861.4 ms |
| **50 Bots Peak RSS / Join `p50` (`p99`)** | **`132.8 MB`** / **`47.8 ms`** *(63.2 ms)* | 2,471.2 MB / 1,697.1 ms *(11-25)* | 405.2 MB / 74.7 ms | 2,518.1 MB / 424.4 ms | 1,994.7 MB / 148.9 ms |
| **100 Bots Join `p50` / `p90` / `p99`** | **`45.59 / 54.73 / 60.82 ms`** | 3,427.2 / — / 6,571.3 ms *(11-25)* | 113.98 / — / 219.90 ms | 602.62 / — / 2,526.74 ms | 181.73 / — / 730.64 ms |
| **100 Bots Peak `VmRSS`** | **`142.8 MB`** | 2,526.9 MB *(11-25)* | 625.0 MB | 2,585.6 MB | 2,095.3 MB |

† The 20-bot join and SLP `c=1` rows predate the 1.0.0 registry-prewarm and pipelined
status fixes. §6 has the before/after on the repo harness.

## 3. E2E Multi-Bot Concurrency & Per-Stage Tick Breakdown (`bots`, 30 s walk)

| Workload / Bots | Joined / Walked | Join `p50` / `p99` | Avg MSPT (`p50` / `p90` / `p99` / `max`) | RSS | Cache Hit | Throughput |
|---|---:|---:|---:|---:|---:|---:|
| **`superflat` 100 Bots** | **100 / 100** | **56.3 / 62.2 ms** | **`0.551 ms`** *(0.517 / 0.745 / 0.890 / 1.037)* | **154.0 MiB** | **98.6%** | `2.18 MiB/s` |
| **`fixture` 100 Bots** | **100 / 100** | **48.8 / 51.8 ms** | **`1.828 ms`** *(1.314 / 3.063 / 10.208 / 16.501)* | **270.6 MiB** | **97.4%** | `3.47 MiB/s` |
| **`superflat` 400 Bots** | **400 / 400** | **65.1 / 1,106.0 ms** | **`1.460 ms`** *(1.423 / 1.646 / 2.118 / 6.485)* | **307.6 MiB** | **99.8%** | `32.54 MiB/s` |
| **`fixture` 400 Bots** | **400 / 400** | **59.3 / 1,084.6 ms** | **`3.882 ms`** *(3.314 / 5.727 / 12.619 / 25.155)* | **571.2 MiB** | **99.9%** | `36.46 MiB/s` |

### 400-Bot `fixture` Per-Stage Tick Timings (`686 ticks`)

| Stage | `v1.1.0` | **`v1.2.0`** | Change |
|---|---:|---:|---:|
| `global-tick/entity-tracking` | `1,552.9 ms` | **`1,327.7 ms`** | **-14.5%** |
| `region-tick/entities` | `899.2 ms` | **`916.8 ms`** | ~0% |
| `region-tick/players` (self) | `635.0 ms` | **`400.5 ms`** | **-36.9%** |
| `region-tick/track-entities` | `646.6 ms` | **`462.2 ms`** | **-28.5%** |
| `region-tick/gravity-redstone` | `297.4 ms` | **`270.9 ms`** | **-8.9%** |
| `region-tick/buttons-and-block-updates` | `80.2 ms` | **`75.8 ms`** | -5.5% |
| `region-fluids` | `16.8 ms` | **`16.4 ms`** | -2.4% |

## 4. Pure-Rust Worldgen Multi-Core Scaling (`worldgen_bench`, Full 26.3 Features + 20 Structures)

### Overworld Thread Scaling (`256 chunks × 5 reps`)

| Threads | Median `chunks/s` | Min–Max | Speedup | Efficiency | `p50` ms/chunk | `p99` ms/chunk |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | `23.7` | `13.3–24.6` | `1.00×` | `100.0%` | `39.02 ms` | `69.24 ms` |
| 2 | `45.9` | `45.2–46.3` | `1.94×` | `96.9%` | `39.98 ms` | `74.88 ms` |
| 4 | `81.7` | `74.8–91.7` | `3.45×` | `86.3%` | `43.77 ms` | `102.95 ms` |
| 8 | `111.9` | `106.8–113.9` | `4.73×` | `59.1%` | `65.29 ms` | `134.28 ms` |
| **12** | **`123.3`** | `119.3–124.0` | **`5.21×`** | `43.4%` | `83.62 ms` | `242.52 ms` |

### Dimension Throughput (`128 chunks × 3 reps`)

| Dimension | `1T` | `4T` | **`12T`** | `12T` ms/chunk |
|---|---:|---:|---:|---:|
| **Overworld** | `22.0 ch/s` | `72.1 ch/s` | **`108.7 ch/s`** | `9.20 ms` |
| **Nether** | `51.0 ch/s` | `143.9 ch/s` | **`234.3 ch/s`** | `4.27 ms` |
| **The End** | `301.3 ch/s` | `1,070.4 ch/s` | **`1,695.6 ch/s`** | `0.59 ms` |

## 5. Storage Matrix & Core Engine Microbenchmarks (`flush_bench`)

| Benchmark | Measured Result |
|---|---|
| **Anvil 1-region serial (Zlib / LZ4)** *(64 Rust-worldgen chunks)* | `58.05 ms` / `53.26 ms` (`1.09×`) |
| **Anvil 4-region parallel (Zlib / LZ4)** *(64 chunks)* | `59.06 ms` / **`34.08 ms`** (`1.70×`) |
| **`.fworld` `FWRD` v3 (LZ4)** *(64 chunks)* | full **`51.72 ms`** (`1.12×`) · incr (4/64) **`1.17 ms`** · cold load **`0.19 ms`** · full decode **`1.11 ms`** (`654 KiB`) |
| **`.fworld` `FWRD` v3 (Zlib / Gzip)** *(64 chunks)* | full `64.46 / 53.23 ms` · incr `1.90 / 1.94 ms` · cold load **`0.17 ms`** (`628 KiB`) |
| **200-Player Chunk Fan-out (`SharedFrame`, 62,397 B)** | per-socket zlib `62.21 ms` → **`0.32 ms`** (**192.5× speedup**) |
| **`1,000×` `Chunk::recompute_heightmaps` (6 kinds)** | `17.59 ms` total (**`17.6 µs/chunk`**) |
| **`50,000×` Lazy DDA `raycast_shapes` (6-block range)** | `1.86 ms` total (**`37.2 ns/ray`**) |

## 6. 1.0.0 Join & Status Pipeline Follow-up (`2026-12-02`)

![Join and status pipeline fixes](bench-fixes.png)

Measured after the v1.2.0 run on the v1.0.0 tree with the repo harnesses
(`crates/ferrite-server/examples/bots.rs` and `status_load.rs`). The external harness
behind section 2 is not bundled, so the five-way columns keep their original values; the
reference line for Pumpkin's 20-bot join `p50` (`28.62 ms`) is from that run.

| Workload | Before | 1.0.0 | Change |
|---|---:|---:|---:|
| **20 bots, superflat, 30 s walk — join `p50`** | `44.26 ms` | **`4.27 ms`** | **10.4× lower** |
| 20 bots — join `p99` | `45.11 ms` | **`21.13 ms`** | 2.1× lower |
| **SLP `c=1`, vanilla-style pipeline — req/s** | `9,887.1/s` | **`11,857.7/s`** | **+19.9%** |
| SLP `c=1`, sequential — req/s | `9,064.4/s` | `9,021.5/s` | within noise |

Method: 12-vCPU Xeon 8358, 20 bots with `BOTS_STAGGER_MS=2`, `BOTS_PROBES=0`,
`BOTS_ONLY_SUPERFLAT=1`; SLP runs 2,000 sequential connections, restarting the server
per run, with the pipelined client sending the handshake, `status_request` and
`ping_request` together. Server changes: the configuration registry prewarms before accept,
registry directories and 883 tag files load in parallel, and the status handler answers a
pipelined status+ping pair with one write (`crates/ferrite-net/src/registry.rs`,
`crates/ferrite-net/src/lib.rs`).
