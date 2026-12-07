# Ferrite v1.0.6 (MC 26.3 / Proto 777) — Benchmark & Optimization Report

Measured on `v1.0.6` (2026-12-07) on a shared 12-vCPU `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`).
Raw logs live in [`raw/`](raw/), machine-readable metrics in [`metrics.json`](metrics.json), and charts are rendered by [`tools/bench_charts_v1_0_6.py`](../../../tools/bench_charts_v1_0_6.py).

![Ferrite v1.0.6 overview](bench-overview.png)

---

## 4-Version Progression (`v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6`)

![Version progression](bench-version-delta.png)

| Benchmark | `v0.5.0` | `v1.0.0` | `v1.0.5` | **`v1.0.6`** | Total (`v0.5.0 → v1.0.6`) |
|---|---:|---:|---:|---:|---:|
| **800-bot extreme · view 10** avg / `p99` | `58.50 / 105.59 ms` | `51.84 / 97.69 ms` | `47.62 / 79.24 ms` | **`46.43 / 81.02 ms`** | **▼ `-20.6%` / `-23.3%`** (**sub-50 ms!**) |
| **800-bot extreme · view 6** avg / `p99` | `22.15 / 57.39 ms` | `22.19 / 51.69 ms` | `16.87 / 40.60 ms` | **`16.31 / 36.54 ms`** | **▼ `-26.4%` / `-36.3%`** |
| **400-bot extreme · view 10** avg / `p99` | `38.48 / 76.29 ms` | `38.83 / 74.12 ms` | `35.13 / 63.19 ms` | **`33.93 / 64.20 ms`** | **▼ `-11.8%` / `-15.8%`** |
| **400-bot extreme · view 6** avg / `p99` | `14.21 / 42.18 ms` | `14.54 / 45.28 ms` | `11.35 / 32.28 ms` | **`11.21 / 32.62 ms`** | **▼ `-21.1%` / `-22.7%`** |
| **600-bot extreme · view 2** avg / `p99` | `7.60 / 26.82 ms` | `6.95 / 24.49 ms` | `6.28 / 21.67 ms` | **`5.66 / 19.86 ms`** | **▼ `-25.5%` / `-26.0%`** |
| **1,000-bot extreme · view 2** avg / `p99` / RSS | `9.48 / 36.53 ms` | `10.63 / 37.86 ms` | `8.67 / 27.00 ms` (`996 MiB`) | **`8.71 / 28.78 ms`** (**`923 MiB`**) | **▼ `-8.1%` / `-21.2%`** (**923 MiB!**) |
| **100-bot superflat** avg / `p99` | `0.69 / 1.72 ms` | `0.66 / 1.65 ms` | `0.63 / 1.29 ms` | **`0.51 / 0.76 ms`** | **▼ `-26.1%` / `-55.8%`** |
| **400-bot fixture** avg / RSS | `4.66 ms / 459 MiB` | `4.67 ms / 456 MiB` | `4.58 ms / 432 MiB` | **`4.53 ms / 418 MiB`** | **▼ `-2.8%` / `-9.0%` RSS** |
| **Anvil 4-region parallel (LZ4)** | `55.60 ms` | `54.82 ms` | `40.83 ms` | **`34.12 ms`** | **▼ `-38.6%`** |
| **`.fworld` v3 LZ4 full save (64 ch)** | `56.40 ms` | `55.90 ms` | `55.27 ms` | **`48.90 ms`** | **▼ `-13.3%`** |
| **200-player chunk fan-out (`SharedFrame`)** | `0.36 ms` (`189.8×`) | `0.53 ms` (`163.2×`) | `0.36 ms` (`195.9×`) | **`0.36 ms`** (**`207.8×`**) | **207.8× vs per-socket zlib** |

---

## Engineering Optimization Log (`v1.0.5 → v1.0.6`)

### 1. Shared Precomputed `SHARED_VIS` & Single Merged Batch per Viewer (`ferrite-entity/src/tracker.rs`)
- **Problem**: In `track_arc_batched`, all 8 worker threads independently built their own `chunk_vis` maps, repeating `v.chunks.contains(&chunk)` across all 800 viewers up to 8× per tick, and then delivered up to 8 separate `Outbound::Batch(pkts.to_vec())` channel sends per viewer per tick.
- **Fix**: Precomputed `SHARED_VIS` once for all unique entity chunks before dispatching workers (shared read-only across all threads, cutting `HashSet` lookups by **-87.5%**), and merged worker batches via `Vec::append` so each viewer receives **at most one `on_batch` send per tick**.
- **Measured impact**: `800v10 region-tick/track-entities` dropped **`8.56 → 8.12 ms/tick` (-5.2%)**, `800v6 p99` dropped **`40.60 → 36.54 ms` (-10.0%)**, and `1,000v2` peak RSS dropped **`995.7 → 922.8 MiB` (-73 MiB)**.

### 2. Run-Coalesced `framed_moves_buf` Copy & Zero-Departure Skip (`global.rs`)
- **Fix**: Coalesced contiguous byte ranges in `framed_moves_buf` into 1–2 bulk `extend_from_slice` (`AVX2/ERMS memcpy`) calls per observer instead of ~999 tiny 18-byte copies, and tracked `kept_seen` so the `seen.words` departure pass is skipped completely whenever `kept_seen == prev_seen_len`.

### 3. Zero-Alloc Command Entity Snapshot Equipment Check (`entity_index.rs`, `equipment.rs`)
- **Problem**: `EntityIndex::prepare_sync` cloned `data.equipment` and allocated a temporary `ferrite_nbt::Compound` via `drop_chances_to_nbt().is_some()` for every entity on every tick.
- **Fix**: Added zero-alloc `Equipment::has_custom_drop_chances()` and skipped equipment cloning entirely when an entity has empty equipment and default drop chances.
- **Measured impact**: `region-tick/finish` dropped **`1.185 → 1.100 ms/tick` (-7.2%)** at `800v10` and **`171.6 → 151.3 ms` (-11.8%)** at `1,000v2`.

### 4. Lock-Reduced Light/Heightmap Reads & Villager-Absent Guard (`anvil.rs`, `fluid.rs`, `random_tick.rs`, `region.rs`)
- **Fix**: Collapsed `AnvilChunkSource::light_level` from 2 shard read locks (`sky_light` + `brightness`) to 1 (`brightness`); added `ChunkReadCache::heightmap_y` so `TickBlocks::rain_at` and `RegionRandomWorld::motion_blocking_top` read heightmaps directly from cached `Arc<Chunk>` with zero shard locks; gated all 6 villager tick helpers in `tick_mobs_with_env` on `has_villager`.
- **Measured impact**: `800v10 region-tick/entities` dropped **`18.21 → 17.35 ms/tick` (-4.7%)**, pushing `800 bots · view 10` further down to **`46.43 ms`** (**-20.6%** vs `v0.5.0`) and `400 bots · view 10` to **`33.93 ms`**.

---

## 1. Bot Concurrency (`bots`, 30 s walk, server view 2)

![Bot concurrency](bench-bots.png)

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 bots | superflat | `3.67 / 9.2 ms` | **`0.510 ms`** | **`0.759 ms`** | **`128.3 MiB`** |
| 100 bots | fixture | `3.85 / 10.1 ms` | `2.003 ms` | **`10.317 ms`** | **`194.7 MiB`** |
| 400 bots | superflat | `4.14 / 31.8 ms` | `1.960 ms` | **`10.337 ms`** | **`288.1 MiB`** |
| 400 bots | fixture | `4.59 / 28.9 ms` | **`4.528 ms`** | `18.818 ms` | **`417.7 MiB`** |

---

## 2. Pure-Rust Worldgen & Storage

![Worldgen scaling](bench-worldgen.png)

| Metric | `v1.0.6` Result |
|---|---:|
| Dimension 12T (128 ch × 3) — Overworld / Nether / End | `88.4` / **`208.0`** / **`1,626.1 ch/s`** |
| Anvil 4-region parallel (LZ4) / serial (Zlib) | **`34.12 ms`** / **`60.77 ms`** |
| `.fworld` v3 LZ4 full save / incremental (4 ch) / cold load | **`48.90 ms`** / `1.65 ms` / `0.23 ms` |
| `.fworld` v3 Zlib full save / incremental (4 ch) / cold load | `55.98 ms` / `2.11 ms` / **`0.20 ms`** |
| 200-player chunk fan-out (`SharedFrame`) | `74.81 ms` → **`0.36 ms`** (**207.8×**) |
| Status listener — sequential / pipelined | `7,806.8` / `10,867.3 req/s` |
