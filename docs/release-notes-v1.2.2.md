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

## Benchmark

Report: [`docs/perf/v1.2.2/README.md`](../docs/perf/v1.2.2/README.md).

| Metric | v1.2.1 | **v1.2.2** |
|---|---:|---:|
| Overworld worldgen · 1 thread | 15.5 cps | **18.5 cps** |
| Overworld worldgen · 12 threads | 81.7 cps | **107.9 cps** |
| Pregen · 1024 chunks | 72.2 cps | **110.3 cps** |

The 800-bot tick matrix was not rerun. The 2x worldgen goal was not met; the measured gains
are 1.19x single-thread and 1.32x at twelve threads.
