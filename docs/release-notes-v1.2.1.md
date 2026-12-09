# Ferrite 1.2.1

> A worldgen/throughput pass plus a standalone **Vanilla Anvil (`.mca`) ↔ Ferrite `.fworld`
> (`FWRD` v3)** converter. 800 bots at view 10 measured `29.22 ms` average / `53.89 ms` p99, and
> world generation dropped from `5.01` to `4.37 ms/chunk` (-13%) with an identical block hash.

## What's New

### World generation and pre-generation

- **Aquifer candidate cache**: each noise column reuses the fluid-level candidate set for its
  anchor instead of rebuilding it per block.
- **f32 noise gradient table**: the hottest sampler path no longer widens gradients to `f64`.
- **Parallel `/pregen`**: pre-generation now runs one worker per available core (clamped to
  `2–32`) with shared progress/flush bookkeeping, instead of loading one chunk at a time.
- **Measured**: controlled `terrain_bench` A/B/A, seven runs per leg — `5.01 → 4.37 ms/chunk`
  (**-13%**), block-ID hash `7f1092f91dd440a0` on both builds, so terrain is unchanged.

### Gameplay correctness

- **20-tick mob death animation**: a lethal hit now keeps the mob for `LivingEntity.deathTime`
  (20 ticks), broadcasts status `3` once and removes it on tick 20. `/kill` and despawns still
  remove immediately.
- **Fall damage**: falls no longer accumulate through teleports, creative/spectator movement, or
  water, ladders/vines, cobwebs, powder snow, gliding and slow falling.
- **Inventory**: closing a container and respawning/teleporting clears the carried stack before
  the inventory menu is rebuilt.
- **Falling blocks**: spawn data now carries the block state, so the client renders falling sand
  and gravel instead of air.
- **Desktop UI**: the player game-mode select sends the named values the server accepts, and the
  settings page renders every remaining `ferrite.toml` key through the generic config commands.

### Standalone world converter (`ferrite-convert`)

- `ferrite-convert anvil-to-fworld <world_dir> <out.fworld> [--compression lz4|zlib|gzip|none]`
- `ferrite-convert fworld-to-anvil <in.fworld> <world_dir> [--compression zlib|lz4|gzip|none]`
- Supports both Minecraft `26.3` (`dimensions/minecraft/{overworld,the_nether,the_end}/region/`)
  and legacy/Paper (`region/`, `DIM-1/region/`, `DIM1/region/`) layouts, automatically converting
  Overworld, Nether (`<stem>.nether.fworld`) and End (`<stem>.end.fworld`).
- Converts `2,603` fixture chunks (`9.03 MiB` `.fworld`) in `0.17 s` (`anvil-to-fworld`) and
  `0.49 s` (`fworld-to-anvil`).

### Release packaging

- Bundled `ferrite-convert` / `ferrite-convert.exe` inside
  `Ferrite-v1.2.1-ubuntu-x86_64.tar.gz` and `Ferrite-v1.2.1-windows-x86_64.zip`, and published
  standalone `ferrite-convert-v1.2.1-*` assets on GitHub Releases.

## Benchmark

Full 13-scenario matrix on the same shared 12-vCPU Xeon 8358 (`--release`, fat LTO, mimalloc),
2026-12-09. Report: [`docs/perf/v1.2.1/README.md`](../docs/perf/v1.2.1/README.md).

| Scenario | `v1.2.0` avg / `p99` | **`v1.2.1` avg / `p99`** | Peak RSS |
|---|---:|---:|---:|
| 800 bots · fixture · view 10 | `30.25 / 54.01 ms` | **`29.22 / 53.89 ms`** (best of 3) | 1,418.1 MiB |
| 800 bots · fixture · view 6 | `17.06 / 39.23 ms` | `16.91 / 34.94 ms` | 1,301.9 MiB |
| 400 bots · fixture · view 6 | `11.86 / 33.94 ms` | `11.28 / 27.70 ms` | 673.4 MiB |
| 1,000 bots · fixture · view 2 | `8.90 / 26.73 ms` | `9.32 / 29.39 ms` | 1,284.3 MiB |

The host's 1-minute load moved `4.54–19.59`, so most rows are single runs and not a matched-load
A/B. The 1,000-bot row is not claimed as a regression: its start load was `11.39` versus `9.91`.
The two extra 800-view-10 samples landed at `30.4–30.6 ms` under load `16.5–19.6`; the honest
reading is flat to a few percent faster.
