# Next-Wave Algorithmic & Structural Optimization Blueprint (Agent Handoff)

This document captures the remaining large architectural & algorithmic optimizations identified
across `ferrite-mc` 2.0.0 after landing the v3 hotpath, `survival_tick`, `shared_moves`,
`Outbound::SharedBatch`, `explosion.rs` direct-mapped cache, `redstone.rs` `FxMap`, and
`FworldStore` `RwLock` patches.

**Status 2026-12-05:** items 1 (`global.rs` dense slot visibility), 2 (delta recipe/advancement
revisions) and 7 (lighting worker-local arrays and the 9-bit pending mask) are in place. The
worldgen JSON memo is in too: `rust_ore_features.rs` parsed every placed feature per biome entry (2,726 calls
for 211 distinct features); `parse_placed`/`read_json` now memoise per data root, and
`every_biome_feature_parses` went from 96.6 s to 5.4 s (debug, 2026-12-05). The rest are still open.

## Remaining High-Impact Architectural Refactors (Ordered by ROI)

1. **`global.rs` Dense Slot Visibility (`seen: Vec<Option<SeenTarget>>`)** (`crates/ferrite-server/src/game/global.rs:342, 511`): Replace 640k/tick 128-bit `Uuid` HashMap probes with O(1) slot-indexed array lookups (**est. -40–60% on `global-tick/entity-tracking`**).
2. **`game/mod.rs` Delta-Only Recipe & Advancement Worker** (`crates/ferrite-server/src/game/mod.rs:4062`): Send only dirty `(Uuid, Arc<BTreeSet<String>>)` deltas to `recipe_worker` instead of cloning the full 800-player map (**drops `coordinator scan` p99 from 25 ms to <0.2 ms**).
3. **`ferrite-worldgen/src/density.rs` Flat RPN Bytecode VM + `chunk_gen.rs` AVX2 `get_value_2d_4x` Wiring**: Compile `Box<DensityFunction>` AST into a flat `Vec<DensityOp>` evaluated on a `[f64; 32]` stack (**+30–50% Overworld worldgen**).
4. **`ferrite-net/src/lib.rs` `write_vectored` (`writev`) + Linux `SO_REUSEPORT`**: Eliminate `batch_buf` memcpy for unencrypted `SharedFrame` batches at 60+ MiB/s.
5. **`ferrite-nbt/src/binary.rs` Zero-Copy / `simdnbt`-Style Chunk NBT Decoder**: Borrowed `CompoundRef<'a>` reader avoiding per-key `String` + `BTreeMap` allocations during chunk load (**2–3x load speedup**).
6. **`ferrite-world/src/fworld.rs` Format v4 (`u64` Total Size + Footer Chunk Index + `mmap`)**: Break 4 GiB uncompressed ceiling and enable demand-paged cold chunks.
7. **`ferrite-light/src/lib.rs` Worker-Local `[u8; 2048]` + 9-Bit `pending` Mask**: Eliminate per-write `Arc::make_mut` atomic refcount checks and `HashSet<(i32, i32)>` during BFS.
8. **`ferrite-entity/src/path.rs` 4-ary Heap + `BlockState -> PathType` `u8` LUT**: Cache-friendly 4-ary heap + O(1) `state: u16` path type lookup.
9. **`game/region.rs` `PlayerInventory::revision` Armor Cache & Atomic `difficulty`**: O(1) armor enchantment checks even for fully armored PvP players; lock-free `AtomicU8` difficulty reads per region tick.
10. **Workspace Hygiene**: Consolidate 7x duplicated `FxHasher` into `ferrite-math::fx` and split 87k inline test lines out of `crates/ferrite-server/src/game/` into `tests/`.
