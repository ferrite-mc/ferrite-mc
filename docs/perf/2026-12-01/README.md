# Ferrite `v1.0.0` (MC 26.3) — Comprehensive Benchmark Report (2026-12-01)

Measured on `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz` (12 logical CPUs, 62 GiB RAM, Linux, OpenJDK `25.0.5.1`, `rustc` Edition 2024 with `lto = "fat"`, `codegen-units = 1`, `mimalloc`).
All servers were tested on **Minecraft Java 26.3 (Protocol 777)** with `online-mode = false`, `compression-threshold = 256`, `view-distance = 8` (for the 5-way comparison) or `view-distance = 10` (for `bots` 50/200/400).

![Ferrite v1.0.0 vs Pumpkin, Folia, Paper, Vanilla 26.3 Detailed Comparison](detailed-comparison.svg)

## 1. 5-Way Server Comparison (`seed=0` Wild World, `view-distance=8`, `2026-12-01`)

Targets: **Ferrite `v1.0.0`** (measured `2026-12-01`: `fworld` + full 26.3 pure-Rust worldgen with all 20 non-Jigsaw structures + `--lighting-pool` + `mimalloc`), compared against same-host baselines from [`2026-11-25`](../2026-11-25/README.md): **Pumpkin 0.2.2+26.3-26.60** (Rust), **Folia 26.3** (build 28, `-Xms2G -Xmx4G`), **Paper 26.3** (build 262, `-Xms2G -Xmx4G`), **Vanilla 26.3** (`-Xms2G -Xmx4G`).

| Metric | Ferrite `v1.0.0` (Rust) | Pumpkin 0.2.2 (Rust) | Folia 26.3 (Java) | Paper 26.3 (Java) | Vanilla 26.3 (Java) |
|---|---:|---:|---:|---:|---:|
| **Cold Boot Ready** | **670.3 ms** | **145.6 ms** | 12,758.2 ms | 13,331.4 ms | 9,106.0 ms |
| **Idle RSS** | 188.68 MB | **65.55 MB** | 2,131.01 MB | 2,209.87 MB | 1,735.89 MB |
| **SLP `c=1` (200 reqs)** | **3,540.7/s** (`p50 0.208 ms`) | 3,492.1/s (`p50 0.228 ms`) | 925.3/s (`p50 0.939 ms`) | 976.5/s (`p50 0.902 ms`) | 1,139.6/s (`p50 0.747 ms`) |
| **SLP `c=32` (500 reqs)** | **6,620.6/s** (`p50 3.033 ms`) | 5,806.7/s (`p50 3.583 ms`) | 4,663.3/s (`p50 6.658 ms`) | 3,660.2/s (`p50 7.062 ms`) | 3,760.7/s (`p50 6.401 ms`) |
| **SLP `c=64` (2,000 reqs)** | **6,376.7/s** (`p50 6.219 ms`) | 6,241.0/s (`p50 7.278 ms`) | 4,614.5/s (`p50 10.834 ms`) | 4,917.3/s (`p50 10.247 ms`) | 5,131.0/s (`p50 8.791 ms`) |
| **20 Bots Play Enter (`p50` / Peak RSS)** | 48.53 ms / **246.09 MB** | **28.62 ms** / 225.32 MB | 2,885.95 ms / 2,450.87 MB | 1,491.55 ms / 2,460.91 MB | 1,861.44 ms / 1,899.05 MB |
| **50 Bots Play Enter (`p50` / Peak RSS)** | **45.88 ms** / **244.15 MB** | 74.74 ms / 405.24 MB | 1,697.07 ms / 2,471.20 MB | 424.39 ms / 2,518.08 MB | 148.93 ms / 1,994.67 MB |
| **100 Bots Play Enter (`p50` / `p99`)** | **45.53 / 61.85 ms** *(100/100)* | 113.98 / 219.90 ms *(100/100)* | 3,427.23 / 6,571.28 ms *(100/100)* | 602.62 / 2,526.74 ms *(100/100)* | 181.73 / 730.64 ms *(100/100)* |
| **100 Bots Peak RSS** | **257.04 MB** | 624.95 MB | 2,526.85 MB | 2,585.61 MB | 2,095.33 MB |

**Key `v1.0.0` vs `2026-11-25` highlights**:
- **100-bot Peak RSS dropped by `-53.3%`** (`550.45 MB → 257.04 MB` — **2.4× lower than Pumpkin** and **10.1× lower than Paper**).
- **100-bot Play Enter** stays flat at **`45.53 ms` p50 / `61.85 ms` p99** (**2.5× faster than Pumpkin**, **13.2× faster than Paper**, **75.3× faster than Folia**).

## 2. `ferrite-server v1.0.0` E2E Concurrency (`bots`, `view=10`, `BOTS_LIGHTING_POOL=1`)

| Workload / Bots | Joined / Walked | Join `p50` / `p99` | Avg / `p99` MSPT | RSS | CPU | Throughput |
|---|---:|---:|---:|---:|---:|---:|
| **`superflat` 50 Bots** | 50 / 50 | **57.775 / 58.005 ms** | **0.411 / 0.645 ms** | **143.1 MiB** | 12.2% | 0.58 MiB/s |
| **`fixture` 50 Bots** | 50 / 50 | **46.678 / 49.201 ms** | **1.494 / 8.653 ms** | **271.3 MiB** | 17.5% | 1.19 MiB/s |
| **`superflat` 200 Bots** | 200 / 200 | **64.464 / 1,079.5 ms** | **0.977 / 1.768 ms** | **251.3 MiB** | 89.5% | 8.23 MiB/s |
| **`fixture` 200 Bots** | 200 / 200 | **53.978 / 60.123 ms** | **2.856 / 11.533 ms** | **434.7 MiB** | 108.3% | 10.80 MiB/s |
| **`superflat` 400 Bots** | 400 / 400 | **44.4 / 51.9 ms** | **1.912 / 2.580 ms** | **335.6 MiB** | — | 32.52 MiB/s |
| **`fixture` 400 Bots** | 400 / 400 | **44.3 / 63.4 ms** | **4.434 / 11.599 ms** | **602.4 MiB** | — | 36.45 MiB/s |

- `superflat` MSPT improved by **`-27%` to `-32%`** across 50 / 200 / 400 bots vs `2026-11-25` (`0.601 → 0.411 ms`, `1.339 → 0.977 ms`, `2.816 → 1.912 ms`).

## 3. Pure-Rust Worldgen & Engine Microbenchmarks (`worldgen_bench` + `flush_bench`, `2026-12-01`)

- **`worldgen_bench` (Full 26.3 features + all 20 non-Jigsaw structures)**:
  - Overworld (256 chunks × 5 reps): `1T` **23.4/s** → `4T` **86.1/s** (`91.8%` eff.) → `12T` **125.0/s** (`5.33×` scaling)
  - Nether (`12T`): **235.8/s** (`4.24 ms/chunk`) · The End (`12T`): **1,518.0/s** (`0.66 ms/chunk`)
- **`flush_bench` (64 dirty chunks)**:
  - `.fworld FWRD v3 (LZ4)` full save: **4.80 ms** (**2.30×** vs serial Anvil Zlib `11.04 ms`), incremental (4/64 dirty): **1.50 ms**, cold load: **0.18 ms**
  - 200-player chunk fan-out (`SharedFrame`): **0.42 ms** (**168.4×** speedup vs per-socket zlib)
  - `Chunk::recompute_heightmaps`: **20.5 µs/chunk** · `raycast_shapes`: **38.0 ns/ray**
