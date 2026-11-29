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
| Overworld structure starts (mineshaft, buried treasure, shipwreck, ocean ruin, swamp hut, jigsaw) | `overworld_structure_starts_match_the_26_3_server`: 193/194 starts vs `tests/fixtures/overworld_structure_starts.jsonl` (three 1024x1024 block areas; one savanna village diverges from piece 74); x/z and piece layout exact, y only up to the placement-time offset |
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

## Known gaps

* Overworld `final_density` interpolates the noodle branch from corners instead of its four own
  `interpolated` nodes.
* `beardifier` is constant 0 (no terrain adaptation around structures).
* Igloo pieces are implemented from the decompiled source but not oracle-checked, like desert/jungle pyramid, woodland mansion, ocean monument, end
  city (the seed-777 oracle area contains none). Fortress piece blocks are not generated.
* Buried treasure, shipwreck, ocean ruin and swamp hut y is the pre-placement constant; vanilla
  moves them to the terrain at placement time.
* Nether biome ties (23) depend on vanilla's thread-local RTree `lastResult`.
