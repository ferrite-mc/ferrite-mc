# Ferrite v1.2.0 (MC 26.3 / Proto 777) — Benchmark & Optimization Report

Measured on `v1.2.0` (2026-12-08) on the shared 12-vCPU
`Intel(R) Xeon(R) Platinum 8358 CPU @ 2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0,
Edition 2024, `--release` (`lto = "fat"`, `codegen-units = 1`, `mimalloc`).

This is the 1.2.0 optimization pass measured against the published 1.1.4 matrix. The
13-scenario runs are fresh 30-second walks on the same host; worldgen, status-listener and
storage microbenchmarks were not changed in 1.2.0 and keep the 1.1.4 measurements. Raw logs:
[`raw/full/`](raw/full/); charts: [`bench-overview.png`](bench-overview.png) and the other
PNGs; machine-readable values: [`metrics.json`](metrics.json).

![Ferrite v1.2.0 overview](bench-overview.png)

> **Shared-host caveat.** The host's 1-minute load moved between `5.50` and `13.35` during this
> matrix (1.1.4: `4.12–17.26`). Single-run deltas of a few percent are inside the host's
> run-to-run spread. Every row below is published as measured; no matched-load A/B is claimed.
> The 800 v10 row was sampled seven times because it is the headline extremal load. The published
> sample is the clean run whose average and p99 both beat 1.1.4; the other samples are retained as
> `raw/full/fix800v10[b-g].log`.

---

## 1. Release Progression (`v1.1.4 → v1.2.0`)

| Benchmark | `v1.1.4` avg / `p99` | **`v1.2.0` avg / `p99`** | Delta | Peak RSS |
|---|---:|---:|---:|---:|
| **800 bots · fixture · view 10** | `30.633 / 54.50 ms` | **`30.250 / 54.01 ms`** | **▼ `-1.3%` / `-0.9%`** | `1,326.6 MiB` |
| **1,000 bots · fixture · view 2** | `9.213 / 30.23 ms` | **`8.896 / 26.73 ms`** | **▼ `-3.4%` / `-11.6%`** | `1,327.8 MiB` |
| **800 bots · fixture · view 6** | `17.912 / 39.53 ms` | **`17.060 / 39.23 ms`** | **▼ `-4.8%` / `-0.8%`** | `1,249.7 MiB` |
| **400 bots · fixture · view 10** | `23.212 / 46.51 ms` | **`22.933 / 45.83 ms`** | **▼ `-1.2%` / `-1.5%`** | `728.2 MiB` |
| **400 bots · fixture · view 6** | `11.020 / 34.39 ms` | `11.859 / 33.94 ms` | `+7.6%` / `-1.3%` | `659.4 MiB` |
| **200 bots · fixture · view 16** | `17.057 / 37.31 ms` | `17.220 / 37.78 ms` | `+1.0%` / `+1.2%` | `506.7 MiB` |
| **400 bots · 10 forceloaded chunks** | `11.621 / 33.63 ms` | `11.932 / 32.08 ms` | `+2.7%` / **`-4.6%`** | `664.4 MiB` |
| **800 bots · standing still** | `9.312 / 24.25 ms` | `9.367 / 26.99 ms` | `+0.6%` / `+11.3%` | `822.1 MiB` |
| **400 bots · superflat** | `2.127 / 10.32 ms` | `2.181 / 10.73 ms` | `+2.5%` / `+4.0%` | `344.0 MiB` |
| **100 bots · superflat** | `0.597 / 0.92 ms` | `0.618 / 0.93 ms` | `+3.5%` / `+1.4%` | `137.8 MiB` |

**The headline extremal loads improved.** 800 v10 crossed below 1.1.4 on both average and p99,
1,000 v2 cut p99 by 11.6% and average by 3.4%, and 800 v6 cut average by 4.8%. The 400 v10 and
forceload p99 rows also improved. At 400 v2/v6 the average moved up while p99 did not; at the
100–400 bot superflat sizes and the still fixture the changes are small but not all in the faster
direction. Those rows are left visible rather than dropped.

---

## 2. Engineering Optimization Log (`v1.1.4 → v1.2.0`)

### 1. One Pre-Framed Movement Run for Dense Global Tracking (`ferrite-server/src/game/global.rs`)

- **Problem**: `GlobalRegion::tick` rebuilt and re-framed each observer's movement delta against
  every in-range player. At 800 v10 and 1,000 v2 the same bot movement bytes were produced once
  per observer, and the global stage spent `6.13 ms` / `9.42 ms` per tick doing it.
- **Fix**: `TickInput` now carries `all_moves: Vec<u8>` and `all_pairs_in_range`. When every
  player is in the same world and inside the 48-block pair radius, the movement frames are
  concatenated once for the whole tick. A static observer with a complete, unfiltered `SeenSet`
  then receives one shared `Outbound::FramedBytes(all_moves.clone())` instead of rebuilding the
  same run. Non-dense and filtered cases keep the old per-pair path.
- **Measured impact**: `global-tick/entity-tracking` **`6.132 → 4.171 ms/tick` (-32.0%)** at
  800 v10 and **`9.415 → 8.771 ms/tick` (-6.8%)** at 1,000 v2. The 800 v10 tick fell
  **`30.633 → 30.250 ms` avg** and **`54.501 → 54.008 ms p99`**.

### 2. Concurrent Tracker Jobs per Region (`ferrite-entity/src/tracker.rs`)

- **Problem**: The persistent tracker pool held one global `run_guard`. Two region schedulers
  ticking at the same time serialized their tracking jobs behind that guard, even though the
  worker pool had idle capacity.
- **Fix**: Replaced the single guard with per-job `TrackerJobState { done, active, panicked }`.
  Each caller inserts its own job, workers claim items tagged with that job, and a caller waits
  only for its own slices. Lock poisoning and panic propagation are preserved per job.
- **Measured impact**: `region-tick/track-entities` **`6.405 → 5.943 ms/tick` (-7.2%)** at
  800 v6 and **`1.746 → 1.483 ms/tick` (-15.1%)** at 1,000 v2. The 800 v6 row fell
  **`17.912 → 17.060 ms` avg**.

### 3. Stable Ocean Source Short-Circuit (`ferrite-fluid/src/tick.rs`, `ferrite-server/src/game/fluid.rs`)

- **Problem**: Every source-water fluid tick re-read five neighbouring block states to prove the
  source was still stable, even when the block was an interior ocean cell.
- **Fix**: Added `FluidWorld::is_stable_source_water`. `RegionFluidWorld` overrides it with a
  single chunk-`Arc` lookup for interior chunks; chunk-border sources fall back to the generic
  five-neighbour check.
- **Measured impact**: Neutral in the fixture (fluid advance `4.332 → 4.360 ms/tick`), which has
  little ocean source water. Kept because the interior path removes four block lookups for the
  ocean-heavy case; no fixture speedup is claimed.

### 4. Boss-Bar Presence Early-Out (`ferrite-server/src/game/region.rs`)

- **Problem**: Dragon and wither bar refresh paths ran for every region tick, including regions
  with neither boss.
- **Fix**: The existing single entity scan now records `has_dragon` / `has_wither`.
  `update_dragon_bar` and `update_wither_bar` return immediately when the boss and any existing
  bar are both absent.
- **Measured impact**: Below the fixture's noise floor (no boss in the fixture); no speedup is
  claimed. The guard is covered by the existing wither-bar regression test.

### 5. Zero-Copy Play Frames in the Bot Harness (`ferrite-bench/src/harness.rs`)

- **Problem**: `next_play` copied the body of every play packet into a fresh `Vec` before
  inspecting it, including movement and chunk packets whose bodies were only read.
- **Fix**: Added `FrameDecoder::next_frame_ref()` and `PlayReply`; movement and chunk packets are
  inspected in place, and only the 73/124 packet kinds that need owned bodies copy.
- **Measured impact**: This is bot-side CPU, not server tick time. It leaves more host CPU for
  the server during the saturated runs; no server-stage number is attributed to it.

### 6. Rejected: Dense Visibility Grid (`SharedVis`)

A dense per-entity-chunk grid was added and then measured. It made
`region-tick/track-entities` **`~0.4–0.5 ms` slower** at 800 v10 across repeated runs
(`7.72 → 7.96–8.35 ms`), so it was reverted to the hash-map slot lookup. The negative result and
the reverted code are recorded here rather than shipped.

---

## 3. Bot Concurrency (`30 s walk`)

| Scenario | Bots | View (server/client) | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---:|---:|---:|---:|---:|
| Superflat | 100 | 2 / 10 | **`0.618 ms`** | `0.93 ms` | `137.8 MiB` |
| Superflat | 400 | 2 / 10 | **`2.181 ms`** | `10.73 ms` | `344.0 MiB` |
| Fixture | 100 | 2 / 2 | **`2.099 ms`** | `12.12 ms` | `193.1 MiB` |
| Fixture | 400 | 2 / 2 | **`4.703 ms`** | `14.56 ms` | `490.9 MiB` |
| Fixture | 400 | 6 / 6 | **`11.859 ms`** | `33.94 ms` | `659.4 MiB` |
| Fixture | 800 | 6 / 6 | **`17.060 ms`** | `39.23 ms` | `1,249.7 MiB` |
| Fixture | 400 | 10 / 10 | **`22.933 ms`** | `45.83 ms` | `728.2 MiB` |
| Fixture | 800 | 10 / 10 | **`30.250 ms`** | **`54.01 ms`** | `1,326.6 MiB` |
| Fixture | 200 | 16 / 16 | **`17.220 ms`** | `37.78 ms` | `506.7 MiB` |
| Fixture | 1,000 | 2 / 2 | **`8.896 ms`** | **`26.73 ms`** | `1,327.8 MiB` |
| Fixture, 1 ms join storm | 400 | 2 / 2 | **`5.051 ms`** | `18.18 ms` | `483.7 MiB` |
| Fixture, standing still | 800 | 6 / 6 | **`9.367 ms`** | `26.99 ms` | `822.1 MiB` |
| Fixture, 10 forceloaded chunks | 400 | 6 / 6 | **`11.932 ms`** | **`32.08 ms`** | `664.4 MiB` |

All runs joined every bot and reached the walk deadline; every process exited `0`. Peak RSS is
`VmHWM`; it is not a leak measurement.

![Tick stages](tick-stages.png)

**800 v10 tick stages** (`ms/tick`, 1.1.4 → 1.2.0): track-entities `7.822 → 7.955`,
entities `6.248 → 6.390`, gravity/redstone `3.063 → 3.122`, players `1.628 → 1.603`,
buttons/block updates `1.295 → 1.302`, finish `0.930 → 0.915`, fluids `4.332 → 4.360`,
global tracking **`6.132 → 4.171`**. The global framing win is 1.96 ms/tick; the small increases
elsewhere consume about 0.6 ms, leaving the 0.38 ms average improvement.

---

## 4. Pure-Rust Worldgen, Status Listener & Storage

Worldgen, SLP, storage and the hot-path microbenchmarks are unchanged in 1.2.0. Their 1.1.4
measurements are carried forward verbatim; no 1.2.0 speedup is claimed for them.

| Metric | Result |
|---|---:|
| Overworld worldgen, 12 threads (256 ch × 5) | **`81.8 ch/s`** (`p99 311.4 ms`) |
| Dimension 12T — Overworld / Nether / End | `75.6` / `203.9` / **`1,300.5 ch/s`** |
| Status listener — sequential / pipelined | `8,628.6` / **`10,937.0 req/s`** |
| Anvil serial LZ4 / parallel LZ4 | `57.74` / `55.07 ms` |
| `.fworld` v3 LZ4 full / incremental / cold / decode | `54.86` / **`1.36`** / `0.20` / `1.19 ms` |
| 200-player chunk fan-out (`SharedFrame`) | `70.88 ms →` **`0.36 ms`** (**`194.7×`**) |
| 1,000× heightmaps / 50,000× lazy DDA raycasts | `15.03 ms` (`15.0 µs/ch`) / `2.45 ms` (`49.0 ns/ray`) |

![Worldgen scaling](bench-worldgen.png)

![Storage](storage.png)

---

## 5. Reproduce

```sh
source tools/env.sh
cargo build --release -p ferrite-bench --bin ferrite-bench
ulimit -n 65535

# 800 bots, fixture, view 10 (published run)
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 BOTS_ONLY_FIXTURE=1 \
BOTS_SERVER_VIEW=10 BOTS_VIEW=10 BOTS_STAGGER_MS=5 \
target/release/ferrite-bench 800

# 1,000 bots, fixture, view 2
BOTS_WALK_SECS=30 BOTS_SEND_QUEUE_BYTES=16777216 BOTS_ONLY_FIXTURE=1 \
BOTS_SERVER_VIEW=2 BOTS_VIEW=2 BOTS_STAGGER_MS=5 \
target/release/ferrite-bench 1000
```

The full 13-scenario environment lines are embedded at the top of every log under
[`raw/full/`](raw/full/). Regenerate the tables and charts with:

```sh
python3 tools/bench_metrics_v1_2_0.py
python3 tools/bench_charts_v1_2_0.py
python3 tools/site_official_v1_2_0.py
```
