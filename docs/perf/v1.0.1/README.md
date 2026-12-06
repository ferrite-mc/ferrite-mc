# Ferrite v1.0.1 (MC 26.3 / Proto 777) — Benchmark Report

Measured on `v1.0.1` (2026-12-06) on a shared 12-vCPU `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`).
Raw logs live in [`raw/`](raw/), machine-readable metrics in [`metrics.json`](metrics.json), and charts are rendered by [`tools/bench_charts_v1_0_1.py`](../../../tools/bench_charts_v1_0_1.py).

![Ferrite v1.0.1 overview](bench-overview.png)

---

## Version-by-Version Progression (`v0.5.0 → v1.0.0 → v1.0.1`)

![Version progression](bench-version-delta.png)

| Benchmark | `v0.5.0` | `v1.0.0` | **`v1.0.1`** | Total (`v0.5.0 → v1.0.1`) |
|---|---:|---:|---:|---:|
| **800-bot extreme · view 10** avg / `p99` | `58.50 / 105.55 ms` | `51.84 / 92.66 ms` | **`49.81 / 87.81 ms`** | **▼ `-14.8%` / `-16.8%`** |
| **800-bot extreme · view 6** avg / `p99` | `22.15 / 57.39 ms` | `22.19 / 51.69 ms` | **`18.28 / 45.55 ms`** | **▼ `-17.5%` / `-20.6%`** |
| **1,000-bot extreme · view 2** avg / `p99` | `9.48 / 36.53 ms` | `10.63 / 39.19 ms` | **`8.96 / 28.50 ms`** | **▼ `-5.5%` / `-22.0%`** |
| **400-bot extreme · view 10** avg MSPT | `38.48 ms` | `38.83 ms` | **`35.67 ms`** | **▼ `-7.3%`** |
| **200-bot extreme · view 16** avg / `p99` | `27.66 / 47.98 ms` | `25.36 / 43.67 ms` | **`25.57 / 41.89 ms`** | **▼ `-7.6%` / `-12.7%`** |
| **400-bot fixture** avg / `p99` MSPT | `4.661 / 18.24 ms` | `4.674 / 18.35 ms` | **`4.626 / 16.13 ms`** | **▼ `-0.8%` / `-11.6%`** |
| **Status listener** — pipelined | `10,909.6 req/s` | `12,045.9 req/s` | **`12,184.9 req/s`** | **▲ `+11.7%`** |
| **200-player chunk fan-out** (`SharedFrame`) | `0.36 ms` (`189.8×`) | `0.53 ms` (`163.2×`) | **`0.34 ms`** (**`197.1×`**) | **▼ `-5.6%`** |

Key `v1.0.1` optimizations driving these gains:
- **Entity Tracker (`ferrite-entity/src/tracker.rs`)**: O(1) `Pairing::viewer_hint` index cache + merged single-pass `seen_by` resolution, eliminating ~720k `HashMap` lookups/tick at 800 bots × 300 entities.
- **Entity AI (`ferrite-entity/src/{ai,mob}.rs`)**: `TargetGrid::look_at_within` + 32-block safe-radius fast path in `nearest_despawn_dist_sqr`, removing O(mobs × players) full player scans.
- **Global Player Tracking (`ferrite-server/src/game/global.rs`)**: `framed_buf.reserve(reserve_hint)` on the primary `has_framed` path + `WorkerScratch` 3×3 spatial-cell neighbor cache (`last_cell`/`cell_near`), avoiding 9 `FxHashMap` lookups per observer.
- **Region Tick Idle Guards (`ferrite-server/src/game/{region,dispenser}.rs`)**: Empty `dispensers` early return, single-region fast path skipping `CROSS_REGION_VIEWER_META` lock and entity bounding scan.

---

## 1. Bot Concurrency (`bots`, 30 s walk, server view 2)

![Bot concurrency](bench-bots.png)

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 bots | superflat | `3.73 / 11.7 ms` | **`0.759 ms`** | `2.90 ms` | `131.6 MiB` |
| 100 bots | fixture | `3.92 / 9.4 ms` | **`1.962 ms`** | `10.57 ms` | `200.8 MiB` |
| 400 bots | superflat | `4.21 / 30.9 ms` | **`2.093 ms`** | `11.06 ms` | `294.7 MiB` |
| 400 bots | fixture | `4.67 / 36.0 ms` | **`4.626 ms`** | **`16.13 ms`** | `448.8 MiB` |

---

## 2. Pure-Rust Worldgen & Storage

![Worldgen scaling](bench-worldgen.png)

| Metric | `v1.0.1` Result |
|---|---:|
| Overworld scaling (1T / 4T / 8T / 12T, 256 ch × 5) | `18.1` / `57.8` / `82.2` / **`92.0 ch/s`** |
| Dimension 12T (128 ch × 3) — Overworld / Nether / End | `84.3` / **`201.5`** / **`1,585.5 ch/s`** |
| `.fworld` v3 LZ4 full save / incremental (4 ch) / cold load | `55.13 ms` / **`1.34 ms`** / **`0.23 ms`** |
| 200-player chunk fan-out (`SharedFrame`) | `67.01 ms` → **`0.34 ms`** (**197.1×**) |
| Lazy DDA raycast | **`40.4 ns/ray`** |
| Status listener — sequential / pipelined | `8,630.6` / **`12,184.9 req/s`** |
