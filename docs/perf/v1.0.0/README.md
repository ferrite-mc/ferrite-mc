# Ferrite v1.0.0 (MC 26.3 / Proto 777) — Benchmark Report

Measured on `bcadb2e5` (`v1.0.0`, 2026-12-06) on a shared 12-vCPU `Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust Edition 2024 `--release` (`lto = "fat"`, `codegen-units = 1`).
Raw logs live in [`raw/`](raw/), machine-readable metrics in [`metrics.json`](metrics.json), and charts are rendered by [`tools/bench_charts_v1_0_0.py`](../../../tools/bench_charts_v1_0_0.py).

> [!NOTE]
> The host is shared (1-minute load `5.11 → 7.97` during the standard suite). Previous `v0.5.0` baseline numbers are preserved unchanged in [`../2026-12-06/metrics.json`](../2026-12-06/metrics.json) for version-over-version tracking.

![Ferrite v1.0.0 overview](bench-overview.png)

---

## Version-by-Version Progression (`v0.5.0 → v1.0.0`)

![Version progression](bench-version-delta.png)

| Benchmark | `v0.5.0` (`2140fbf6`) | **`v1.0.0`** (`bcadb2e5`) | Delta |
|---|---:|---:|---:|
| Overworld worldgen (4T, 256 ch × 5) | `57.2 ch/s` | **`64.2 ch/s`** | **▲ `+12.2%`** |
| Overworld worldgen (12T, 256 ch × 5) | `92.0 ch/s` | **`92.2 ch/s`** | **▲ `+0.2%`** |
| Status listener — pipelined | `10,909.6 req/s` | **`12,045.9 req/s`** | **▲ `+10.4%`** |
| Status listener — sequential | `8,574.8 req/s` | **`9,347.8 req/s`** | **▲ `+9.0%`** |
| 400-bot superflat avg / `p99` MSPT | `2.166 / 11.596 ms` | **`2.072 / 9.645 ms`** | **▼ `-4.3%` / `-16.8%`** |
| 100-bot fixture peak RSS | `233.0 MiB` | **`201.7 MiB`** | **▼ `-13.4%`** |
| 100-bot superflat peak RSS | `146.8 MiB` | **`131.2 MiB`** | **▼ `-10.6%`** |
| `.fworld` v3 Zlib full save (64 ch) | `58.71 ms` | **`38.35 ms`** | **▼ `-34.7%`** |
| 800-bot extreme view 2 avg / `p99` MSPT | `9.29 / 31.75 ms` | **`7.71 / 25.35 ms`** | **▼ `-16.9%` / `-20.2%`** |
| 800-bot extreme view 10 avg / `p99` MSPT | `58.50 / 105.55 ms` | **`51.84 / 92.66 ms`** | **▼ `-11.4%` / `-12.2%`** |
| 200-bot extreme view 16 avg MSPT / RSS | `27.66 ms / 511 MiB` | **`25.36 ms / 447 MiB`** | **▼ `-8.3%` / `-12.5%`** |

Key `v1.0.0` optimizations driving these deltas:
- `TickPlayer` made `Copy` with slot-indexed `TickInput::senders` and reused `WorkerScratch::removed_ids`
- Zero-clone `&UnboundedSender<Signal>` borrows across `RegionFluidWorld`, `wake_loaded_chunks`, `tick_fluids`, `apply_fluid_place`, and `random_tick`
- Non-empty queue guards for neighbor updates, chunk seam wakes, and fire ticks + lazy `chunks_tick` buffers
- `DensityFunction::compute_batch_xz` expanded with `ShiftA`, `ShiftB`, and `Spline` + post-order 2D `Cached` node pre-warming across `5×5` cell corners

---

## 1. Bot Concurrency (`bots`, 30 s walk, server view 2)

![Bot concurrency](bench-bots.png)

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS | Cache hit |
|---|---|---:|---:|---:|---:|---:|
| 100 bots | superflat | `3.783 / 10.223 ms` | **`0.732 ms`** | `2.879 ms` | `131.2 MiB` | `99.4%` |
| 100 bots | fixture | `3.957 / 9.615 ms` | **`2.117 ms`** | `10.637 ms` | `201.7 MiB` | `99.5%` |
| 400 bots | superflat | `4.163 / 30.004 ms` | **`2.072 ms`** | `9.645 ms` | `283.6 MiB` | `99.8%` |
| 400 bots | fixture | `4.470 / 35.728 ms` | **`4.674 ms`** | `18.351 ms` | `444.3 MiB` | `99.8%` |

---

## 2. Pure-Rust Worldgen (`worldgen_bench`, seed 12345)

![Worldgen scaling](bench-worldgen.png)

| Dimension (128 ch × 3) | 1 Thread | 4 Threads | 12 Threads |
|---|---:|---:|---:|
| **Overworld** | `17.9 ch/s` | `56.2 ch/s` | **`85.1 ch/s`** (`92.2 ch/s` on 256-ch scaling; `100.2 ch/s` on 48-ch burst) |
| **Nether** | `42.5 ch/s` | `133.6 ch/s` | **`197.7 ch/s`** |
| **The End** | `339.6 ch/s` | `1,182.6 ch/s` | **`1,562.7 ch/s`** |

---

## 3. Storage, Fan-Out & Status Listener

| Path | `v1.0.0` Result |
|---|---:|
| `.fworld` v3 LZ4 full save / incremental (4 ch) / cold load | `66.53 ms` / **`1.53 ms`** / **`0.24 ms`** |
| `.fworld` v3 Zlib full save / incremental (4 ch) / cold load | **`38.35 ms`** / `2.45 ms` / **`0.18 ms`** |
| Anvil 4-region parallel LZ4 / Zlib (64 ch) | `54.83 ms` / `62.05 ms` |
| 200-player chunk fan-out (`SharedFrame`) | `86.87 ms` → **`0.53 ms`** (**163.2×**) |
| Lazy DDA raycast | **`53.9 ns/ray`** |
| Status listener — sequential / pipelined | `9,347.8` / **`12,045.9 req/s`** |
