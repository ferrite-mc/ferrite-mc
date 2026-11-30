# Beardifier and nether fortress blocks (2026-11-30)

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

## Not done

- Beardifier for the Nether and for non-jigsaw structures (stronghold `bury`, nether fossil
  `beard_thin`, trial chambers `encapsulate` when not assembled by `rust_jigsaw_exact`): only the
  overworld jigsaw structures are fed to it.
- Placement-time y correction of single-piece structures (buried treasure, shipwreck, ocean ruin,
  swamp hut, pyramids, igloo): vanilla mutates the piece box when the first chunk containing it is
  decorated, so the result depends on chunk generation order and has no fixed oracle.
- **Surface rules** (nether soul sand/soil, gravel, nylium, basalt; overworld biome surfaces) are
  still the approximate decorate pass, and carved cave mouths do not get the `hasGrass` repaint.
- The village's own chunk is not terrain-exact because real village houses are not generated; the
  placeholder shapes remain.
