# Ferrite `v1.1.0` (MC 26.3) — Comprehensive Benchmark Report (2026-12-01)

Measured on `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz` (12 logical CPUs, 62 GiB RAM, Linux, OpenJDK `25.0.5.1`, `rustc` Edition 2024 with `lto = "fat"`, `codegen-units = 1`, `mimalloc`).
All servers were tested on **Minecraft Java 26.3 (Protocol 777)** with `online-mode = false`, `compression-threshold = 256`, `view-distance = 8` (comparison harness) or `view-distance = 10` (`bots` E2E).

![Ferrite v1.1.0 vs Pumpkin, Folia, Paper, Vanilla 26.3 Detailed Comparison](detailed-comparison.svg)

## 1. Key `v1.1.0` Performance Optimizations

1. **`Arc<RuntimeRegistryInner>` + `Arc<BlockState>` sharing** ([registry.rs](../../../crates/ferrite-world/src/registry.rs)): eliminated per-state duplicate `String` + `BTreeMap` clones and trimmed hash/vec capacity (`shrink_to_fit()`), cutting idle RSS from `188.7 MB` → **`81.7 MB`** (`-56.7%`).
2. **Lazy parallel worldgen feature & dimension loading** ([rust_gen.rs](../../../crates/ferrite-server/src/game/rust_gen.rs), [rust_ore_features.rs](../../../crates/ferrite-server/src/game/rust_ore_features.rs)): Nether/End generators and all 17 vanilla placed-feature step tables initialize lazily via `OnceLock` + `std::thread::scope`, with `overworld.json` / `nether.json` parsed once instead of 13× (`HashSet` deduplication). Cold boot dropped from `670.3 ms` → **`108.2 ms`** (`-83.9%`, faster than Pumpkin's `145.6 ms`).
3. **First-join background gameplay preloading** ([mod.rs](../../../crates/ferrite-server/src/game/mod.rs), [crafting.rs](../../../crates/ferrite-server/src/game/crafting.rs)): deferred `crafting`, `drops`, and `recipe_unlock` initialization off server boot into background threads on first player join.
4. **Hot-path fanout & framing**: shared `encode_for_fanout` in `GlobalRegion::leave` / `chat_session`, 12-thread `global-tick/entity-tracking` scaling (`>= 48` players), O(1) pointer+length favicon fingerprinting in `ferrite-net`, and direct `read_buf` framing in `read_packet` / `read_uncompressed_range`.

## 2. Detailed Multi-Server Comparison (`seed=0` Wild World, `view-distance=8`, `2026-12-01`)

| Metric | **Ferrite `v1.1.0`** | **Folia 26.3** *(12-01)* | Pumpkin 0.2.2 *(11-25)* | Paper 26.3 *(11-25)* | Vanilla 26.3 *(11-25)* |
|---|---:|---:|---:|---:|---:|
| **Cold Boot Ready (3-run median)** | **108.2 ms** *(107.1–108.2)* | 11,645.8 ms *(11,637–12,124)* | 145.6 ms | 13,331.4 ms | 9,106.0 ms |
| **Idle RSS / Threads** | **81.7 MB** *(53 th)* | 2,254.8 MB *(75 th)* | **65.6 MB** | 2,209.9 MB | 1,735.9 MB |
| **SLP `c=1` (400 reqs)** | **3,198.5/s** *(p50 0.224 / p99 0.308 ms)* | 1,425.3/s *(p50 0.592 / p99 1.031 ms)* | 3,492.1/s *(p50 0.228)* | 976.5/s *(p50 0.902)* | 1,139.6/s *(p50 0.747)* |
| **SLP `c=32` (4 procs, 4k reqs)** | **14,549.1/s** *(p50 1.390 / p99 1.791 ms)* | 8,643.2/s *(p50 2.574 / p99 9.333 ms)* | — | — | — |
| **SLP `c=64` (1 proc)** | **6,200.4/s** *(p50 5.926 / p99 12.951 ms)* | 5,531.1/s *(p50 7.188 / p99 16.070 ms)* | 6,241.0/s *(p50 7.278)* | 4,917.3/s *(p50 10.247)* | 5,131.0/s *(p50 8.791)* |
| **SLP `c=64` (4 procs, 8k reqs)** | **15,303.3/s** *(p50 2.590 / p99 3.809 ms)* | 13,098.6/s *(p50 3.337 / p99 8.311 ms)* | — | — | — |
| **SLP `c=256` (4 procs, 12k reqs)** | **13,723.6/s** *(p50 8.812 ms)* | 13,663.7/s *(p50 10.697 ms)* | — | — | — |
| **20 Bots Peak RSS / Join `p50`** | **158.1 MB** / 51.5 ms | 2,450.9 MB / 2,886.0 ms *(11-25)* | 225.3 MB / **28.6 ms** | 2,460.9 MB / 1,491.6 ms | 1,899.1 MB / 1,861.4 ms |
| **50 Bots Peak RSS / Join `p50`** | **160.7 MB** / **47.0 ms** | 2,471.2 MB / 1,697.1 ms *(11-25)* | 405.2 MB / 74.7 ms | 2,518.1 MB / 424.4 ms | 1,994.7 MB / 148.9 ms |
| **100 Bots Join `p50` / `p99`** | **53.26 / 97.76 ms** | 3,427.2 / 6,571.3 ms *(11-25)* | 113.98 / 219.90 ms | 602.62 / 2,526.74 ms | 181.73 / 730.64 ms |
| **100 Bots Peak RSS** | **171.8 MB** | 2,526.9 MB *(11-25)* | 625.0 MB | 2,585.6 MB | 2,095.3 MB |
| **200 Bots Join `p50` / `p99`** | **48.42 / 85.22 ms** *(23.51 MiB/s)* | — | — | — | — |

## 3. `ferrite-server v1.1.0` E2E Concurrency (`bots`, `view=10`, `BOTS_LIGHTING_POOL=1`)

| Workload / Bots | Joined / Walked | Join `p50` / `p99` | Avg / `p99` MSPT | RSS | Throughput |
|---|---:|---:|---:|---:|---:|
| **`superflat` 400 Bots** | **400 / 400** | **82.0 / 1,119.1 ms** | **1.871 / 2.692 ms** | **319.5 MiB** | `32.51 MiB/s` |
| **`fixture` 400 Bots** | **400 / 400** | **64.6 / 1,096.0 ms** | **4.517 / 13.122 ms** | **519.2 MiB** | `36.49 MiB/s` |

## 4. Pure-Rust Worldgen & Engine Microbenchmarks (`worldgen_bench` + `flush_bench`, `2026-12-01`)

- **`worldgen_bench` (Full 26.3 features + all 20 non-Jigsaw structures)**:
  - Overworld (256 chunks × 5 reps): `1T` **23.8/s** (`p50 38.11 ms`) → `5T` **102.8/s** (`86.3%` eff.) → `12T` **122.5/s** (`5.14×` scaling)
  - Nether (`12T`): **240.0/s** (`4.167 ms/chunk`) · The End (`12T`): **1,713.8/s** (`0.583 ms/chunk`)
- **`flush_bench` (64 dirty chunks)**:
  - `.fworld FWRD v3 (LZ4)` full save: **4.47 ms** (**2.64×** vs serial Anvil Zlib `11.79 ms`), incremental (4/64 dirty): **1.20 ms**, cold load: **0.20 ms**
  - 200-player chunk fan-out (`SharedFrame`, `62,397 B`): per-socket zlib `60.98 ms` → **`0.31 ms`** (**198.1×** speedup)
  - `1,000×` `Chunk::recompute_heightmaps`: **23.4 µs/chunk** · `50,000×` `raycast_shapes`: **35.0 ns/ray**
