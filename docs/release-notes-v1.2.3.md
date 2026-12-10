# Ferrite 1.2.3

> Tick-path cleanup: region gamerule snapshots, a single scheduler timer leader, `FxMap`
> mailboxes, a 32-shard `parking_lot` Anvil cache, a plugin inbound fast path and reused
> configure timers. Client-localized death, damage and boss-bar components. The bot matrix is
> **flat within host noise** against 1.2.2; this release does not claim a tick-time speedup.

## What's New

### Region and scheduler

- `Region::tick` now caches `SurvivalRules` against a monotonic gamerule revision. While no
  rule changes, the tick skips the global `Mutex<GameState>`, the ~40 rule lookups and the
  `String` allocations. A full `SurvivalRules::from` measured `3.69 µs` for 59 rules, so this
  removes roughly `2.5 µs` per region tick.
- The scheduler arms a single timer-leader worker for the earliest deadline; idle workers sleep
  without a per-worker timed registration. A controlled 800/view 6 A/B (three interleaved runs
  per side) measured `16.55 / 16.09 / 16.44 ms` with the leader and `16.20 / 15.57 / 15.98 ms`
  without, with p99 `33.3 / 33.9 / 37.3` vs `34.0 / 35.1 / 37.8 ms`. The difference is noise;
  the change is kept for the lower timer-wakeup count.
- Per-player mailboxes use `FxMap` instead of SipHash `HashMap`, and the chunk-tracking helpers
  are generic over the hasher.
- Nether terrain and pending-entity caches use `ShardedMap::update` instead of rebuilding the
  whole map.

### Anvil and worldgen caches

- The Anvil cache has 32 shards (was 16) and uses `parking_lot::RwLock`; the shard mask widened
  to `u32`.
- Chunk biome-name sets are shared as `Arc<HashSet<String>>` instead of copied per chunk.
- `available_parallelism` is cached in a `OnceLock` on the entity-tracking hot path.
- Terrain output is unchanged: `terrain_bench` best of 5 is `4,374.5 µs/chunk` with hash
  `7f1092f91dd440a0`, the same hash as 1.2.1 and 1.2.2.

### Network

- The outbound byte-budget `watch` channel is gone. Overflow is a zero-byte sentinel queued on
  the writer's own channel, so the writer waits on one receiver instead of a `select!` over two.
- Play packets are not cloned or forwarded to plugins when no plugin registered an inbound
  listener.
- The configuration read timeout reuses one pinned `Sleep` and resets it per packet instead of
  creating a timer each time.

### Vanilla messages

- Text components support **nested `translatable` arguments**; a translatable argument that is
  itself a component is encoded as a nested component instead of a string.
- `/damage` sends a client-localized `death.attack.*` component with the English text as
  fallback, and boss bars use `entity.minecraft.ender_dragon` / `entity.minecraft.wither`.
- Mutex poisoning in the server's hot paths recovers the inner value instead of panicking.

### Evaluated and not adopted

- A flat-IR / AVX2 worldgen rewrite was measured at `4,832–4,966 µs/chunk` against a
  `4,913 µs` baseline with an identical block hash: no gain, so the existing terrain path is
  kept.
- Copy-on-write chunk sections for `terrain_only` would remove a ~196 KiB memcpy per chunk
  (~10 µs, about 0.2% of terrain generation) at a large complexity cost, so it was not adopted.

## Benchmark

Full report: [`docs/perf/v1.2.3/README.md`](../docs/perf/v1.2.3/README.md) — the 13-scenario
bot matrix, seven charts, tick stages, join/RSS/CPU, worldgen and the terrain hash. Storage,
SLP, pregen and fan-out were not rerun and keep the 1.2.2 numbers.

| Metric | v1.2.2 | **v1.2.3** |
|---|---:|---:|
| 800 bots · fixture · view 10 (avg / p99) | 30.53 / 56.44 ms | **31.38 / 57.20 ms** (best of two) |
| 800 bots · fixture · view 6 (avg / p99) | 15.68 / 31.57 ms | **16.43 / 40.00 ms** |
| 1,000 bots · fixture · view 2 (avg / p99) | 9.20 / 28.27 ms | **10.06 / 28.68 ms** |
| 400 bots · superflat (avg / p99) | 2.08 / 11.10 ms | **1.81 / 10.49 ms** |
| Overworld worldgen · 1 / 12 threads | 19.4 / 113.4 cps | **19.2 / 104.7–113.5 cps** |
| Terrain only | 4.37 ms/chunk | **4.37 ms/chunk**, same hash |

The matrix started at a 1-minute load of `4.46–17.52` (1.2.2: `5.28–15.82`), and the fixture
rows with the largest p99 moves (800/view 6, standing still, 400/view 6) also had the busiest
start loads (`14.94–17.52` against `9.50–10.35`). The two 800/view 10 samples (`31.38–31.66 /
57.20–62.20 ms`) overlap the 1.2.2 range (`30.53–31.03 / 56.44–57.15`). The honest summary is
**flat within host drift**, with the superflat rows and the 1 ms join storm lower and the
1,000/view 2 average 9.4% higher on a similar start load. No tick-time speedup is claimed.
