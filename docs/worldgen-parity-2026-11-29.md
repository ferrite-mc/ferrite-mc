# Worldgen vanilla parity — status (2026-11-29)

Oracle method: a real 26.3 server run (flat/normal worlds, datapack force-load), region files read
with `mca.py`, compared against Rust tests that embed checksums. Vanilla sources were decompiled
locally with Vineflower; nothing from Mojang is committed.

## Verified identical to the server

| Area | Evidence |
|---|---|
| Random-spread placement, strongholds | structure start chunks equal the server's |
| Jigsaw assembly (`rust_jigsaw_exact.rs`) | oracle checksum test (villages, outposts, trails, trials, camps, city) |
| Nether biomes | legacy float `temperature`/`vegetation` noise, quantised fitness; 23 RTree ties remain |
| Nether structure starts (fossils, ruined portals, bastions, fortresses, ...) | `nether_structure_starts_match_the_26_3_server`: 83/83 starts, FNV-1a pinned |
| Overworld structure starts (mineshaft, buried treasure, shipwreck, ocean ruin, swamp hut, jigsaw) | `overworld_structure_starts_match_the_26_3_server`: 319/322 starts vs `tests/fixtures/overworld_structure_starts.jsonl` (eight oracle areas; two savanna villages and one desert village differ); x/z and piece layout exact, y only up to the placement-time offset |
| Overworld surface (fixture) | 99.24 % exact `OCEAN_FLOOR` columns, 100 % biomes |

## What changed in the density pipeline

* `legacy_random_source: true` (nether, end, caves, floating islands) seeds noises with
  `LegacyRandomSource` (`fromHashOf` = Java `String.hashCode ^ seed`), blended noise with
  `LegacyRandomSource(seed)`, and end islands with `LegacyRandomSource(seed)` + `consumeCount(17292)`.
* `NormalNoise` and `old_blended_noise` sample as 26.3's float `NoiseStack`
  (`SmearedPerlinNoise` y-snapping, interleaved first/second stacks).
* `interpolated` is a real node: its input is sampled at cell corners and interpolated in `f32`
  (`fillCell`: z, then x, then `value += step` in y); the surrounding `squeeze` runs per block.
  `min(squeeze(interpolated), other)` interpolates both operands.
* The lava sea fills `y < sea_level`.

## End

* `TheEndBiomeSource` works in chunk coordinates (main island within 64 chunks) and samples the
  height noise at the chunk's `(chunk * 2 + 1) * 8` coordinates; both were wrong before.
* 26.3's `end_outer_islands` is the float, 8-block-section `EndIslandFunction`; the old
  `EndIslandDensityFunction` port was replaced. Against the server: biomes 100 %, column heights
  99.9 % near the origin and 96.9 % on the outer islands (the rest are pillars/features).
* End cities (`EndCityPieces`: house tower, towers, fat towers, bridges, ship) match the server:
  `end_structure_starts_match_the_26_3_server`, 10 starts / 589 pieces.

## Known gaps

* Overworld `final_density` interpolates the noodle branch from corners instead of its four own
  `interpolated` nodes.
* `beardifier` is constant 0 (no terrain adaptation around structures).
* Igloo pieces are implemented from the decompiled source but not oracle-checked; likewise desert/jungle pyramid, woodland mansion, ocean monument, end
  city (the seed-777 oracle area contains none). Fortress piece blocks are not generated.
* Buried treasure, shipwreck, ocean ruin and swamp hut y is the pre-placement constant; vanilla
  moves them to the terrain at placement time.
* Nether biome ties (23) depend on vanilla's thread-local RTree `lastResult`.
