//! The blocks of the mineshaft, one function per `MineshaftPieces` piece type, written from the
//! behaviour of the 26.3 server (`postProcess` of each piece, `StructurePiece.generateBox`,
//! `generateMaybeBox`, `placeBlock`); it contains no Mojang code or assets.
//!
//! Every call mirrors a vanilla call in the piece's local coordinates and is clipped to the chunk
//! being generated. The random source is the chunk's feature-seeded `WorldgenRandom`
//! (`setDecorationSeed` + `setFeatureSeed`), shared by all pieces of the mineshafts of one
//! structure type in the chunk.
//!
//! The chest minecart of a corridor chest is not spawned (its rail and its random draws are).
//!
//! A spider corridor's `hasPlacedSpider` flag lives on the layout, which is cached per structure
//! start, so it survives across the chunk passes of that start like vanilla's persisted `hps`
//! field: the first pass that can place the spawner does, and every later pass skips the spider
//! block and its random draws. As in vanilla, which pass is first follows the chunk generation
//! order.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::decorate::DecoratedBlockEntity;
use super::mineshaft::{Kind, Layout, Piece};
use super::ore_features::WorldgenRandom;
use super::stronghold_blocks::Chunk;
use crate::game::structure_template::{Mirror, Rotation, parse_state, transform_state};

/// `GenerationStep.Decoration.UNDERGROUND_STRUCTURES`.
pub(super) const STEP: i64 = 3;
/// Position of `mineshaft` among the `underground_structures` (registry order, alphabetical).
pub(super) const INDEX_NORMAL: i64 = 1;
/// Position of `mineshaft_mesa` among the `underground_structures`.
pub(super) const INDEX_MESA: i64 = 2;

const NORTH: u8 = 0;
const EAST: u8 = 1;
const SOUTH: u8 = 2;
const WEST: u8 = 3;

fn st(text: &'static str) -> u16 {
    static CACHE: OnceLock<Mutex<HashMap<&'static str, u16>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *cache.entry(text).or_insert_with(|| {
        parse_state(text).unwrap_or_else(|| panic!("unknown block state {text}"))
    })
}

/// `WorldgenRandom.setDecorationSeed` followed by `setFeatureSeed(.., index, STEP)`.
pub(super) fn feature_random(
    world_seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    index: i64,
) -> WorldgenRandom {
    super::ore_features::decoration_random(world_seed, chunk_x, chunk_z, index, STEP)
}

/// `StructurePiece.setOrientation`: the rotation and mirror of a piece facing `direction`.
fn rotation_and_mirror(direction: u8) -> (Rotation, Mirror) {
    match direction {
        SOUTH => (Rotation::None, Mirror::LeftRight),
        WEST => (Rotation::Clockwise90, Mirror::LeftRight),
        EAST => (Rotation::Clockwise90, Mirror::None),
        _ => (Rotation::None, Mirror::None),
    }
}

/// What the chunk generator tells the pieces about the terrain and the biome around them.
pub(super) struct Surroundings<'a> {
    /// `Heightmap.OCEAN_FLOOR_WG` of the chunk's columns, `(z & 15) * 16 + (x & 15)`.
    pub floors: &'a [i32; 256],
    /// Whether the biome at a block is `#minecraft:mineshaft_blocking` (the deep dark).
    pub blocking_biome: &'a dyn Fn(i32, i32, i32) -> bool,
}

struct Names {
    planks: u16,
    wood: u16,
    fence: u16,
    planks_name: &'static str,
    wood_name: &'static str,
    fence_name: &'static str,
}

fn names(mesa: bool) -> Names {
    if mesa {
        Names {
            planks: st("minecraft:dark_oak_planks"),
            wood: st("minecraft:dark_oak_log"),
            fence: st("minecraft:dark_oak_fence"),
            planks_name: "minecraft:dark_oak_planks",
            wood_name: "minecraft:dark_oak_log",
            fence_name: "minecraft:dark_oak_fence",
        }
    } else {
        Names {
            planks: st("minecraft:oak_planks"),
            wood: st("minecraft:oak_log"),
            fence: st("minecraft:oak_fence"),
            planks_name: "minecraft:oak_planks",
            wood_name: "minecraft:oak_log",
            fence_name: "minecraft:oak_fence",
        }
    }
}

fn is_air(state: u16) -> bool {
    ferrite_data::block_props::get(state).is_air
}

fn is_liquid(state: u16) -> bool {
    ferrite_data::blocks::state(state)
        .is_some_and(|(name, _)| matches!(name, "minecraft:water" | "minecraft:lava"))
}

fn name_of(state: u16) -> &'static str {
    ferrite_data::blocks::state(state).map_or("", |(name, _)| name)
}

/// `BlockState.isFaceSturdy(.., direction)` for a full face: `direction` is 0 west, 1 east,
/// 2 down, 3 up, 4 north, 5 south.
fn face_full(state: u16, direction: usize) -> bool {
    ferrite_data::block_props::face_occlusion_id(state, direction) == 1
}

/// `Block.canSupportCenter(.., Direction.DOWN)`: a full bottom face, or a centre post the
/// 2x2 centre of the face rests on (fences, walls, bars and panes). `MineShaftCorridor` uses it
/// to decide whether a pillar can hang a chain below the block above.
fn supports_center_below(state: u16) -> bool {
    if face_full(state, 2) {
        return true;
    }
    let name = name_of(state);
    (name.ends_with("_fence") || name.ends_with("_wall") || name.ends_with("_pane"))
        || name == "minecraft:iron_bars"
}

/// `StructurePiece.isReplaceableByStructures`.
fn replaceable_by_structures(state: u16) -> bool {
    is_air(state)
        || is_liquid(state)
        || matches!(
            name_of(state),
            "minecraft:glow_lichen" | "minecraft:seagrass" | "minecraft:tall_seagrass"
        )
}

fn falling(state: u16) -> bool {
    let name = name_of(state);
    name.ends_with("sand")
        || name.ends_with("gravel")
        || name.ends_with("concrete_powder")
        || name.ends_with("anvil")
        || name == "minecraft:dragon_egg"
}

struct Placer<'a, 'b, 'c> {
    chunk: &'a mut Chunk<'b>,
    random: &'a mut WorldgenRandom,
    piece: Piece,
    names: Names,
    around: &'a Surroundings<'c>,
    /// Pieces without an orientation (the room and the crossing) use world coordinates.
    oriented: bool,
    rotation: Rotation,
    mirror: Mirror,
    has_placed_spider: bool,
}

impl Placer<'_, '_, '_> {
    fn world(&self, x: i32, y: i32, z: i32) -> [i32; 3] {
        let b = self.piece.bounds;
        if !self.oriented {
            return [x, y, z];
        }
        let (wx, wz) = match self.piece.direction {
            NORTH => (b[0] + x, b[5] - z),
            SOUTH => (b[0] + x, b[2] + z),
            WEST => (b[3] - z, b[2] + x),
            _ => (b[0] + z, b[2] + x),
        };
        [wx, y + b[1], wz]
    }

    /// `chunkBB.isInside` for the chunk and the generation height range.
    fn index(&self, pos: [i32; 3]) -> Option<usize> {
        let lx = pos[0] - self.chunk.chunk_x * 16;
        let lz = pos[2] - self.chunk.chunk_z * 16;
        let height = (self.chunk.blocks.len() / 256) as i32;
        if !(0..16).contains(&lx)
            || !(0..16).contains(&lz)
            || pos[1] <= self.chunk.min_y
            || pos[1] >= self.chunk.min_y + height
        {
            return None;
        }
        Some(((pos[1] - self.chunk.min_y) as usize) * 256 + lz as usize * 16 + lx as usize)
    }

    /// `StructurePiece.getBlock`: outside the chunk reads as air.
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        match self.index(self.world(x, y, z)) {
            Some(index) => self.chunk.blocks[index],
            None => st("minecraft:air"),
        }
    }

    /// `level.getBlockState` at a world position of the chunk's own columns; above the generated
    /// sections it is air.
    fn world_block(&self, pos: [i32; 3]) -> u16 {
        let lx = pos[0] - self.chunk.chunk_x * 16;
        let lz = pos[2] - self.chunk.chunk_z * 16;
        let layer = pos[1] - self.chunk.min_y;
        let height = (self.chunk.blocks.len() / 256) as i32;
        if !(0..16).contains(&lx) || !(0..16).contains(&lz) || layer < 0 || layer >= height {
            return st("minecraft:air");
        }
        self.chunk.blocks[layer as usize * 256 + lz as usize * 16 + lx as usize]
    }

    fn set_world(&mut self, pos: [i32; 3], state: u16) {
        let lx = pos[0] - self.chunk.chunk_x * 16;
        let lz = pos[2] - self.chunk.chunk_z * 16;
        let layer = pos[1] - self.chunk.min_y;
        let height = (self.chunk.blocks.len() / 256) as i32;
        if (0..16).contains(&lx) && (0..16).contains(&lz) && layer >= 0 && layer < height {
            self.chunk.blocks[layer as usize * 256 + lz as usize * 16 + lx as usize] = state;
            self.chunk.max_written_y = self.chunk.max_written_y.max(pos[1]);
        }
    }

    /// `MineShaftPiece.canBeReplaced`.
    fn can_be_replaced(&self, x: i32, y: i32, z: i32) -> bool {
        let name = name_of(self.block(x, y, z));
        name != self.names.planks_name
            && name != self.names.wood_name
            && name != self.names.fence_name
            && name != "minecraft:iron_chain"
    }

    /// `StructurePiece.placeBlock`.
    fn put(&mut self, state: u16, x: i32, y: i32, z: i32) {
        let pos = self.world(x, y, z);
        let Some(index) = self.index(pos) else {
            return;
        };
        if !self.can_be_replaced(x, y, z) {
            return;
        }
        self.chunk.blocks[index] = transform_state(state, self.rotation, self.mirror);
        self.chunk.max_written_y = self.chunk.max_written_y.max(pos[1]);
    }

    /// `StructurePiece.isInterior`.
    fn interior(&self, x: i32, y: i32, z: i32) -> bool {
        let pos = self.world(x, y + 1, z);
        if self.index(pos).is_none() {
            return false;
        }
        let column =
            ((pos[2] - self.chunk.chunk_z * 16) * 16 + (pos[0] - self.chunk.chunk_x * 16)) as usize;
        pos[1] < self.around.floors[column]
    }

    /// `generateBox` with an edge and a fill block.
    fn fill(&mut self, b: [i32; 6], edge: u16, fill: u16, skip_air: bool) {
        for y in b[1]..=b[4] {
            for x in b[0]..=b[3] {
                for z in b[2]..=b[5] {
                    if skip_air && is_air(self.block(x, y, z)) {
                        continue;
                    }
                    let on_edge =
                        y == b[1] || y == b[4] || x == b[0] || x == b[3] || z == b[2] || z == b[5];
                    self.put(if on_edge { edge } else { fill }, x, y, z);
                }
            }
        }
    }

    fn air_box(&mut self, b: [i32; 6]) {
        let cave_air = st("minecraft:cave_air");
        self.fill(b, cave_air, cave_air, false);
    }

    /// `generateMaybeBox`.
    fn maybe_box(
        &mut self,
        probability: f32,
        b: [i32; 6],
        edge: u16,
        fill: u16,
        has_to_be_inside: bool,
    ) {
        for y in b[1]..=b[4] {
            for x in b[0]..=b[3] {
                for z in b[2]..=b[5] {
                    if self.random.next_f32() > probability
                        || has_to_be_inside && !self.interior(x, y, z)
                    {
                        continue;
                    }
                    let on_edge =
                        y == b[1] || y == b[4] || x == b[0] || x == b[3] || z == b[2] || z == b[5];
                    self.put(if on_edge { edge } else { fill }, x, y, z);
                }
            }
        }
    }

    /// `maybeGenerateBlock`.
    fn maybe(&mut self, probability: f32, state: u16, x: i32, y: i32, z: i32) {
        if self.random.next_f32() < probability {
            self.put(state, x, y, z);
        }
    }

    /// `generateUpperHalfSphere`.
    fn upper_half_sphere(&mut self, b: [i32; 6], fill: u16) {
        let diag_x = (b[3] - b[0] + 1) as f32;
        let diag_y = (b[4] - b[1] + 1) as f32;
        let diag_z = (b[5] - b[2] + 1) as f32;
        let cx = b[0] as f32 + diag_x / 2.0;
        let cz = b[2] as f32 + diag_z / 2.0;
        for y in b[1]..=b[4] {
            let ny = (y - b[1]) as f32 / diag_y;
            for x in b[0]..=b[3] {
                let nx = (x as f32 - cx) / (diag_x * 0.5);
                for z in b[2]..=b[5] {
                    let nz = (z as f32 - cz) / (diag_z * 0.5);
                    let dist = nx * nx + ny * ny + nz * nz;
                    if dist <= 1.05 {
                        self.put(fill, x, y, z);
                    }
                }
            }
        }
    }

    /// `MineShaftPiece.isInInvalidLocation`.
    fn invalid_location(&self) -> bool {
        let b = self.piece.bounds;
        let (x0, z0) = (self.chunk.chunk_x * 16, self.chunk.chunk_z * 16);
        let chunk_min_y = self.chunk.min_y + 1;
        let chunk_max_y = self.chunk.min_y + (self.chunk.blocks.len() / 256) as i32 - 1;
        let bx0 = (b[0] - 1).max(x0);
        let by0 = (b[1] - 1).max(chunk_min_y);
        let bz0 = (b[2] - 1).max(z0);
        let bx1 = (b[3] + 1).min(x0 + 15);
        let by1 = (b[4] + 1).min(chunk_max_y);
        let bz1 = (b[5] + 1).min(z0 + 15);
        let centre = [(bx0 + bx1) / 2, (by0 + by1) / 2, (bz0 + bz1) / 2];
        if (self.around.blocking_biome)(centre[0], centre[1], centre[2]) {
            return true;
        }
        let liquid = |x: i32, y: i32, z: i32| is_liquid(self.world_block([x, y, z]));
        for x in bx0..=bx1 {
            for z in bz0..=bz1 {
                if liquid(x, by0, z) || liquid(x, by1, z) {
                    return true;
                }
            }
        }
        for x in bx0..=bx1 {
            for y in by0..=by1 {
                if liquid(x, y, bz0) || liquid(x, y, bz1) {
                    return true;
                }
            }
        }
        for z in bz0..=bz1 {
            for y in by0..=by1 {
                if liquid(bx0, y, z) || liquid(bx1, y, z) {
                    return true;
                }
            }
        }
        false
    }

    /// `MineShaftPiece.setPlanksBlock`.
    fn planks_block(&mut self, x: i32, y: i32, z: i32) {
        if !self.interior(x, y, z) {
            return;
        }
        let pos = self.world(x, y, z);
        if !face_full(self.world_block(pos), 3) {
            let planks = self.names.planks;
            self.set_world(pos, planks);
        }
    }

    /// `MineShaftPiece.isSupportingBox`.
    fn supporting_box(&self, x0: i32, x1: i32, y1: i32, z0: i32) -> bool {
        (x0..=x1).all(|x| !is_air(self.block(x, y1 + 1, z0)))
    }

    /// `MineShaftCrossing.placeSupportPillar`.
    fn support_pillar(&mut self, x: i32, y0: i32, z: i32, y1: i32) {
        if !is_air(self.block(x, y1 + 1, z)) {
            let planks = self.names.planks;
            let cave_air = st("minecraft:cave_air");
            self.fill([x, y0, z, x, y1, z], planks, cave_air, false);
        }
    }

    fn crossing(&mut self) {
        if self.invalid_location() {
            return;
        }
        let b = self.piece.bounds;
        let two_floored = b[4] - b[1] + 1 > 3;
        if two_floored {
            self.air_box([b[0] + 1, b[1], b[2], b[3] - 1, b[1] + 3 - 1, b[5]]);
            self.air_box([b[0], b[1], b[2] + 1, b[3], b[1] + 3 - 1, b[5] - 1]);
            self.air_box([b[0] + 1, b[4] - 2, b[2], b[3] - 1, b[4], b[5]]);
            self.air_box([b[0], b[4] - 2, b[2] + 1, b[3], b[4], b[5] - 1]);
            self.air_box([b[0] + 1, b[1] + 3, b[2] + 1, b[3] - 1, b[1] + 3, b[5] - 1]);
        } else {
            self.air_box([b[0] + 1, b[1], b[2], b[3] - 1, b[4], b[5]]);
            self.air_box([b[0], b[1], b[2] + 1, b[3], b[4], b[5] - 1]);
        }
        self.support_pillar(b[0] + 1, b[1], b[2] + 1, b[4]);
        self.support_pillar(b[0] + 1, b[1], b[5] - 1, b[4]);
        self.support_pillar(b[3] - 1, b[1], b[2] + 1, b[4]);
        self.support_pillar(b[3] - 1, b[1], b[5] - 1, b[4]);
        let y = b[1] - 1;
        for x in b[0]..=b[3] {
            for z in b[2]..=b[5] {
                self.planks_block(x, y, z);
            }
        }
    }

    fn stairs(&mut self) {
        if self.invalid_location() {
            return;
        }
        self.air_box([0, 5, 0, 2, 7, 1]);
        self.air_box([0, 0, 7, 2, 2, 8]);
        for i in 0..5 {
            self.air_box([0, 5 - i - i32::from(i < 4), 2 + i, 2, 7 - i, 2 + i]);
        }
    }

    fn room(&mut self, entrances: &[[i32; 6]]) {
        if self.invalid_location() {
            return;
        }
        let b = self.piece.bounds;
        self.air_box([b[0], b[1] + 1, b[2], b[3], (b[1] + 3).min(b[4]), b[5]]);
        for e in entrances {
            self.air_box([e[0], e[4] - 2, e[2], e[3], e[4], e[5]]);
        }
        let cave_air = st("minecraft:cave_air");
        self.upper_half_sphere([b[0], b[1] + 4, b[2], b[3], b[4], b[5]], cave_air);
    }

    /// `MineShaftCorridor.fillPillarDownOrChainUp`.
    fn pillar_down_or_chain_up(&mut self, pillar: u16, x: i32, y: i32, z: i32) {
        let origin = self.world(x, y, z);
        if self.index(origin).is_none() {
            return;
        }
        let min_y = self.chunk.min_y;
        let max_y = min_y + (self.chunk.blocks.len() / 256) as i32 - 1;
        let world_y = origin[1];
        let mut distance = 1;
        let mut check_below = true;
        let mut check_above = true;
        while check_below || check_above {
            if check_below {
                let at = [origin[0], world_y - distance, origin[2]];
                let below = self.world_block(at);
                let empty_below =
                    replaceable_by_structures(below) && name_of(below) != "minecraft:lava";
                if !empty_below && face_full(below, 3) {
                    for pillar_y in (world_y - distance + 1)..world_y {
                        self.set_world([origin[0], pillar_y, origin[2]], pillar);
                    }
                    return;
                }
                check_below = distance <= 20 && empty_below && at[1] > min_y + 1;
            }
            if check_above {
                let at = [origin[0], world_y + distance, origin[2]];
                let above = self.world_block(at);
                let empty_above = replaceable_by_structures(above);
                if !empty_above && supports_center_below(above) && !falling(above) {
                    let fence = self.names.fence;
                    self.set_world([origin[0], world_y + 1, origin[2]], fence);
                    let chain = st("minecraft:iron_chain");
                    for pillar_y in (world_y + 2)..(world_y + distance) {
                        self.set_world([origin[0], pillar_y, origin[2]], chain);
                    }
                    return;
                }
                check_above = distance <= 50 && empty_above && at[1] < max_y;
            }
            distance += 1;
        }
    }

    /// `MineShaftCorridor.placeDoubleLowerOrUpperSupport`.
    fn double_support(&mut self, x: i32, y: i32, z: i32) {
        let wood = self.names.wood;
        for dx in [0, 2] {
            if name_of(self.block(x + dx, y, z)) == self.names.planks_name {
                self.pillar_down_or_chain_up(wood, x + dx, y, z);
            }
        }
    }

    fn fence_with(&self, side: &str) -> u16 {
        let text = format!("{}[{side}=true]", self.names.fence_name);
        parse_state(&text).unwrap_or(self.names.fence)
    }

    /// `MineShaftCorridor.placeSupport`.
    fn support(&mut self, x0: i32, y0: i32, z: i32, y1: i32, x1: i32) {
        if !self.supporting_box(x0, x1, y1, z) {
            return;
        }
        let cave_air = st("minecraft:cave_air");
        let planks = self.names.planks;
        let west_fence = self.fence_with("west");
        let east_fence = self.fence_with("east");
        self.fill([x0, y0, z, x0, y1 - 1, z], west_fence, cave_air, false);
        self.fill([x1, y0, z, x1, y1 - 1, z], east_fence, cave_air, false);
        if self.random.next_i32_bound(4) == 0 {
            self.fill([x0, y1, z, x0, y1, z], planks, cave_air, false);
            self.fill([x1, y1, z, x1, y1, z], planks, cave_air, false);
        } else {
            self.fill([x0, y1, z, x1, y1, z], planks, cave_air, false);
            self.maybe(
                0.05,
                st("minecraft:wall_torch[facing=south]"),
                x0 + 1,
                y1,
                z - 1,
            );
            self.maybe(
                0.05,
                st("minecraft:wall_torch[facing=north]"),
                x0 + 1,
                y1,
                z + 1,
            );
        }
    }

    /// `MineShaftCorridor.maybePlaceCobWeb`.
    fn maybe_cobweb(&mut self, probability: f32, x: i32, y: i32, z: i32) {
        if self.interior(x, y, z)
            && self.random.next_f32() < probability
            && self.sturdy_neighbours(x, y, z, 2)
        {
            self.put(st("minecraft:cobweb"), x, y, z);
        }
    }

    /// `MineShaftCorridor.hasSturdyNeighbours`.
    fn sturdy_neighbours(&self, x: i32, y: i32, z: i32, count: usize) -> bool {
        let pos = self.world(x, y, z);
        // `Direction.values()`: down, up, north, south, west, east, with the face of the
        // neighbour that looks back at the cell.
        let steps: [([i32; 3], usize); 6] = [
            ([0, -1, 0], 3),
            ([0, 1, 0], 2),
            ([0, 0, -1], 5),
            ([0, 0, 1], 4),
            ([-1, 0, 0], 1),
            ([1, 0, 0], 0),
        ];
        let mut sturdy = 0;
        for (step, back) in steps {
            let at = [pos[0] + step[0], pos[1] + step[1], pos[2] + step[2]];
            if self.index(at).is_some() && face_full(self.world_block(at), back) {
                sturdy += 1;
                if sturdy >= count {
                    return true;
                }
            }
        }
        false
    }

    /// `MineShaftCorridor.createChest`: the rail under the chest minecart; the minecart itself is
    /// not spawned.
    fn chest_rail(&mut self, x: i32, y: i32, z: i32) {
        let pos = self.world(x, y, z);
        if self.index(pos).is_none() {
            return;
        }
        let below = [pos[0], pos[1] - 1, pos[2]];
        if is_air(self.world_block(pos)) && !is_air(self.world_block(below)) {
            let shape = if self.random.next_bool() {
                st("minecraft:rail[shape=north_south]")
            } else {
                st("minecraft:rail[shape=east_west]")
            };
            self.put(shape, x, y, z);
            // `chest.setLootTable(lootTable, random.nextLong())`.
            self.random.next_i64();
        }
    }

    fn corridor(&mut self) {
        if self.invalid_location() {
            return;
        }
        let b = self.piece.bounds;
        let along_z = matches!(self.piece.direction, NORTH | SOUTH);
        let span = if along_z {
            b[5] - b[2] + 1
        } else {
            b[3] - b[0] + 1
        };
        let sections = span / 5;
        let length = sections * 5 - 1;
        let cave_air = st("minecraft:cave_air");
        self.air_box([0, 0, 0, 2, 1, length]);
        self.maybe_box(0.8, [0, 2, 0, 2, 2, length], cave_air, cave_air, false);
        if self.piece.spider {
            self.maybe_box(
                0.6,
                [0, 0, 0, 2, 1, length],
                st("minecraft:cobweb"),
                cave_air,
                true,
            );
        }
        for section in 0..sections {
            let z = 2 + section * 5;
            self.support(0, 0, z, 2, 2);
            self.maybe_cobweb(0.1, 0, 2, z - 1);
            self.maybe_cobweb(0.1, 2, 2, z - 1);
            self.maybe_cobweb(0.1, 0, 2, z + 1);
            self.maybe_cobweb(0.1, 2, 2, z + 1);
            self.maybe_cobweb(0.05, 0, 2, z - 2);
            self.maybe_cobweb(0.05, 2, 2, z - 2);
            self.maybe_cobweb(0.05, 0, 2, z + 2);
            self.maybe_cobweb(0.05, 2, 2, z + 2);
            if self.random.next_i32_bound(100) == 0 {
                self.chest_rail(2, 0, z - 1);
            }
            if self.random.next_i32_bound(100) == 0 {
                self.chest_rail(0, 0, z + 1);
            }
            if !self.piece.spider || self.has_placed_spider {
                continue;
            }
            let new_z = z - 1 + self.random.next_i32_bound(3);
            let pos = self.world(1, 0, new_z);
            if self.index(pos).is_none() || !self.interior(1, 0, new_z) {
                continue;
            }
            self.has_placed_spider = true;
            self.set_world(pos, st("minecraft:spawner"));
            let lx = (pos[0] - self.chunk.chunk_x * 16) as u8;
            let lz = (pos[2] - self.chunk.chunk_z * 16) as u8;
            self.chunk.entities.push((
                (lx, pos[1], lz),
                DecoratedBlockEntity::MobSpawner {
                    entity_id: "minecraft:cave_spider",
                },
            ));
        }
        for x in 0..=2 {
            for z in 0..=length {
                self.planks_block(x, -1, z);
            }
        }
        self.double_support(0, -1, 2);
        if sections > 1 {
            self.double_support(0, -1, length - 2);
        }
        if self.piece.rails {
            let rail = st("minecraft:rail[shape=north_south]");
            for z in 0..=length {
                let floor = self.block(1, -1, z);
                if is_air(floor) || !ferrite_data::block_props::get(floor).is_solid_render {
                    continue;
                }
                let probability = if self.interior(1, 0, z) { 0.7 } else { 0.9 };
                self.maybe(probability, rail, 1, 0, z);
            }
        }
    }
}

/// `StructureStart.placeInChunk` for one mineshaft: every piece that touches the chunk, in order.
pub(super) fn place_chunk(
    layout: &Layout,
    chunk: &mut Chunk<'_>,
    random: &mut WorldgenRandom,
    around: &Surroundings<'_>,
) {
    let (x0, z0) = (chunk.chunk_x * 16, chunk.chunk_z * 16);
    for (index, piece) in layout.pieces.iter().enumerate() {
        let b = piece.bounds;
        if b[3] < x0 || b[0] > x0 + 15 || b[5] < z0 || b[2] > z0 + 15 {
            continue;
        }
        let oriented = matches!(piece.kind, Kind::Corridor | Kind::Stairs);
        let (rotation, mirror) = if oriented {
            rotation_and_mirror(piece.direction)
        } else {
            (Rotation::None, Mirror::None)
        };
        let placed_spider = piece.spider
            && layout
                .spiders
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(&index);
        let mut placer = Placer {
            chunk,
            random,
            piece: *piece,
            names: names(layout.mesa),
            around,
            oriented,
            rotation,
            mirror,
            has_placed_spider: placed_spider,
        };
        match piece.kind {
            Kind::Room => placer.room(&layout.entrances),
            Kind::Corridor => placer.corridor(),
            Kind::Crossing => placer.crossing(),
            Kind::Stairs => placer.stairs(),
        }
        if placer.has_placed_spider && !placed_spider {
            layout
                .spiders
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn piece(kind: Kind, bounds: [i32; 6], direction: u8) -> Piece {
        Piece {
            kind,
            bounds,
            direction,
            depth: 1,
            rails: false,
            spider: false,
        }
    }

    /// A chunk of `filler` with air under the corridor columns, which is where vanilla lays the
    /// plank floor.
    fn build(layout: &Layout, filler: u16) -> Vec<u16> {
        let mut blocks = vec![filler; 256 * 128];
        if filler == st("minecraft:stone") {
            for z in 2..=11 {
                for x in 4..=6 {
                    blocks[39 * 256 + z * 16 + x] = st("minecraft:air");
                }
            }
        }
        let mut chunk = Chunk {
            blocks: &mut blocks,
            min_y: 0,
            chunk_x: 0,
            chunk_z: 0,
            max_written_y: -1,
            entities: Vec::new(),
        };
        let mut random = feature_random(777, 0, 0, INDEX_NORMAL);
        let floors = [100; 256];
        let around = Surroundings {
            floors: &floors,
            blocking_biome: &|_, _, _| false,
        };
        place_chunk(layout, &mut chunk, &mut random, &around);
        blocks
    }

    #[test]
    fn a_corridor_is_a_cave_air_tunnel_on_a_plank_floor() {
        let layout = Layout {
            pieces: vec![piece(Kind::Corridor, [4, 40, 2, 6, 42, 11], SOUTH)],
            entrances: Vec::new(),
            mesa: false,
            spiders: Mutex::new(HashSet::new()),
        };
        let blocks = build(&layout, st("minecraft:stone"));
        let at = |x: usize, y: usize, z: usize| blocks[y * 256 + z * 16 + x];
        assert_eq!(at(5, 40, 5), st("minecraft:cave_air"));
        assert_eq!(at(5, 41, 5), st("minecraft:cave_air"));
        assert_eq!(at(5, 39, 5), st("minecraft:oak_planks"));
        assert_eq!(at(3, 40, 5), st("minecraft:stone"));
    }

    #[test]
    fn a_spider_corridor_places_one_spawner_across_repeated_chunk_passes() {
        // Vanilla keeps `hasPlacedSpider` on the structure start (`hps` in NBT), so the chunk that
        // places the spawner also consumes the spider draws; every later pass skips the whole
        // block. Resetting the flag per chunk added a spawner (and shifted the later pieces' random
        // stream, losing a corridor chest rail the stronghold then treated as air).
        let mut spider = piece(Kind::Corridor, [4, 40, 2, 6, 42, 11], SOUTH);
        spider.spider = true;
        let layout = Layout {
            pieces: vec![spider],
            entrances: Vec::new(),
            mesa: false,
            spiders: Mutex::new(HashSet::new()),
        };
        let mut blocks = vec![st("minecraft:stone"); 256 * 128];
        let mut chunk = Chunk {
            blocks: &mut blocks,
            min_y: 0,
            chunk_x: 0,
            chunk_z: 0,
            max_written_y: -1,
            entities: Vec::new(),
        };
        let mut random = feature_random(777, 0, 0, INDEX_NORMAL);
        let floors = [100; 256];
        let around = Surroundings {
            floors: &floors,
            blocking_biome: &|_, _, _| false,
        };
        place_chunk(&layout, &mut chunk, &mut random, &around);
        assert_eq!(chunk.entities.len(), 1, "the first pass places the spawner");
        place_chunk(&layout, &mut chunk, &mut random, &around);
        assert_eq!(
            chunk.entities.len(),
            1,
            "a later pass must not place a second spawner"
        );
    }

    #[test]
    fn a_support_fence_above_a_pillar_hangs_it_instead_of_standing_it_on_the_ground() {
        // Regression: `Block.canSupportCenter` accepts a fence's centre post, so a corridor
        // support fence directly above the floor plank stops the pillar search at the first step
        // (a chain-up with nothing to place). Requiring a full face made the search go on and put
        // a log column all the way down to the ground, which shifted every later random draw of
        // the stronghold built over it.
        let layout = Layout {
            pieces: vec![piece(Kind::Corridor, [4, 40, 2, 6, 42, 11], SOUTH)],
            entrances: Vec::new(),
            mesa: false,
            spiders: Mutex::new(HashSet::new()),
        };
        let mut blocks = vec![st("minecraft:stone"); 256 * 128];
        for y in 30..=39 {
            for z in 2..=11 {
                for x in 4..=6 {
                    blocks[y * 256 + z * 16 + x] = st("minecraft:air");
                }
            }
        }
        let mut chunk = Chunk {
            blocks: &mut blocks,
            min_y: 0,
            chunk_x: 0,
            chunk_z: 0,
            max_written_y: -1,
            entities: Vec::new(),
        };
        let mut random = feature_random(777, 0, 0, INDEX_NORMAL);
        let floors = [100; 256];
        let around = Surroundings {
            floors: &floors,
            blocking_biome: &|_, _, _| false,
        };
        place_chunk(&layout, &mut chunk, &mut random, &around);
        let at = |x: usize, y: usize, z: usize| blocks[y * 256 + z * 16 + x];
        // The floor plank of the pillar column has a support fence right above it.
        assert_eq!(at(4, 39, 4), st("minecraft:oak_planks"));
        assert_eq!(name_of(at(4, 40, 4)), "minecraft:oak_fence");
        for y in 30..39 {
            assert_ne!(at(4, y, 4), st("minecraft:oak_log"), "log at y={y}");
        }
        assert_ne!(at(4, 41, 4), st("minecraft:iron_chain"));
    }

    #[test]
    fn centre_support_accepts_fences_and_full_faces_only() {
        assert!(supports_center_below(st("minecraft:oak_fence")));
        assert!(supports_center_below(st("minecraft:stone")));
        assert!(supports_center_below(st("minecraft:oak_planks")));
        assert!(!supports_center_below(st("minecraft:cave_air")));
        assert!(!supports_center_below(st("minecraft:oak_fence_gate")));
    }

    #[test]
    fn a_room_is_carved_up_to_a_dome() {
        let layout = Layout {
            pieces: vec![piece(Kind::Room, [2, 50, 2, 11, 55, 11], NORTH)],
            entrances: Vec::new(),
            mesa: false,
            spiders: Mutex::new(HashSet::new()),
        };
        let blocks = build(&layout, st("minecraft:stone"));
        let at = |x: usize, y: usize, z: usize| blocks[y * 256 + z * 16 + x];
        assert_eq!(at(6, 51, 6), st("minecraft:cave_air"));
        assert_eq!(at(6, 54, 6), st("minecraft:cave_air"));
        assert_eq!(at(6, 50, 6), st("minecraft:stone"));
    }

    #[test]
    fn a_piece_in_water_is_not_built() {
        let layout = Layout {
            pieces: vec![piece(Kind::Corridor, [4, 40, 2, 6, 42, 11], SOUTH)],
            entrances: Vec::new(),
            mesa: false,
            spiders: Mutex::new(HashSet::new()),
        };
        let blocks = build(&layout, st("minecraft:water"));
        assert!(blocks.iter().all(|&s| s == st("minecraft:water")));
    }

    #[test]
    fn the_mesa_type_uses_dark_oak() {
        let layout = Layout {
            pieces: vec![piece(Kind::Corridor, [4, 40, 2, 6, 42, 11], SOUTH)],
            entrances: Vec::new(),
            mesa: true,
            spiders: Mutex::new(HashSet::new()),
        };
        let blocks = build(&layout, st("minecraft:stone"));
        assert_eq!(
            blocks[39 * 256 + 5 * 16 + 5],
            st("minecraft:dark_oak_planks")
        );
    }

    #[test]
    fn rotated_rails_follow_the_corridor_direction() {
        let rail = st("minecraft:rail[shape=north_south]");
        let east = transform_state(rail, Rotation::Clockwise90, Mirror::None);
        assert_eq!(east, st("minecraft:rail[shape=east_west]"));
    }

    #[test]
    fn the_orientation_helper_matches_vanilla() {
        assert!(matches!(
            rotation_and_mirror(EAST),
            (Rotation::Clockwise90, Mirror::None)
        ));
        assert!(matches!(
            rotation_and_mirror(WEST),
            (Rotation::Clockwise90, Mirror::LeftRight)
        ));
    }
}
