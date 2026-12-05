# Beardifier and nether fortress blocks (2026-11-30)

> Note (2026-12-05): the `debug_*` oracle harnesses this report names were deleted from
> `rust_gen.rs`; their numbers are historical measurements, not runnable checks.

## Done

- **Nether fortress blocks** (`rust_fortress_blocks.rs`): the `postProcess` of all 14
  `NetherFortressPieces` types, clipped per chunk from every fortress that can reach it. Chests use a
  position-hashed loot seed (not vanilla's), and no block-level server dump has been compared yet.
- **Beardifier** (`ferrite-worldgen/src/beardifier.rs`): bury, beard_thin, beard_box, encapsulate and
  the junction kernel, added per block to the final density outside the `interpolated` part.
  Cells inside a structure's affected box skip the all-positive / all-non-positive shortcuts.
  The jigsaw assembly records projection, ground level delta and junctions for it.
- **Oracle**: `tests/fixtures/village_terrain_777.jsonl` holds the natural-terrain top of every column
  of 16 chunks around the village at chunk (38, 22), dumped from a real 26.3 server (seed 777). The
  test `terrain_around_a_village_matches_the_26_3_server` passes: 3839/3840 columns outside the
  village's own chunk. Regenerate with the ignored `dump_village_terrain_fixture`.

## Material system and ore veins (added later the same day)

- **`material.rs`** interprets the dimension's `material_rule` JSON (bedrock gradients, surface layers,
  bandlands, the water/steep/hole/stone-depth conditions) exactly like `MaterialSystem.buildSurface`:
  per-column surface depth noise, preliminary surface lookahead, fuzzy `BiomeManager` zoom
  (SHA-256 obfuscated seed), then carvers with the `hasGrass` repaint. The nether surface (soul sand
  valley, nylium, gravel, basalt layers) matches the oracle in the inspected columns.
- **`ore_vein.rs`** samples the copper/iron vein density functions like vanilla's `float`
  `InterpolatedFunction` (4x8x4 cells, lerp z, x, then y step). Oracle check
  (`debug_overworld_veins`): 32 of 32 `raw_iron_block`/`raw_copper_block` positions in 120 chunks match.
- **Nether fossil** (`beard_thin`, one piece) and every structure reference now use the +-12 box
  inflation of `Structure.adjustBoundingBox`; the nether is fed to the Beardifier.
- **Strongholds** (`rust_stronghold.rs`): the full piece tree (weights, small-door children, filler
  corridor, retry until a portal room exists, shift below sea level) feeds the `bury` Beardifier; both
  oracle strongholds match box for box.
- **Frozen ocean icebergs** in `material.rs`, verified against an oracle world.
- Fortress fences connect to soul sand and bone blocks.

## Not done

- Stronghold blocks (the layout is done, see `rust_stronghold.rs`).
- Placement-time y correction of single-piece structures (buried treasure, shipwreck, ocean ruin,
  swamp hut, pyramids, igloo): vanilla mutates the piece box when the first chunk containing it is
  decorated, so the result depends on chunk generation order and has no fixed oracle.
- Feature decoration (basalt blobs, disks, trees, ores) is not the vanilla pipeline, so overworld
  parity is limited to terrain, surface, carvers and veins.
- Not implemented in the material interpreter: the frozen-ocean surface extension and the
  `temperature` condition (no vanilla rule uses it).
- The village's own chunk is not terrain-exact because real village houses are not generated; the
  placeholder shapes remain. Chest loot seeds are not vanilla's.
