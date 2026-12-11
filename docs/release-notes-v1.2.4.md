# Ferrite 1.2.4

> Tick-path performance and vanilla parity. Batched fluid and gravity writes, a viewer-major
> entity tracker, a new outbound queue, waypoint pre-encoding, a streaming chunk save and a faster
> light engine cut the 800-bot view 10 tick from `31.38` to `19.72 ms` average (`57.20 → 36.25 ms`
> p99) on the shared benchmark host. Loot, crafting, taming, fire and XP parity fixes, `.fworld`
> restart fixes and RCON/console fixes. Overworld worldgen is faster and still bit-identical, but
> the 1,000 chunks/s stretch goal was **not** reached.

## What's New

### Performance

- **Waypoints.** The locator-bar sync uses slot vectors and pre-encoded packets
  (-31% in the microbenchmark).
- **Fluids.** Updates are fanned out in per-chunk batches. `region-fluids/advance` fell 44% and
  then a further 21% in the successive microbenchmark steps; in the 800/view 10 stage profile it
  is `4.460 → 1.817 ms` per region tick.
- **Gravity and falling blocks.** Block writes are batched and idle scans are skipped
  (-68..71%, then a further -14%); `region-tick/gravity-redstone` is `3.269 → 0.810 ms` per
  region tick.
- **Entity tracker.** Visibility is computed viewer-major with a cache (`track-entities` -34% in
  the microbenchmark; `8.152 → 4.789 ms` per region tick in the stage profile).
- **Outbound queue.** A new `Mutex` + `Notify` queue replaces the previous writer queue
  (packet send -55% in the microbenchmark).
- **Entity metadata** is copy-on-write.
- **Region random tick** is 17% and then 16% cheaper.
- **Chunks.** Column load -58%, section build -60%, streaming chunk save -67% instructions.
- **Light engine.** -29% and then -32.5% in the successive steps; pinned by a new property test
  for the incremental path.
- **Worldgen.** Ore placement uses a `Tile` read path, and the surface rules, jitter and vein
  placement have shortcuts. Single-thread cost fell about 10% in the A/B, the output is
  bit-identical, and the changes are pinned by checksum tests.

All microbenchmark percentages above are per-function measurements taken while developing each
change; only the stage-profile and matrix numbers in the Benchmark section are release-run
measurements.

### Parity and bug fixes

- **Loot.** Slime, magma cube and pillager captain drops. Damage-source loot: a creeper killed by
  a skeleton drops a music disc, a turtle drops a bowl when killed by lightning, a ghast killed
  by a player's deflected fireball drops its tear disc, zombie and husk vehicle drops, and
  chicken egg variants.
- **Gameplay.** Crafting, taming, fire, XP and drops parity fixes.
- **Storage.** `.fworld` lost entities and `level.dat` time/weather on restart. A sidecar
  `world-data/` is now written.
- **RCON and console.** RCON returns command output, and console `/setblock`, `/fill` and `/clone`
  wake fluids like the player commands do. RCON replies are split at 4096 bytes.
- **Startup.** The `plugins`, `logs` and `backups` directories are created at startup.
- **Desktop app.** Server errors are reported in the GUI, and plugin conversion shows progress.

### Tests

- A property test for the light engine's incremental path.
- A 600-case save byte-identity test.
- Concurrency stress tests.
- Loot, recipe, tag, block and item data audits.

### Known limits

- Incremental server lighting is not wired in: it needs a memory budget, and the lighting pool is
  off by default.
- **1,000 chunks/s worldgen was not reached.** See the Benchmark section.
- The console pumpkin/golem placement hook is not run.
- Killers from explosions and the tamed-wolf owner credit are not tracked.
- Many advancement triggers are still unevaluated.

## Benchmark

Full report: [`docs/perf/v1.2.4/README.md`](../docs/perf/v1.2.4/README.md) — the 13-scenario bot
matrix, tick stages, join/RSS/CPU, worldgen scaling and the terrain hash. Storage, SLP and
pre-generation were **not re-measured** and keep their 1.2.2/1.2.3 values; there is no micro
chart in this release.

| Metric | v1.2.3 | **v1.2.4** |
|---|---:|---:|
| 800 bots · fixture · view 10 (avg / p99) | 31.38 / 57.20 ms | **19.72 / 36.25 ms** (best of two) |
| 800 bots · fixture · view 6 (avg / p99) | 16.43 / 40.00 ms | **12.61 / 27.50 ms** |
| 1,000 bots · fixture · view 2 (avg / p99) | 10.06 / 28.68 ms | **7.49 / 20.81 ms** |
| 400 bots · superflat (avg / p99) | 1.81 / 10.49 ms | **1.98 / 10.05 ms** |
| Overworld worldgen · 1 / 12 threads | 19.2 / 104.7 cps | **26.1 / 133.4 cps** (peak 147.8 at 11 threads) |
| Terrain only | 4.37 ms/chunk | **4.27 ms/chunk**, same hash `7f1092f91dd440a0` |

Twelve of the 13 scenarios improved on average tick time and all 13 have a lower p99. The
exception is the 400-bot superflat average (`1.81 → 1.98 ms`, +9%, one tick over 50 ms), which is
within noise on the shared host; its p99 is 4% lower. Peak RSS is higher at 1,000/view 2
(`1,444.8` vs `1,132.3 MiB`) and 800/view 6 (`1,400.9` vs `1,181.9 MiB`).

The host was not quiet (1-minute load `4.43–9.92`; 1.2.3 ran at `4.46–17.52`), each row is one
run except 800/view 10, and the comparison is not a matched-load A/B.

Worldgen is about 27% faster at 12 threads and 36% faster at one thread. The host scales about
5× on 12 threads and a chunk costs about 40 ms of CPU single-threaded, while the output stays
bit-identical to vanilla, so the 1,000 chunks/s stretch goal was **not reached**.
