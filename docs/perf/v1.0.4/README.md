# Ferrite v1.0.4 (MC 26.3 / Proto 777) — Benchmark & Optimization Report

Measured on `v1.0.4` (2026-12-06) on a shared 12-vCPU `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`).
Raw logs live in [`raw/`](raw/), machine-readable metrics in [`metrics.json`](metrics.json), and charts are rendered by [`tools/bench_charts_v1_0_4.py`](../../../tools/bench_charts_v1_0_4.py).

![Ferrite v1.0.4 overview](bench-overview.png)

---

## 4-Version Progression (`v0.5.0 → v1.0.0 → v1.0.1 → v1.0.4`)

![Version progression](bench-version-delta.png)

| Benchmark | `v0.5.0` | `v1.0.0` | `v1.0.1` | **`v1.0.4`** | Total (`v0.5.0 → v1.0.4`) |
|---|---:|---:|---:|---:|---:|
| **400-bot extreme · view 6** avg / `p99` | `14.21 / 42.18 ms` | `14.54 / 45.28 ms` | `13.62 / 38.12 ms` | **`11.64 / 33.44 ms`** | **▼ `-18.1%` / `-20.7%`** |
| **800-bot extreme · view 6** avg / `p99` | `22.15 / 57.39 ms` | `22.19 / 51.69 ms` | `18.28 / 45.55 ms` | **`18.22 / 45.47 ms`** | **▼ `-17.7%` / `-20.8%`** |
| **800-bot extreme · view 2** avg / `p99` | `9.29 / 31.75 ms` | `7.71 / 25.35 ms` | `8.36 / 31.55 ms` | **`7.88 / 23.87 ms`** | **▼ `-15.2%` / `-24.8%`** |
| **800-bot extreme · 1 ms storm** avg / `p99` | `8.37 / 30.06 ms` | `8.82 / 30.13 ms` | `8.79 / 28.50 ms` | **`7.66 / 28.13 ms`** | **▼ `-8.5%` / `-6.4%`** |
| **800-bot extreme · idle** avg / RSS | `4.95 ms / 596 MiB` | `4.49 ms / 561 MiB` | `4.53 ms / 562 MiB` | **`3.90 ms / 490 MiB`** | **▼ `-21.2%` / `-17.8%`** |
| **400-bot fixture** avg / `p99` / RSS | `4.661 / 18.24 ms` | `4.674 / 18.35 ms` | `4.626 / 16.13 ms` | **`4.599 / 16.30 ms`** (`426 MiB`) | **▼ `-1.3%` / `-10.6%`** |
| **Overworld worldgen (12T, 256 ch × 5)** | `89.3 ch/s` | `92.2 ch/s` | `92.0 ch/s` | **`94.5 ch/s`** (max `95.7`) | **▲ `+5.8%`** |
| **Nether worldgen (12T, 128 ch × 3)** | `197.6 ch/s` | `197.7 ch/s` | `201.5 ch/s` | **`219.4 ch/s`** | **▲ `+11.0%`** |
| **End worldgen (12T, 128 ch × 3)** | `1,531.0 ch/s` | `1,562.7 ch/s` | `1,585.5 ch/s` | **`1,611.3 ch/s`** | **▲ `+5.2%`** |
| **Status listener — pipelined** | `10,909.6 req/s` | `12,045.9 req/s` | `12,184.9 req/s` | **`12,240.5 req/s`** | **▲ `+12.2%`** |
| **200-player chunk fan-out (`SharedFrame`)** | `0.36 ms` (`189.8×`) | `0.53 ms` (`163.2×`) | `0.34 ms` (`197.1×`) | **`0.45 ms`** (**`209.1×`**) | **209.1× vs per-socket zlib** |
| **`.fworld` v3 LZ4 incremental (4 ch)** | `1.28 ms` | `1.53 ms` | `1.34 ms` | **`1.27 ms`** | **▼ `-0.8%`** |

---

## Engineering Optimization Log (`v1.0.1 → v1.0.4`)

### 1. Batched Chunk Frame Streaming (`anvil.rs`, `region.rs`)
- **Problem**: `Player::chunks_tick` called `ChunkSource::get_frame(x, z, biome)` one chunk at a time (up to 64× per player per tick = up to 51,200 calls/tick at 800 bots), causing 51k shard read-lock acquisitions plus cross-core atomic cache-line bouncing on `self.clock`, `self.stats.lookups`, `self.stats.hits`, and `self.biome_hint`.
- **Fix**: Added `ChunkSource::get_frames_batch` grouping queued coordinates into thread-local shard buckets, taking at most 1 shared read lock per non-empty shard and performing a single atomic clock/stats update per batch while preserving exact spiral order and `require_first` semantics.
- **Measured impact**: `400-bot view 6` dropped from `13.62 ms → 11.64 ms` (**-14.5%**), `800-bot view 2` `p99` dropped from `31.55 ms → 23.87 ms` (**-24.3%**).

### 2. Zero-Lock-Hold Chunk Unloading & Allocation Elimination (`region.rs`)
- **Problem**: `Player::refresh_chunks` held the global `self.tracking` mutex across all `ForgetChunk` packet encodings, channel sends, and plugin callbacks. Inside `chunks_tick`, `self.plugins.clone()` cloned `Arc<PluginHost>` per chunk and allocated a duplicate `sent: Vec<(i32, i32)>` even when no moving pistons existed.
- **Fix**: Moved `ForgetChunk` sends, `self.loaded.remove`, and plugin notifications outside the `self.tracking` lock; hoisted `self.plugins.as_ref()`; eliminated the duplicate `sent` allocation and skipped `moving_piston_replay` when `moving_pistons.is_empty()`.

### 3. 16-Way Sharded Worldgen Caches (`rust_gen.rs`)
- **Problem**: Four hot Overworld/Nether worldgen caches (`floors`, `portal_spills`, `portal_terrain`, `prebuilt`) used single global `std::sync::Mutex<HashMap<...>>` with SipHash and whole-cache `clear()` cliffs across 12 worker threads.
- **Fix**: Migrated `floors` to `ShardedOnceCache` and `portal_spills`/`portal_terrain`/`prebuilt` to a 16-way `ShardedMap` (`[parking_lot::RwLock<FxMap<K, V>>; 16]`) with per-shard bounded eviction.
- **Measured impact**: 12T Overworld rose `92.0 → 94.5 ch/s` (128-ch `84.3 → 88.3 ch/s`, **+4.7%**), Nether rose `201.5 → 219.4 ch/s` (**+8.9%**), End rose `1,585.5 → 1,611.3 ch/s`.

### 4. Lock-Free-Style Network Caches & Zero-Alloc Short-Write (`ferrite-net`)
- **Fix**: Switched `CONFIG_INIT_CACHE`, `CONFIG_WIRE_CACHE`, and `StatusState` (`players`, `cached_wire`) from `std::sync::Mutex`/`std::sync::RwLock` to `parking_lot::RwLock`; eliminated the `data[..written].to_vec()` heap allocation on encrypted short writes in `wire.rs` by reusing `scratch`.
- **Measured impact**: Pipelined SLP reached an all-time high of **`12,240.5 req/s`** (**+12.2%** vs `v0.5.0`); 800-bot 1 ms join storm improved `8.79 ms → 7.66 ms` (**-12.9%**).

### 5. Pre-Sized `.fworld` Compression Buffers (`ferrite-world/src/fworld.rs`)
- **Fix**: Pre-sized `ZlibEncoder` and `GzEncoder` output buffers with `Vec::with_capacity(raw.len() / 2 + 64)` instead of `Vec::new()`, eliminating repeated reallocations per chunk flush.
- **Measured impact**: `.fworld` v3 Zlib full save (64 ch) improved `71.06 ms → 50.21 ms` (**-29.3%** vs `v1.0.1`), LZ4 incremental flush dropped to **`1.27 ms`**.

---

## 1. Bot Concurrency (`bots`, 30 s walk, server view 2)

![Bot concurrency](bench-bots.png)

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 bots | superflat | `3.77 / 11.5 ms` | **`0.651 ms`** | **`1.60 ms`** | `131.2 MiB` |
| 100 bots | fixture | `4.03 / 10.6 ms` | **`2.014 ms`** | `10.86 ms` | **`196.7 MiB`** |
| 400 bots | superflat | `4.21 / 37.0 ms` | `2.138 ms` | `11.19 ms` | `310.5 MiB` |
| 400 bots | fixture | `4.69 / 29.5 ms` | **`4.599 ms`** | `16.30 ms` | **`425.8 MiB`** |

---

## 2. Pure-Rust Worldgen & Storage

![Worldgen scaling](bench-worldgen.png)

| Metric | `v1.0.4` Result |
|---|---:|
| Overworld scaling (1T / 4T / 8T / 12T, 256 ch × 5) | `18.2` / `59.9` / `84.6` / **`94.5 ch/s`** (max `95.7`) |
| Dimension 12T (128 ch × 3) — Overworld / Nether / End | **`88.3`** / **`219.4`** / **`1,611.3 ch/s`** |
| `.fworld` v3 LZ4 full save / incremental (4 ch) / cold load | **`53.42 ms`** / **`1.27 ms`** / `0.25 ms` |
| `.fworld` v3 Zlib full save / incremental (4 ch) / cold load | **`50.21 ms`** / `2.01 ms` / **`0.20 ms`** |
| 200-player chunk fan-out (`SharedFrame`) | `93.65 ms` → **`0.45 ms`** (**209.1×**) |
| Status listener — sequential / pipelined | `8,765.8` / **`12,240.5 req/s`** |
