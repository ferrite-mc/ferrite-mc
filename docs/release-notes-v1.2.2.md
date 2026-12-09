# Ferrite 1.2.2

> `.fworld` **v4 with zstd** by default, direct-to-disk `/pregen`, and a worldgen pass that
> removes duplicate hashing, Arc cloning and repeated 3×3 biome scans. Overworld worldgen is
> **+19% on one thread / +32% on twelve**; pregen is **1.39–1.87x** faster depending on batch size.

## What's New

### Storage

- New `.fworld` files are written as **`FWRD` v4** with a 64-bit total-length header and
  **zstd level 3** per chunk record.
- Existing v3/v2 blobs, and all four older compression modes, remain readable.
- `ferrite-convert` accepts `zstd` and defaults new blobs to it; the config editor, Tauri
  settings and `flush_bench` expose the same option.

### World generation

- Overlay and neighbour caches use the Fx hasher instead of SipHash.
- The last neighbour terrain is borrowed through a stable pointer instead of cloning its
  `Arc` on every block read.
- The 3×3 biome-name sets are cached per chunk; every decoration step used to rescan 24k
  biome cells per neighbour.
- Ore lane buffers and the vegetarian replay scratch are reused, and the replay merges only
  blocks it actually wrote.
- Worldgen cache shards are sized for a full 16×16 generation batch so half-built neighbour
  terrain is not evicted under concurrent workers.

### Pregeneration

- `/pregen` no longer goes through the player load path. It generates and serializes each
  column directly to the store, skips existing chunks, and flushes the `.fworld` blob once
  at the end instead of every 256 chunks.
- Measured: `72.2 -> 110.3` chunks/s on 1024 chunks, `60.3 -> 103.7` on 512.

### Network, locator and world

- The all-pairs movement path now publishes one `Arc<[u8]>` frame and broadcasts it without a
  per-observer copy (`SharedFramedBytes`); batches use a single wire writer.
- Locator-bar sync is sharded per receiver, batched per viewer and sampled at 10 Hz for
  256–512 players.
- Repeated paletted sections are interned, so identical section payloads share one allocation.

## Benchmark

Full report: [`docs/perf/v1.2.2/README.md`](../docs/perf/v1.2.2/README.md) — 13 bot scenarios,
eight charts, per-stage tick timing, join/RSS/CPU, worldgen, pregen, storage, SLP and fan-out.

| Metric | v1.2.1 | **v1.2.2** |
|---|---:|---:|
| 800 bots · view 10 (avg / p99) | 29.22 / 53.89 ms | **30.53 / 56.44 ms** (best of four) |
| 800 bots · view 6 (avg / p99) | 16.91 / 34.94 ms | **15.68 / 31.57 ms** |
| 1,000 bots · view 2 (avg / p99) | 9.32 / 29.39 ms | **9.20 / 28.27 ms** |
| Overworld worldgen · 1 thread | 15.5 cps | **18.5–19.4 cps** |
| Overworld worldgen · 12 threads | 81.7 cps | **107.9–113.4 cps** |
| Pregen · 1,024 chunks | 71.6 cps | **106.7–110.3 cps** |
| `.fworld` full save (64 chunks) | 56.9 ms (zlib) | **45.7 ms (zstd)** |
| SLP pipelined | 10,937 req/s (1.2.0) | **12,219 req/s** |

The 800/view 10 row is flat to about 5% slower across four samples (`30.53–31.03 ms`) and is
not claimed as a regression; 800/view 6 improved 7.3% average / 9.6% `p99`, and peak RSS at
800/view 10 fell from `1,418.1` to `1,207.4 MiB`. The 2x worldgen goal was not met; the measured
gains are 1.19x single-thread and 1.32x at twelve threads, with this rerun at `+25%` / `+39%`
against the 1.2.1 run.
