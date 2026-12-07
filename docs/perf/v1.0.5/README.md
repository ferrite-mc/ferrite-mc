# Ferrite v1.0.5 (MC 26.3 / Proto 777) — Benchmark & Optimization Report

Measured on `v1.0.5` (2026-12-07) on a shared 12-vCPU `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`).
Raw logs live in [`raw/`](raw/), machine-readable metrics in [`metrics.json`](metrics.json), and charts are rendered by [`tools/bench_charts_v1_0_5.py`](../../../tools/bench_charts_v1_0_5.py).

![Ferrite v1.0.5 overview](bench-overview.png)

---

## 4-Version Progression (`v0.5.0 → v1.0.0 → v1.0.4 → v1.0.5`)

![Version progression](bench-version-delta.png)

| Benchmark | `v0.5.0` | `v1.0.0` | `v1.0.4` | **`v1.0.5`** | Total (`v0.5.0 → v1.0.5`) |
|---|---:|---:|---:|---:|---:|
| **800-bot extreme · view 10** avg / `p99` | `58.50 / 105.59 ms` | `51.84 / 97.69 ms` | `52.43 / 90.58 ms` | **`47.62 / 79.24 ms`** | **▼ `-18.6%` / `-25.0%`** (**sub-50 ms!**) |
| **1,000-bot extreme · view 2** avg / `p99` / RSS | `9.48 / 36.53 ms` | `10.63 / 37.86 ms` | `9.31 / 31.64 ms` | **`8.67 / 27.00 ms`** (**`996 MiB`**) | **▼ `-8.5%` / `-26.1%`** (**sub-1 GiB!**) |
| **800-bot extreme · view 6** avg / `p99` | `22.15 / 57.39 ms` | `22.19 / 51.69 ms` | `18.22 / 45.47 ms` | **`16.87 / 40.60 ms`** | **▼ `-23.8%` / `-29.3%`** |
| **400-bot extreme · view 6** avg / `p99` | `14.21 / 42.18 ms` | `14.54 / 45.28 ms` | `11.64 / 33.44 ms` | **`11.35 / 32.28 ms`** | **▼ `-20.1%` / `-23.5%`** |
| **800-bot extreme · view 2** avg / `p99` | `9.29 / 31.75 ms` | `7.71 / 25.35 ms` | `7.88 / 23.87 ms` | **`7.39 / 22.84 ms`** | **▼ `-20.5%` / `-28.1%`** |
| **800-bot extreme · idle** avg / `p99` / RSS | `4.95 ms / 596 MiB` | `4.49 ms / 561 MiB` | `3.90 / 19.50 ms` | **`3.43 / 17.79 ms`** (**`392 MiB`**) | **▼ `-30.7%` / `-34.2%` RSS** |
| **400-bot superflat** avg / `p99` | `2.38 / 12.71 ms` | `2.15 / 11.44 ms` | `2.14 / 11.19 ms` | **`1.89 / 10.76 ms`** | **▼ `-20.6%` / `-15.3%`** |
| **100-bot superflat** avg / `p99` | `0.69 / 1.72 ms` | `0.66 / 1.65 ms` | `0.65 / 1.60 ms` | **`0.63 / 1.29 ms`** | **▼ `-8.7%` / `-25.0%`** |
| **End worldgen (12T, 128 ch × 3)** | `1,531.0 ch/s` | `1,562.7 ch/s` | `1,611.3 ch/s` | **`1,792.1 ch/s`** | **▲ `+17.1%`** |
| **Status listener — sequential / pipelined** | `8,547 / 10,910 req/s` | `8,690 / 12,046 req/s` | `8,766 / 12,241 req/s` | **`9,015 / 11,417 req/s`** | **▲ `+5.5%` / `+4.6%`** |
| **200-player chunk fan-out (`SharedFrame`)** | `0.36 ms` (`189.8×`) | `0.53 ms` (`163.2×`) | `0.45 ms` (`209.1×`) | **`0.36 ms`** (**`195.9×`**) | **195.9× vs per-socket zlib** |

---

## Engineering Optimization Log (`v1.0.4 → v1.0.5`)

### 1. Compact Bitset `SeenSet` & 12-Core Scaling in Global Player Tracking (`global.rs`)
- **Problem**: Profiler traces showed `global-tick/entity-tracking` consuming **8,299 ms** (55% of all tick work at `1,000 bots · view 2`) and **6,355 ms** at `800 bots · view 10`. Each observer's `SeenSet` stored 64-byte `Option<SeenEntry>` structs (`Uuid` + `Pose` + `active_pos`), totaling **64 MiB** across 1,000 observers (thrashing L2/L3 cache on every tick) while capping worker scaling at 8 of 12 cores (`n_players / 128`).
- **Fix**: Replaced `SeenSet` with a dense `Vec<u64>` bitset (**128 bytes/observer = 128 KiB total — 500× smaller, resident in L2 cache**), relying on the invariant that `GlobalRegion::tick` delivers every movement delta to every in-range observer and `leave` clears departed slots. Replaced `active` Vec scanning with hardware `tzcnt` (`trailing_zeros`) departure pruning, shrunk `framed_moves` entries from 64 B to `(u32, u32)` (8 B), eliminated per-pair `Pose`/`Uuid` comparisons, and scaled worker dispatch to `n_players.div_ceil(80).clamp(2, max_threads)` to saturate all 12 cores.
- **Measured impact**: `global-tick/entity-tracking` dropped **`8,299 ms → 5,674 ms` (-31.6%)** at `1,000v2` and **`6,355 ms → 3,532 ms` (-44.4%)** at `800v10`.

### 2. Persistent Scoped Worker Pool for Entity Tracker (`ferrite-entity/src/tracker.rs`)
- **Problem**: `track_arc_batched` spawned up to 8 OS threads via `std::thread::scope` on every single tick (`~5,360` OS thread spawns/30 s), allocating and destroying 8 fresh `TrackScratch` structs and `6,400` per-viewer `Vec`s per tick.
- **Fix**: Replaced `std::thread::scope` with a lazy-initialized persistent `TrackerPool` (`ferrite-tracker-0..N`) that keeps each worker's `TrackScratch` and `SingleBatchBuf` warm across ticks, runs chunk 0 on the calling thread, and uses `try_lock()` so concurrent multi-region ticks never block or oversubscribe cores.
- **Measured impact**: `1,000v2 region-tick/track-entities` dropped **`1,302 ms → 1,014 ms` (-22.1%)**.

### 3. Branch-and-Bound Pruning & Zero-Alloc Spread in Fluid Ticking (`ferrite-fluid/src/tick.rs`)
- **Problem**: `FluidTicks::slope` recursively searched all 4 directions up to depth 4 (`3^4` branches) without pruning against the current `best` slope or skipping when a depth-0 hole was already found; each flowing fluid tick also heap-allocated `choices`/`spreads` `Vec`s and looked up vanilla lava-reaction block IDs by name.
- **Fix**: Added exact branch-and-bound depth pruning (`limit.min(best)` and `max_depth = max_depth.min(best - 1)`), skipped `slope` entirely when `best == 0`, replaced the two heap `Vec`s with 4-element stack arrays, and cached `stone`/`soul_soil`/`blue_ice`/`obsidian`/`cobblestone`/`basalt` state IDs in `OnceLock<u32>`.

### 4. Expanded Single-Pass Entity Presence Bitmask & Idle Guards (`region.rs`, `command_block.rs`)
- **Problem**: Even in regions with zero item frames, orbs, falling blocks, TNT, fangs, fireworks, ender eyes, lightning bolts, or dolphins, `tick_redstone`, `tick_command_blocks`, and the post-AI entity tail scanned `self.entities` and locked `ctx.rules` on every tick.
- **Fix**: Expanded the single contiguous `EntityData` presence pass to cover 16 entity categories (`item_frame`, `orb`, `falling`, `tnt`, `fang`, `firework`, `eye`, `lightning`, `dolphin`, etc.), gated `item_frame_outputs` and all 9 post-AI entity ticks with `spawned_during_tick` safety fallback, and added an `is_empty()` early return to `tick_command_blocks`.
- **Measured impact**: `800v10 region-tick/entities` dropped **`21.81 → 18.21 ms/tick` (-16.5%)** and `gravity-redstone` dropped **`3.70 → 3.41 ms/tick` (-7.9%)**, pushing **`800 bots · view 10`** below the **50 ms (20 TPS)** budget for the first time (**`47.62 ms`**)!

---

## 1. Bot Concurrency (`bots`, 30 s walk, server view 2)

![Bot concurrency](bench-bots.png)

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 bots | superflat | `3.72 / 10.3 ms` | **`0.629 ms`** | **`1.29 ms`** | **`129.8 MiB`** |
| 100 bots | fixture | `3.82 / 9.9 ms` | **`1.897 ms`** | **`10.81 ms`** | `204.5 MiB` |
| 400 bots | superflat | `4.19 / 33.4 ms` | **`1.890 ms`** | **`10.76 ms`** | `315.2 MiB` |
| 400 bots | fixture | `4.64 / 29.8 ms` | **`4.584 ms`** | `17.13 ms` | `432.3 MiB` |

---

## 2. Pure-Rust Worldgen & Storage

![Worldgen scaling](bench-worldgen.png)

| Metric | `v1.0.5` Result |
|---|---:|
| Dimension 12T (128 ch × 3) — Overworld / Nether / End | **`89.3`** / `199.0` / **`1,792.1 ch/s`** |
| Anvil 4-region parallel (LZ4) / serial (LZ4) | **`40.83 ms`** / **`54.90 ms`** |
| `.fworld` v3 LZ4 full save / incremental (4 ch) / cold load | `55.27 ms` / **`1.38 ms`** / `0.24 ms` |
| `.fworld` v3 Zlib full save / incremental (4 ch) / cold load | `55.70 ms` / `2.06 ms` / **`0.20 ms`** |
| 200-player chunk fan-out (`SharedFrame`) | `70.53 ms` → **`0.36 ms`** (**195.9×**) |
| Heightmap recompute (1,000×) / Lazy DDA raycast (50,000×) | **`15.10 ms`** (`15.1 µs/ch`) / **`2.06 ms`** (`41.2 ns/ray`) |
| Status listener — sequential / pipelined | **`9,014.7`** / `11,417.4 req/s` |
