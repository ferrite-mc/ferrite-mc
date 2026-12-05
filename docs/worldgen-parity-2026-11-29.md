# Worldgen vanilla parity — status (updated 2026-11-30)

> Note (2026-12-05): the `debug_*` oracle harnesses this report names were deleted from
> `rust_gen.rs`; their numbers are historical measurements, not runnable checks.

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
| Beardifier (villages, fossils, all jigsaw structures) | `terrain_around_a_village_matches_the_26_3_server`: 3839/3840 columns |
| Nether fortress blocks | 191/195 oracle blocks (details in `beardifier-and-fortress-2026-11-30.md`) |
| Surface rules (`material.rs`) | nether layers (soul sand valley, nylium, basalt, gravel) exact in the inspected columns; bedrock gradients exact |
| Ore veins (`ore_vein.rs`) | `debug_overworld_veins`: 32/32 raw iron/copper block positions in 120 chunks |
| Stronghold piece layout (`rust_stronghold.rs`) | `stronghold_layouts_match_the_26_3_server`: two oracle strongholds (204 + 125 pieces), every box equal incl. the shift below sea level |
| Stronghold `bury` Beardifier | around the oracle stronghold at chunk (-29, -105), air/solid mismatches outside the piece boxes drop from 87,801 to 62,322 (the rest is decoration and unfinished features) |
| Frozen ocean icebergs (`frozenOceanExtension`) | 21,249 of our 21,876 `packed_ice`/`snow_block` blocks sit where the oracle has them; the oracle has more because the iceberg feature adds its own |
| `temperature` material condition | `Biome.getTemperature` with the frozen modifier and height adjustment; unit-tested (no vanilla rule uses it) |
| World carvers | ported with vanilla's seeding; carved cave mouths get the `hasGrass` repaint |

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

* Feature decoration: the `underground_ores` step is vanilla's (`rust_ore_features.rs`):
  `FeatureSorter` indices, `count` / `in_square` / `height_range` / `biome` / `rarity_filter`,
  `OreFeature` with the OCEAN_FLOOR_WG probe and the air-exposure discard, seeded with
  `WorldgenRandom.setDecorationSeed` / `setFeatureSeed`. Vanilla's `WorldgenRandom` builds every draw
  on `next(bits)` (the high bits of one xoroshiro `nextLong`), not on xoroshiro's own `nextInt` /
  `nextFloat`; `WorldgenRandom` in that file does the same. Against the seed-777 server
  (`debug_ore_blocks`, 49 chunks) about 178,900 of 179,983 ore / granite / diorite / andesite / tuff /
  gravel / dirt blocks agree (99.4 %). The 13 clay blocks the server has come from the
  `lush_caves_clay` / `disk_clay` features (other steps), not from `ore_clay`; the rest are veins that
  other chunks wrote into a neighbour first. Feature biome checks use vanilla's fiddled
  `BiomeManager.getBiome` lookup (`zoomed_quart`). The disk features of the step (`disk_clay`, `disk_sand`, `disk_gravel`, `disk_grass`: `heightmap`, `offset`,
  `block_predicate_filter`, rule-based state providers) run in the same engine; the 13 clay blocks of the
  oracle all match. Coal is the weakest ore (5,364 of 6,050) and the diffs cluster in the chunks of the
  village. Using the structure-adjusted heightmap of the neighbour chunks (any decoration order) gives
  byte-identical results, so heightmap order is not the cause. The terrain test's 242/256 columns differ
  by features and village blocks, not terrain, so that is not it either. The misses are whole veins
  (chunks 40,19 / 36,20 / 40,18 / 37,17 lose most of their coal along the z=0 edge, biomes match), i.e. one
  origin chunk's coal sequence desyncs; which origin and why is still open. Likeliest cause (not proven): the
  0.5 air-exposure discard of coal reads neighbouring blocks, and our caves differ from the server's in a few
  blocks per chunk (oracle: 3-4 chunks of 9 around 40,18 have 0..38 differing air/fluid blocks below y=50),
  which adds or drops one draw and shifts the rest of that origin's feature. Every other step (lakes, vegetation, trees,
  iceberg, ...) is still the approximate `rust_decorate.rs`; amethyst geodes are the exact `GeodeFeature` on the same engine.
* Stronghold blocks are generated (`rust_stronghold_blocks.rs`): all 11 piece types, the filler corridor, doors,
  chests, the portal room frames and silverfish spawner, from the exact layout, with the chunk's
  feature-seeded random (`stronghold` is surface structure #37, step 4; a sweep of the index 0..37
  confirms it: 7,480 wrong blocks at 37 against about 17,000 at every other index). The shapes match
  the seed-777 server. The brick variants are 83 % right: `generateBox` only draws a random number
  for blocks that are not air. Around the start piece the server has air (cave_air) in a shell one
  to two blocks outside the piece boxes (237 cells at distance 1 against 38 of ours, equal from
  distance 3 on; our terrain without the Beardifier is solid there too, so it is not the bury
  density and not a carver difference elsewhere in the chunk). The cause is not found yet; the
  skipAir sequence of the neighbouring pieces depends on it. Template-level `ChestCorridor` / `Library` chest loot seeds
  follow from the same sequence.
* Jigsaw structure blocks (villages, pillager outposts, bastions, ancient cities, trail ruins, trial
  chambers) are placed from the exact piece layout in every chunk a piece touches
  (`rust_structure_blocks.rs`): template blocks with rotation, `BlockIgnore` (air too for
  `legacy_single_pool_element`), jigsaw `final_state`, the `rule`, `protected_blocks` and `block_rot`
  processors, the terrain-matching gravity (`WORLD_SURFACE_WG`, -1) and waterlogging. Checked against the
  seed-777 server (`debug_structure_blocks`): village_plains 94.4% and village_snowy 91.1% of the blocks
  inside the piece boxes match; what remains is trees, ores and grass from the feature pipeline. Template entities (villagers, cats, horses ...) are placed in the chunk they stand in: the generator hands them over once
  (`take_structure_entities`) and the region spawns them with the chunk-generation animals (so only while mob spawning is on; unknown types such as `cushion` are dropped). Not
  modelled: The `capped` processor is implemented from the decompiled behaviour (shuffle of the piece's blocks seeded by the world seed and piece position) but could not be checked against an oracle: the trail ruins oracle world is void/flat. Chest loot seeds stay 0 like vanilla's template chests. Non-jigsaw structures (igloo,
  shipwreck, ruined portal, ...) keep the start-chunk approximation (`rust_decorate.rs`), and the
  stronghold has its layout only.
* Igloo pieces are implemented from the decompiled source but not oracle-checked; likewise desert/jungle
  pyramid, woodland mansion, ocean monument, end city (the seed-777 oracle area contains none).
* Buried treasure, shipwreck, ocean ruin and swamp hut y is the pre-placement constant. Vanilla
  corrects it from the heights of the columns inside the *chunk being written* when the first chunk
  containing the piece is decorated, so it depends on chunk generation order and cannot be matched
  to a fixed oracle.
* Nether biome ties (23) depend on vanilla's thread-local RTree `lastResult`, i.e. on which thread
  searched what before; two vanilla runs can disagree, so there is no fixed oracle.
* The village's own chunk uses placeholder houses; chest loot seeds are not vanilla's.

## 2026-12-02 update — ruined portal processors

`rust_pieces` now runs the `RuinedPortalPiece` processor chain instead of stamping the raw template:

- `BlockIgnoreProcessor.STRUCTURE_AND_AIR` when `air_pocket` is false, so template air no
  longer deletes the ocean water inside the piece box (`STRUCTURE_BLOCK` otherwise).
- `RuleProcessor`: gold block to air 30%, ocean-floor lava to magma, netherrack to magma 7%.
- `BlockAgeProcessor`: a `Mth.getSeed(worldPos)`-seeded random per block, both stair arrays
  drawn eagerly before the mossiness/pick draws, stone/stone bricks/chiseled stone bricks to
  cracked or mossy bricks/stairs, stairs/slabs/walls to mossy variants, obsidian to crying
  obsidian 15%.
- `mossiness`, `air_pocket` and the portal-only flag live on `TemplatePiece`; other template
  structures keep the plain placement they had.

`RuinedPortalPiece.postProcess` is modelled too: `spread_ruined_portal` runs the vanilla
`spreadNetherrack` loop (14x14 diamond around `BoundingBox.getCenter()`, the
`{1,1,1,1,1,1,1,.9,.9,.8,.7,.6,.4,.2}` distance probabilities, `rank = nextInt(8 - width/2)`,
`OCEAN_FLOOR_WG` surface heights, `|y - minY| <= 3`, 7% magma) and
`addNetherrackDripColumnsBelowPortal` / `addNetherrackDripColumn` (netherrack columns under the
frame at `minY`, 8-step drip at 50%). The random is the structure's
`setFeatureSeed(seed, 33, 4)` stream: `ruined_portal_ocean` is the 34th surface structure and
`SURFACE_STRUCTURES` is step 4. Cells outside the chunk being written still consume their draws
(vanilla only places the piece in the chunk that contains its bounding-box center).

Measured on the portal piece box (world x 17..30, y 38..46, z 16..24) of the seed
`-540760265` fixture chunk (1,1): 1,116 of 1,134 cells differed before the processor chain, 246
after it, and **100 after the spread/drip and the feature pass (91.2% of the box matches,
1,034/1,134)**. The frame matches exactly for obsidian (15), crying obsidian (2), mossy stone
brick walls (3) and the aged stairs/bricks. The randomised kelp/seagrass feature pass is live
(`randomized_int` age, the `block_column` heights and the `can_survive` rules).

Two exact-behaviour fixes moved the box from 152 to 100 differences:

- `BoundingBox.getCenter()` is the integer midpoint of the corners, `(minX + maxX) / 2`, not
  `minX + (maxX - minX + 1) / 2`; the spread's diamond was one block off on x (the actual
  portal piece is `[19, 38, 16, 32, 46, 24]`, centre x 25). This took 152 to 126.
- `placeNetherrackOrMagma` runs `BubbleColumnBlock.updateColumn` for every magma block placed
  under water (`setBlockAndUpdate`), so the spread's magma cells get bubble columns up to the
  water surface. Replaying that after the spread took 126 to 100 and fixed 48 bubble cells.

What remains is dominated by the spread's **neighbour-chunk reads**: vanilla's `WorldGenRegion`
sees the neighbour chunks' post-carver blocks and their decoration writes, while our generator
only writes the chunk being generated and treats every cell outside it as replaceable seabed.
That shifts the shared float stream, so 12 magma/netherrack cells differ, and the 29 bubble
columns above the spread's wrong magma set and the ~45 kelp/seagrass cells next to them follow
from those cells. The rest is five terrain-vs-template cells at the x=17 edge, one aged stair
at the frame, and two `waterlogged`-related water-vs-air cells where a gold-block rule output
is not re-watered the way the fixture is.

**100% parity is not reached yet.** The blocker is not the feature system any more; it is
neighbour-aware generation. The spread's RNG stream depends on reads of the 3x3 chunk region,
so matching it needs a final-block cache for neighbour chunks (and carvers/structures/features
already applied there) instead of the current per-chunk generator. That is the next milestone.
