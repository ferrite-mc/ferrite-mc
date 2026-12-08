# Ferrite v1.0.9 (MC 26.3 / Proto 777) — Full Benchmark Report

Measured on `v1.0.9` (2026-12-07/08) on a shared 12-vCPU `Intel(R) Xeon(R) Platinum 8358 CPU @
2.60GHz`, 62 GiB RAM, Linux, Rust 1.100.0 Edition 2024 `--release` (`lto = "fat"`,
`codegen-units = 1`). Raw logs live in [`raw/`](raw/), machine-readable metrics in
[`metrics.json`](metrics.json), and charts are rendered by
[`tools/bench_charts_v1_0_9.py`](../../../tools/bench_charts_v1_0_9.py).

![Ferrite v1.0.9 overview](bench-overview.png)

**The host was shared.** The 1-minute load was `4.54` before the matrix, `8.7–17.5` during the
extreme runs (the in-process bots contribute most of that), and `10.9` after the microbenchmarks.
Per-run load is recorded in the raw logs. Absolute values move between sessions; only
within-session and directionally consistent comparisons are treated as signal.

## 5-Release Progression (`v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6 → v1.0.9`)

![Version progression](bench-version-delta.png)

| Benchmark | `v0.5.0` | `v1.0.0` | `v1.0.5` | `v1.0.6` | **`v1.0.9`** | Total (`v0.5.0 → v1.0.9`) |
|---|---:|---:|---:|---:|---:|---:|
| **800-bot extreme · view 10** avg / `p99` | `58.50 / 105.59 ms` | `51.84 / 97.69 ms` | `47.62 / 79.24 ms` | `46.43 / 81.02 ms` | **`32.30 / 61.50 ms`** | **▼ `-44.8%` / `-41.8%`** |
| **800-bot extreme · view 6** avg / `p99` | `22.15 / 57.39 ms` | `22.19 / 51.69 ms` | `16.87 / 40.60 ms` | `16.31 / 36.54 ms` | **`16.34 / 32.79 ms`** | **▼ `-26.2%` / `-42.9%`** |
| **400-bot extreme · view 10** avg / `p99` | `38.48 / 76.29 ms` | `38.83 / 74.12 ms` | `35.13 / 63.19 ms` | `33.93 / 64.20 ms` | **`23.52 / 45.01 ms`** | **▼ `-38.9%` / `-41.0%`** |
| **400-bot extreme · view 6** avg / `p99` | `14.21 / 42.18 ms` | `14.54 / 45.28 ms` | `11.35 / 32.28 ms` | `11.21 / 32.62 ms` | **`11.36 / 31.84 ms`** | **▼ `-20.1%` / `-24.5%`** |
| **600-bot extreme · view 2** avg / `p99` | `7.60 / 26.82 ms` | `6.95 / 24.49 ms` | `6.28 / 21.67 ms` | `5.66 / 19.86 ms` | **`6.83 / 25.39 ms`** | **▼ `-10.1%` / `-5.3%`** |
| **1,000-bot extreme · view 2** avg / `p99` / RSS | `9.48 / 36.53 ms` | `10.63 / 37.86 ms` | `8.67 / 27.00 ms` (`996 MiB`) | `8.71 / 28.78 ms` (`923 MiB`) | **`9.04 / 27.93 ms`** (**`1,169 MiB`**) | **▼ `-4.7%` / `-23.5%`** (RSS `+96 MiB`) |
| **100-bot superflat** avg / `p99` | `0.69 / 1.72 ms` | `0.66 / 1.65 ms` | `0.63 / 1.29 ms` | `0.51 / 0.76 ms` | **`0.602 / 1.147 ms`** | **▼ `-12.8%` / `-33.3%`** |
| **Anvil 4-region parallel (LZ4)** | `55.60 ms` | `54.82 ms` | `40.83 ms` | `34.12 ms` | **`64.99 ms`** | **▲ `+16.9%`** (single-shot; see storage) |

The v1.0.9 column is a fresh full-matrix run, not a reprint. The high-view rows are the clear
change; `600 bots · view 2` is a reproducible regression (repeat `6.95 / 24.69 ms`) and the
1,000-bot RSS increase is real (`+246 MiB` vs v1.0.6). The `Anvil 4-region parallel (LZ4)` row is
the median of two runs that measured `64.98` and `65.00 ms`; the v1.0.6 `34.12 ms` did not
reproduce, and the 2026-12-06 report also saw no reliable parallel win (`55.53 ms`). No Anvil claim
is made from this row.

## 1. Bot Concurrency (`bots`, 30 s walk, server view 2, client view 10)

![Bot concurrency](bench-bots.png)

| Load | World | Join `p50` / `p99` | Avg MSPT | MSPT `p99` | Peak RSS |
|---|---|---:|---:|---:|---:|
| 100 bots | superflat | `3.69 / 6.70 ms` | **`0.602 ms`** | **`1.147 ms`** | **`132.4 MiB`** |
| 100 bots | fixture | `3.92 / 6.89 ms` | `1.873 ms` | **`9.834 ms`** | **`207.8 MiB`** |
| 400 bots | superflat | `3.96 / 53.87 ms` | `2.064 ms` | **`9.446 ms`** | **`330.3 MiB`** |
| 400 bots | fixture | `4.22 / 50.56 ms` | **`4.924 ms`** | `15.597 ms` | **`514.5 MiB`** |

All four runs joined and walked to the deadline. Against v1.0.6, the 400-bot tail improved
(superflat `10.34 → 9.45 ms`, fixture `18.82 → 15.60 ms`) while the averages rose `+5.3%` /
`+8.7%` and RSS `+42` / `+97 MiB`. The 400-bot join `p99` (`50–54 ms`) is worse than the v1.0.6
run (`29–32 ms`); the join tail is noisy at this size and is reported as measured.

### Run-to-run repeats

Four suspicious rows were repeated back-to-back in a second session at load `7.6`:

| Run | First | Repeat |
|---|---:|---:|
| 100 bots · superflat | `0.602 / 1.147 ms` | `0.576 / 0.856 ms` (`133.0 MiB`) |
| 400 bots · fixture | `4.924 / 15.597 ms` | `4.859 / 17.185 ms` (`503.6 MiB`) |
| 600 bots · view 2 | `6.831 / 25.391 ms` | `6.953 / 24.686 ms` (`598.5 MiB`) |
| Anvil 4-region parallel LZ4 | `64.98 ms` | `65.00 ms` |

The small-server average and the 600-bot regression reproduce; the 400-fixture tail varies by
`1.6 ms` but the average is stable at `4.86–4.92 ms`. Raw repeats:
[`raw/bots-100-superflat-run2.txt`](raw/bots-100-superflat-run2.txt),
[`raw/bots-400-fixture-run2.txt`](raw/bots-400-fixture-run2.txt),
[`raw/flush-run2.txt`](raw/flush-run2.txt), and
[`../v1.0.9-extreme/raw/fixture-view2-600-run2.txt`](../v1.0.9-extreme/raw/fixture-view2-600-run2.txt).

## 2. Pure-Rust Worldgen & Storage

![Worldgen scaling](bench-worldgen.png)

| Metric | `v1.0.9` Result |
|---|---:|
| Dimension 12T (128 ch × 3) — Overworld / Nether / End | **`77.8`** / **`191.6`** / **`1,433.9 ch/s`** |
| Overworld thread scaling, 1T / 4T / 12T (256 ch × 5) | `15.1` / `50.2` / **`85.9 ch/s`** |
| Anvil 1-region serial Zlib / LZ4 | `65.06` / `59.46 ms` (median of 2) |
| Anvil 4-region parallel Zlib / LZ4 | `62.93` / **`64.99 ms`** (median of 2) |
| `.fworld` v3 LZ4 full save / incremental (4 ch) / cold load | **`55.60 ms`** / `1.32 ms` / `0.20 ms` |
| `.fworld` v3 Zlib full save / incremental (4 ch) / cold load | `47.42 ms` / `2.31 ms` / **`0.24 ms`** |
| 200-player chunk fan-out (`SharedFrame`) | `68.67–69.73 ms` → **`0.35–0.36 ms`** (**`190–199×`**) |
| Status listener — sequential / pipelined | `7,930.2` / **`10,917.8 req/s`** |
| `1,000×` heightmaps / `50,000×` DDA raycast | `16.04 ms` (`16.0 µs/chunk`) / `2.09 ms` (`41.9 ns/ray`) |

The worldgen run measured `85.9 ch/s` at 12 threads and `50.2 ch/s` at 4 threads, below the
v1.0.6 report (`95.2` / `65.0 ch/s`). A back-to-back repeat measured `81.1` / `51.4 ch/s`, and the
dimension rows moved in the same direction (Overworld `75.7`, Nether `183.3`, End `1,321.2 ch/s`
at 12T), so the two v1.0.9 runs agree with each other and sit below v1.0.6. The host was loaded
(`~10.9` when the harness finished), so the report does not claim this as a clean worldgen
regression; it does not keep the v1.0.6 numbers as current either. Both runs are committed:
[`raw/worldgen.txt`](raw/worldgen.txt) and [`raw/worldgen-run2.txt`](raw/worldgen-run2.txt), with
their CSVs.

Storage is the least repeatable harness: the two flush runs differed by up to `50%` on the
`.fworld` Zlib full save (`37.84` vs `56.99 ms`), and the parallel Anvil LZ4 path measured
`64.98` and `65.00 ms`. Both raw runs are committed
([`raw/flush.txt`](raw/flush.txt), [`raw/flush-run2.txt`](raw/flush-run2.txt)); the table above
uses the two-run median. The only storage claim kept is the `SharedFrame` fan-out
(`0.35–0.36 ms`, `190–199×`), which is stable across the two runs.

## 3. What Changed Since v1.0.6

- **Bounded chunk-stream window (v1.0.9).** `chunks_tick` now inspects four batches of the spiral
  queue instead of looking up all ~1,200 prefetched chunks for every viewer every tick. The
  measured shape matches the change: `400 bots · view 10` `33.93 → 23.52 ms` (`-30.7%`),
  `800 bots · view 10` `46.43 → 32.30 ms` (`-30.4%`), `200 bots · view 16` `25.23 → 17.25 ms`
  (`-31.6%`), while view 2/6 stayed within `±2%` average.
- **Locator-bar sharding (`bd3443d8`).** Four receiver shards, per-viewer batching below 512
  players and 10 Hz sampling at 256–511. The 400-bot tick `p99` improved (`10.34 → 9.45 ms`
  superflat, `15.34 → 14.63 ms` view 2) and the 2026-12-07 A/B attributed the CPU drop
  (`21.4% → 14.2%`) to the locator thread. The average did not improve consistently and RSS grew
  at every size from 400 up: `+42 MiB` (400 superflat), `+97 MiB` (400 fixture), `+264 MiB`
  (800 view 2), `+246 MiB` (1,000 view 2). A persistent shard pool and a smaller per-pair entry
  are the follow-ups.
- **Fixed costs at small sizes.** The 100-bot superflat average rose `0.510 → 0.602 ms`
  (repeat `0.576 ms`). Below 512 players the locator spawns four scoped workers per tick, which
  is a large fraction of a `0.5 ms` tick. Absolute cost is small; it is reported rather than
  hidden.
- **600-bot regression.** `5.66 → 6.83 ms` in the matrix and `6.95 ms` in the repeat. The cause
  was not isolated; this is the one row where v1.0.9 is materially slower than v1.0.6 without a
  compensating tail win.

## 4. Limitations

- One run per scenario except the four repeats above. The host is shared (`load 4.5–17.5`) and
  in-process bots inflate both CPU and RSS.
- The 256–511-player locator band (10 Hz sampling) was not benchmarked.
- Worldgen and storage are single-shot or two-shot and the storage spread is large; the report
  avoids cross-release claims for them.
- The five-way Paper/Folia/Pumpkin/Vanilla comparison is the 2026-12-01 external-harness
  snapshot, not a v1.0.9 measurement, and is kept in the README as such.
- Windows, the Tauri UI, GPU worldgen and a real Minecraft client were not exercised on this
  Linux host.

Raw logs: [`raw/`](raw/) · extreme-load matrix: [`../v1.0.9-extreme/README.md`](../v1.0.9-extreme/README.md).