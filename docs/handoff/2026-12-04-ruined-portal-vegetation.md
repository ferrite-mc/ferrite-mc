# Ruined portal box: remaining vegetation cells (2026-12-04)

> Note (2026-12-05): `debug_ruined_portal_box` was deleted from `rust_gen.rs`; the numbers below
> are historical measurements, not a runnable check.

State on `main` (commit `6222a6cd`, the re-applied block-column/water work): the
`debug_ruined_portal_box` oracle box (`fixture-world`, seed `-540760265`, chunk (1,1),
box `17,38,16..30,46,24`) is 1134 cells, 1103 same, **21 diff**:

- 20 vegetation cells (`seagrass` / `tall_seagrass` / `kelp` / `kelp_plant` vs `water`).
- 1 real cell: `(22,39,19)` is air with us and water with vanilla, and the
  pre-structure terrain there is **gravel** in our chunk (vanilla's ocean floor is one
  block lower at that column).

The seed-777 oracle world has a single ruined portal in a chunk with
`structure_starts` but no block data, so block comparison uses `fixture-world`.

## What was measured today

All runs use the parameterized harness (`PORTAL_WORLD`, `PORTAL_SEED`, `PORTAL_CHUNK`,
`PORTAL_BOX`), release build, same box:

| code | diff |
|---|---|
| `main` (block-column probe + water restore, live own-chunk `OCEAN_FLOOR_WG` scan) | **21** |
| + freeze own-chunk `OCEAN_FLOOR_WG` to the ore host's floors (pre-structure) | 67 |
| + freeze own-chunk `OCEAN_FLOOR_WG` to `ocean_floor_of` after the template/spread | 27 |

So the bare-terrain floors are too low under the portal platform (the features then
try to place inside the netherrack and skip), while freezing later than the live scan
also shifts the stream. The live scan is the closest of the three: writing
seagrass/kelp does not move `OCEAN_FLOOR_WG` (they are not motion-blocking), which
is why a frozen post-template value could not beat it either.

## Vanilla internals (verified with javap on the 26.3 classes)

- `ChunkStatus`: `structure_starts`, `structure_references` and `biomes`
  `heightmapsAfter` = `WORLDGEN_HEIGHTMAPS`; `terrain` and `features` = `FINAL_HEIGHTMAPS`.
  `ProtoChunk.setBlockState` only updates the heightmaps in
  `getPersistedStatus().heightmapsAfter()`, so `OCEAN_FLOOR_WG` is never updated during
  the `FEATURES` status; it is created by `getOrCreateHeightmapUnprimed` on the first
  query of that status.
- `ChunkStatusTasks.generateFeatures` only runs `applyBiomeDecoration` and
  `Blender.generateBorderTicks`; the `primeHeightmaps(MOTION_BLOCKING, ..., OCEAN_FLOOR,
  WORLD_SURFACE)` call lives in `buildTerrain` (the `TERRAIN` status).
- `RuinedPortalPiece.getSurfaceY` is `getHeight(OCEAN_FLOOR_WG, x, z) - 1`, so the spread
  writes at the top solid block; `spreadNetherrack`/`addNetherrackDripColumnsBelowPortal`
  run in `postProcess` after `super.postProcess` places the template.

## Remaining cause

With an identical pre-vegetation chunk and the live heightmap, the 20 vegetation cells
are a local desync of the seagrass/kelp entry stream: the first differing predicate is
very likely at the columns where our pre-structure floor differs by one (`(22,39,19)`,
gravel vs water) or under the platform, which flips one placement and shifts the rest of
that chunk's entry. That is a carver/terrain parity gap, not a ruined-portal placement
bug; the ruined portal template, netherrack spread, obsidian, lava and chests already
match the oracle inside the box.
