# Ferrite 0.5.0 (pre-release)

> Minecraft Java **26.3 (protocol 777)** server pre-release: closing the worldgen oracle
> gaps, matching vanilla dispenser and bone-meal behaviour, ticking only the simulation
> distance, reloading plugins live, and parsing worldgen data **17.9×** faster.

Released **2026-12-05** as a **pre-release**, 194 commits after the 1.0.0 line. The wire
protocol, the `.fworld` format (`FWRD` v3) and the configuration keys are unchanged, so a
world from the 1.0.0/2.0.0 line upgrades in place. Vanilla-generated data is still prepared
locally from the official 26.3 jar.

## Highlights

### Worldgen: the remaining oracle gaps are closed

- **Every placed feature type of every biome parses.** `every_biome_feature_parses` loads all
  2,726 biome entries (211 distinct placed features) and fails when `Features::load_biomes`
  would silently drop one. The last four types are ported: the huge red/brown mushrooms of
  dark forests and mushroom fields, the waterlogged lush-caves clay pool, and the warm-ocean
  coral trees and claws.
- **Decoration and structures replay across chunk borders like vanilla.** A placed feature
  reads the neighbours after its structure pieces, mineshafts place once per chunk so
  stronghold brick draws match, dungeons write through the cross-chunk overlay, ruined portals
  run in their centre chunk and spread into the neighbours, geodes write their layers and
  crystals across a border, and ore veins keep their blocks beyond the chunk border for later
  veins.
- **Trial chambers and strongholds follow 26.3's order.** `trial_chambers` places its
  underground structures before its features, keeps the `encapsulate` shell and ports
  `underwater_magma`; the biome R-tree is built exactly like vanilla; the ore heightmap is
  frozen before the `FEATURES` status.
- **Carvers leave `cave_air`**, netherrack blobs write across chunk edges, and structure
  templates clear their bounds to air before placing.
- The GPU worldgen plugin and every hook into it were removed; pure-Rust worldgen is the only
  path.

A stored oracle is a diagnostic, not a deterministic worldgen target: fresh 26.3 runs of the
same seed differ from each other at fixture chunk `(1,1)` (48 / 43 / 41 / 127 cells against
Ferrite), because vanilla's inter-chunk decoration order is not reproducible. The oracle
report therefore treats the residual as run-order noise instead of a deterministic pass/fail
bound.

### Vanilla gameplay

- **Dispensers** now handle equipping armour and wearables on the player or mob in front,
  buckets, flint and steel, bone meal, TNT, glowstone, boats/minecarts/spawn eggs/honeycomb
  waxing, shulker boxes with their contents, firework rockets and wither skulls, glass bottles
  from water, chests onto tame donkeys/mules/llamas, shears on beehives/mooshrooms/sheep/
  golems, eggs and snowballs as projectiles, and wither-skull placement only where it would
  summon the wither.
- **Bone meal** follows vanilla: `BoneMealItem.growCrop` for crops, saplings and propagules;
  `GrassBlock.performBonemeal`'s random walks for grass spread, which then runs the biome's
  bone-meal flower features; pitcher crops grow one stage with their upper half, need light
  and room; a stem that reaches age 7 runs its random tick.
- **Mob AI** closes more 26.3 rules: armadillo roll-up/scare detection, half-damage minus one
  and scute shedding by players and dispensers; bee hive anger (400–780 ticks) and
  disturbed-hive targeting; skeleton `FleeSunGoal` ranges and lit-spot rules; zombie door
  breaking saved with `CanBreakDoors` and rolled from local difficulty; creeper fuse and
  explosion radius; neutral-mob retaliation anger (400–780 ticks); raid waves from
  `Raid.findRandomSpawnPos`'s real ring; villagers sharing food and breeding by
  `VillagerMakeLove`; slime-block/bed bounce with vanilla's airborne push; and hurt/death
  sounds, named death messages and vanilla bow drawing.
- **Raids** compose waves per difficulty with bonus spawns, ravager riders, ominous banners and
  patrol-only Bad Omen.

### Simulation and ticking

- Only chunks inside the simulation distance tick block entities, scheduled blocks and mobs;
  fluid ticks due in a non-block-ticking column are parked rather than dropped.
- `chunk_level.rs` adds the ticket-level graph with a simulation distance separate from the
  view distance, and `PlayLogin` sends the configured simulation distance.
- A command-block chain link in a frozen chunk waits for its chunk instead of being dropped.

### Commands, protocol and saves

- `/particle` parses and sends particle options; inline dialog definitions work in
  `show_dialog` click events; `run` redirects return to the root with a result-capturing
  modifier.
- `level.dat` persists difficulty, world time and weather; registry entry NBT is decoded and
  encoded in `RegistryData`.

### Plugins

- Interpreted plugin jars **hot-reload and unload** while the server runs, and a `.jar` that
  needs no native build is interpreted in-process when `rustc` is unavailable.
- `auto-convert-native` is on by default, and `FerriteServicePluginLoader` delegates to the
  real plugin loader for descriptions, listeners and enable/disable.

### Storage and operations

- `.fworld` blobs above **4 GiB** are supported, with atomic rolling snapshots under
  `backups/` (`backup-interval`, `backup-keep`), bounded 16 GiB loads, and fewer world-I/O
  copies.
- The optional Prometheus `/metrics` endpoint (`metrics-bind`, off by default) publishes live
  TPS/MSPT, and `Profiler` snapshots serialize to JSON. The desktop GUI has a
  ko/en/ja/zh/es language selector wired into the launch options and log output.

## Performance

- **Every repository harness was rerun (`2026-12-05`)**, on a loaded shared host (1-minute
  load average 4.74 → 15.42 during the 400-bot runs → 5.46 at the end). Full report and raw
  logs: [`docs/perf/2026-12-05/`](perf/2026-12-05/README.md).
- **Bot concurrency**: 100/400 bots joined and walked all four runs. Average MSPT `0.574 /
  1.988 / 1.871 / 4.911 ms` (superflat 100/400, fixture 100/400), join `p50` `3.507–3.951 ms`,
  peak RSS `142.9–443.3 MiB`. Against 2026-12-02 the direction is mixed (+9.5% / -5.2% /
  +3.2% / +11.0%) while the load rose, so no tick-time change is claimed.
- **Worldgen**: Overworld `17.1 → 87.4 chunks/s` at 1→12 threads (5.10×, 42.5% efficiency),
  Nether `202.6 chunks/s`, End `1,657.1 chunks/s` at 12 threads. The absolute values sit below
  the quiet 2026-12-02 run (24.8 → 126.5 chunks/s) because of the host load; the scaling
  shape is the comparable part.
- **Storage**: `.fworld` LZ4 full save `54.01 ms`, incremental `1.26 ms`, cold load
  `0.19 ms`, full decode `1.06 ms`; Anvil serial Zlib/LZ4 `60.38 / 51.86 ms`, 4-region
  parallel `59.60 / 53.90 ms` (parallel LZ4 again slower than serial, reported as measured).
- **Hot paths**: 200-player chunk fan-out `70.40 → 0.30 ms` (`SharedFrame`, 234.4×),
  1,000 chunk heightmaps at `16.4 µs/chunk`, 50,000 lazy DDA rays at `40.6 ns/ray`.
- **Status listener**: sequential `8,547.2 req/s`, pipelined `11,575.7 req/s` (+35.4%).
- **Worldgen data parse**: `parse_placed` and `read_json` are memoised per data root, so the
  2,726 biome-feature entries are parsed once (211 distinct features) instead of once per biome
  entry. `every_biome_feature_parses` went from **96.6 s to 5.4 s (17.9×, debug)**; the server
  loads the same 2,726 entries per decoration step, so its startup pays that parse once too.

## Known limitations

- **Real Minecraft 26.3 client visual/UI verification remains manual**
  ([`manual-checklist.md`](manual-checklist.md)), including the Windows Tauri GUI check.
  Automated verification uses protocol bots, `wirecheck` and the worldgen oracle.
- **Still unenforced vanilla behaviour**: the crafter screen is not modeled, so
  `ContainerSlotStateChanged` remains a no-op; patrol/phantom spawning, snow accumulation,
  command fork/sequence limits, projectile block breaking and spectator chunk generation are
  not enforced.
- **The worldgen oracle is diagnostic, not pass/fail** (see above); the residual at a fixture
  chunk is vanilla run-order noise, not a stable target.
- **The 2026-12-05 figures come from a loaded host** (load average 4.74–15.42); a quiet
  re-run is needed before reading them as a regression or an improvement against 2026-12-02.
- `glib 0.18.5` is pulled transitively by Tauri 2.12.5 (gtk 0.18); the fixed 0.20 release
  cannot be selected until that desktop stack moves.
- Portable archives do not bundle Mojang data. Generate `vanilla/26.3/generated/` locally with
  Java 25 and `tools/fetch_vanilla.py`.

## Upgrade from earlier releases

- Same protocol 777, `.fworld` (`FWRD` v3) layout and configuration keys as the 1.0.0/2.0.0
  line; existing worlds load as-is.
- Regenerate the vanilla data with `python tools/fetch_vanilla.py` if `vanilla/26.3/generated/`
  was produced by an older extractor.
- The workspace version, the GUI version indicator and the release workflow default tag are now
  **0.5.0**, published as a **pre-release**.

## Release packages

- `Ferrite-v0.5.0-ubuntu-x86_64.tar.gz`
- `Ferrite-v0.5.0-windows-x86_64.zip`
- `ferrite-convert-v0.5.0-ubuntu-x86_64` / `ferrite-convert-v0.5.0-windows-x86_64.exe`

The portable packages contain the server and converter binaries, `LICENSE`, `NOTICE.md`, and
`START-HERE.txt`. Vanilla-generated data is prepared locally from the official server jar.

## License

Ferrite is licensed under **GPL-3.0-or-later**. See [`LICENSE`](../LICENSE) and
[`NOTICE.md`](../NOTICE.md).
