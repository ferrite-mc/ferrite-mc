//! The blocks of the stronghold, one function per `StrongholdPieces` piece type, written from the
//! behaviour of the 26.3 server (`postProcess` of each piece, `StructurePiece.generateBox`,
//! `placeBlock`, `createChest`); it contains no Mojang code or assets.
//!
//! Every call mirrors a vanilla call in the piece's local coordinates and is clipped to the chunk
//! being generated. The random source is the chunk's feature-seeded `WorldgenRandom`
//! (`setDecorationSeed` + `setFeatureSeed`), shared by all pieces of the stronghold in the
//! chunk, so the stone brick variants and the chest seeds match the server.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use ferrite_worldgen::random::XoroshiroRandom;

use super::decorate::DecoratedBlockEntity;
use super::fortress::Dir;
use super::stronghold::{Kind, Piece};
use crate::game::structure_template::{Mirror, Rotation, parse_state, transform_state};

/// `GenerationStep.Decoration.SURFACE_STRUCTURES`, the step of the `stronghold` structure.
const STEP: i64 = 4;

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

fn rotation_and_mirror(dir: Dir) -> (Rotation, Mirror) {
    match dir {
        Dir::South => (Rotation::None, Mirror::LeftRight),
        Dir::West => (Rotation::Clockwise90, Mirror::LeftRight),
        Dir::East => (Rotation::Clockwise90, Mirror::None),
        Dir::North => (Rotation::None, Mirror::None),
    }
}

/// `WorldgenRandom.setDecorationSeed` followed by `setFeatureSeed(.., index, STEP)`.
pub(super) fn feature_random(
    world_seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    index: i64,
) -> XoroshiroRandom {
    let mut random = XoroshiroRandom::from_seed(world_seed);
    let x_scale = random.next_u64() as i64 | 1;
    let z_scale = random.next_u64() as i64 | 1;
    let decoration = (i64::from(chunk_x) * 16)
        .wrapping_mul(x_scale)
        .wrapping_add((i64::from(chunk_z) * 16).wrapping_mul(z_scale))
        ^ world_seed as i64;
    XoroshiroRandom::from_seed(decoration.wrapping_add(index).wrapping_add(10_000 * STEP) as u64)
}

/// The chunk being written.
pub(super) struct Chunk<'a> {
    pub blocks: &'a mut [u16],
    pub min_y: i32,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub max_written_y: i32,
    pub entities: Vec<((u8, i32, u8), DecoratedBlockEntity)>,
}

struct Placer<'a, 'b> {
    chunk: &'a mut Chunk<'b>,
    random: &'a mut XoroshiroRandom,
    piece: Piece,
    rotation: Rotation,
    mirror: Mirror,
}

/// Whether `state` is a block `isSolidRender` is true for among what a stronghold stands in.
fn solid_render(state: u16) -> bool {
    let Some((name, _)) = ferrite_data::blocks::state(state) else {
        return false;
    };
    let name = name.trim_start_matches("minecraft:");
    name.ends_with("stone_bricks")
        || name.ends_with("planks")
        || matches!(
            name,
            "stone"
                | "cobblestone"
                | "mossy_cobblestone"
                | "bookshelf"
                | "dirt"
                | "grass_block"
                | "deepslate"
                | "tuff"
                | "granite"
                | "diorite"
                | "andesite"
                | "gravel"
                | "sand"
                | "netherrack"
                | "end_stone"
        )
}

impl Placer<'_, '_> {
    fn world(&self, x: i32, y: i32, z: i32) -> [i32; 3] {
        let b = self.piece.bounds;
        let (wx, wz) = match self.piece.dir {
            Dir::North => (b[0] + x, b[5] - z),
            Dir::South => (b[0] + x, b[2] + z),
            Dir::West => (b[3] - z, b[2] + x),
            Dir::East => (b[0] + z, b[2] + x),
        };
        [wx, y + b[1], wz]
    }

    fn index(&self, pos: [i32; 3]) -> Option<usize> {
        let lx = pos[0] - self.chunk.chunk_x * 16;
        let lz = pos[2] - self.chunk.chunk_z * 16;
        let height = (self.chunk.blocks.len() / 256) as i32;
        if !(0..16).contains(&lx)
            || !(0..16).contains(&lz)
            || pos[1] < self.chunk.min_y
            || pos[1] >= self.chunk.min_y + height
        {
            return None;
        }
        Some(((pos[1] - self.chunk.min_y) as usize) * 256 + lz as usize * 16 + lx as usize)
    }

    /// `StructurePiece.placeBlock`.
    fn put(&mut self, state: u16, x: i32, y: i32, z: i32) {
        let pos = self.world(x, y, z);
        if let Some(index) = self.index(pos) {
            self.chunk.blocks[index] = transform_state(state, self.rotation, self.mirror);
            self.chunk.max_written_y = self.chunk.max_written_y.max(pos[1]);
        }
    }

    /// `StructurePiece.getBlock(..).isAir()`: positions outside the chunk read as air.
    fn is_air(&self, x: i32, y: i32, z: i32) -> bool {
        match self.index(self.world(x, y, z)) {
            None => true,
            Some(index) => {
                let state = self.chunk.blocks[index];
                state == st("minecraft:air")
                    || state == st("minecraft:cave_air")
                    || state == st("minecraft:void_air")
            }
        }
    }

    /// `generateBox` with an edge and a fill block.
    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, b: [i32; 6], edge: u16, fill: u16, skip_air: bool) {
        for y in b[1]..=b[4] {
            for x in b[0]..=b[3] {
                for z in b[2]..=b[5] {
                    if skip_air && self.is_air(x, y, z) {
                        continue;
                    }
                    let on_edge =
                        y == b[1] || y == b[4] || x == b[0] || x == b[3] || z == b[2] || z == b[5];
                    self.put(if on_edge { edge } else { fill }, x, y, z);
                }
            }
        }
    }

    fn solid_fill(&mut self, b: [i32; 6], state: u16) {
        self.fill(b, state, state, false);
    }

    fn air(&mut self, b: [i32; 6]) {
        self.solid_fill(b, st("minecraft:cave_air"));
    }

    /// `generateBox(.., SMOOTH_STONE_SELECTOR)`.
    fn stone(&mut self, b: [i32; 6], skip_air: bool) {
        for y in b[1]..=b[4] {
            for x in b[0]..=b[3] {
                for z in b[2]..=b[5] {
                    if skip_air && self.is_air(x, y, z) {
                        continue;
                    }
                    let on_edge =
                        y == b[1] || y == b[4] || x == b[0] || x == b[3] || z == b[2] || z == b[5];
                    let state = if on_edge {
                        let selection = self.random.next_f32();
                        if selection < 0.2 {
                            st("minecraft:cracked_stone_bricks")
                        } else if selection < 0.5 {
                            st("minecraft:mossy_stone_bricks")
                        } else if selection < 0.55 {
                            st("minecraft:infested_stone_bricks")
                        } else {
                            st("minecraft:stone_bricks")
                        }
                    } else {
                        st("minecraft:cave_air")
                    };
                    self.put(state, x, y, z);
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

    /// `generateMaybeBox` without the skylight requirement.
    fn maybe_box(&mut self, probability: f32, b: [i32; 6], state: u16, skip_air: bool) {
        for y in b[1]..=b[4] {
            for x in b[0]..=b[3] {
                for z in b[2]..=b[5] {
                    if self.random.next_f32() > probability || skip_air && self.is_air(x, y, z) {
                        continue;
                    }
                    self.put(state, x, y, z);
                }
            }
        }
    }

    fn solid_neighbour(&self, pos: [i32; 3], facing: &str) -> bool {
        let step = match facing {
            "north" => [0, 0, -1],
            "east" => [1, 0, 0],
            "south" => [0, 0, 1],
            _ => [-1, 0, 0],
        };
        let at = [pos[0] + step[0], pos[1], pos[2] + step[2]];
        self.index(at)
            .is_some_and(|index| solid_render(self.chunk.blocks[index]))
    }

    /// `createChest` with `StructurePiece.reorient`.
    fn chest(&mut self, x: i32, y: i32, z: i32, table: &'static str) {
        let pos = self.world(x, y, z);
        let Some(index) = self.index(pos) else {
            return;
        };
        let chest_id = |state: u16| {
            ferrite_data::blocks::state(state).is_some_and(|(n, _)| n == "minecraft:chest")
        };
        if chest_id(self.chunk.blocks[index]) {
            return;
        }
        let opposite = |name: &'static str| match name {
            "north" => "south",
            "south" => "north",
            "east" => "west",
            _ => "east",
        };
        let clockwise = |name: &'static str| match name {
            "north" => "east",
            "east" => "south",
            "south" => "west",
            _ => "north",
        };
        let mut solid: Option<&'static str> = None;
        let mut next_to_chest = false;
        for name in ["north", "east", "south", "west"] {
            let step = match name {
                "north" => [0, -1],
                "east" => [1, 0],
                "south" => [0, 1],
                _ => [-1, 0],
            };
            if let Some(i) = self.index([pos[0] + step[0], pos[1], pos[2] + step[1]])
                && chest_id(self.chunk.blocks[i])
            {
                next_to_chest = true;
                break;
            }
            if self.solid_neighbour(pos, name) {
                if solid.is_some() {
                    solid = None;
                    break;
                }
                solid = Some(name);
            }
        }
        let facing = if next_to_chest {
            "north"
        } else if let Some(side) = solid {
            opposite(side)
        } else {
            let mut lock = "north";
            if self.solid_neighbour(pos, lock) {
                lock = opposite(lock);
            }
            if self.solid_neighbour(pos, lock) {
                lock = clockwise(lock);
            }
            if self.solid_neighbour(pos, lock) {
                lock = opposite(lock);
            }
            lock
        };
        let state = match facing {
            "east" => st("minecraft:chest[facing=east]"),
            "south" => st("minecraft:chest[facing=south]"),
            "west" => st("minecraft:chest[facing=west]"),
            _ => st("minecraft:chest[facing=north]"),
        };
        self.chunk.blocks[index] = state;
        self.chunk.max_written_y = self.chunk.max_written_y.max(pos[1]);
        let seed = self.random.next_u64() as i64;
        let lx = (pos[0] - self.chunk.chunk_x * 16) as u8;
        let lz = (pos[2] - self.chunk.chunk_z * 16) as u8;
        self.chunk.entities.push((
            (lx, pos[1], lz),
            DecoratedBlockEntity::LootChest {
                loot_table: table,
                seed,
            },
        ));
    }

    fn inside(&self, x: i32, y: i32, z: i32) -> bool {
        self.index(self.world(x, y, z)).is_some()
    }

    /// `generateSmallDoor`.
    fn small_door(&mut self, door: u8, x: i32, y: i32, z: i32) {
        let bricks = st("minecraft:stone_bricks");
        match door {
            0 => self.air([x, y, z, x + 2, y + 2, z]),
            1 | 3 => {
                for (dx, dy) in [(0, 0), (0, 1), (0, 2), (1, 2), (2, 2), (2, 1), (2, 0)] {
                    self.put(bricks, x + dx, y + dy, z);
                }
                if door == 1 {
                    self.put(st("minecraft:oak_door"), x + 1, y, z);
                    self.put(st("minecraft:oak_door[half=upper]"), x + 1, y + 1, z);
                } else {
                    self.put(st("minecraft:iron_door"), x + 1, y, z);
                    self.put(st("minecraft:iron_door[half=upper]"), x + 1, y + 1, z);
                    self.put(
                        st("minecraft:stone_button[facing=north]"),
                        x + 2,
                        y + 1,
                        z + 1,
                    );
                    self.put(
                        st("minecraft:stone_button[facing=south]"),
                        x + 2,
                        y + 1,
                        z - 1,
                    );
                }
            }
            _ => {
                let cave = st("minecraft:cave_air");
                self.put(cave, x + 1, y, z);
                self.put(cave, x + 1, y + 1, z);
                let west = st("minecraft:iron_bars[west=true]");
                let east = st("minecraft:iron_bars[east=true]");
                let both = st("minecraft:iron_bars[east=true,west=true]");
                self.put(west, x, y, z);
                self.put(west, x, y + 1, z);
                self.put(both, x, y + 2, z);
                self.put(both, x + 1, y + 2, z);
                self.put(both, x + 2, y + 2, z);
                self.put(east, x + 2, y + 1, z);
                self.put(east, x + 2, y, z);
            }
        }
    }

    fn straight(&mut self) {
        self.stone([0, 0, 0, 4, 4, 6], true);
        self.small_door(self.piece.door, 1, 1, 0);
        self.small_door(0, 1, 1, 6);
        let east = st("minecraft:wall_torch[facing=east]");
        let west = st("minecraft:wall_torch[facing=west]");
        self.maybe(0.1, east, 1, 2, 1);
        self.maybe(0.1, west, 3, 2, 1);
        self.maybe(0.1, east, 1, 2, 5);
        self.maybe(0.1, west, 3, 2, 5);
        if self.piece.flags[0] {
            self.air([0, 1, 2, 0, 3, 4]);
        }
        if self.piece.flags[1] {
            self.air([4, 1, 2, 4, 3, 4]);
        }
    }

    fn prison_hall(&mut self) {
        self.stone([0, 0, 0, 8, 4, 10], true);
        self.small_door(self.piece.door, 1, 1, 0);
        self.air([1, 1, 10, 3, 3, 10]);
        for z in [1, 3, 7, 9] {
            self.stone([4, 1, z, 4, 3, z], false);
        }
        let ns = st("minecraft:iron_bars[north=true,south=true]");
        let nse = st("minecraft:iron_bars[north=true,south=true,east=true]");
        let we = st("minecraft:iron_bars[west=true,east=true]");
        for y in 1..=3 {
            self.put(ns, 4, y, 4);
            self.put(nse, 4, y, 5);
            self.put(ns, 4, y, 6);
            self.put(we, 5, y, 5);
            self.put(we, 6, y, 5);
            self.put(we, 7, y, 5);
        }
        self.put(ns, 4, 3, 2);
        self.put(ns, 4, 3, 8);
        let bottom = st("minecraft:iron_door[facing=west]");
        let top = st("minecraft:iron_door[facing=west,half=upper]");
        self.put(bottom, 4, 1, 2);
        self.put(top, 4, 2, 2);
        self.put(bottom, 4, 1, 8);
        self.put(top, 4, 2, 8);
    }

    fn turn(&mut self, left: bool) {
        self.stone([0, 0, 0, 4, 4, 4], true);
        self.small_door(self.piece.door, 1, 1, 0);
        let north_or_east = matches!(self.piece.dir, Dir::North | Dir::East);
        // `LeftTurn` opens the west wall for north/east, `RightTurn` the east wall.
        if left == north_or_east {
            self.air([0, 1, 1, 0, 3, 3]);
        } else {
            self.air([4, 1, 1, 4, 3, 3]);
        }
    }

    fn room_crossing(&mut self) {
        self.stone([0, 0, 0, 10, 6, 10], true);
        self.small_door(self.piece.door, 4, 1, 0);
        self.air([4, 1, 10, 6, 3, 10]);
        self.air([0, 1, 4, 0, 3, 6]);
        self.air([10, 1, 4, 10, 3, 6]);
        let bricks = st("minecraft:stone_bricks");
        match self.piece.room {
            0 => {
                for y in 1..=3 {
                    self.put(bricks, 5, y, 5);
                }
                self.put(st("minecraft:wall_torch[facing=west]"), 4, 3, 5);
                self.put(st("minecraft:wall_torch[facing=east]"), 6, 3, 5);
                self.put(st("minecraft:wall_torch[facing=south]"), 5, 3, 4);
                self.put(st("minecraft:wall_torch[facing=north]"), 5, 3, 6);
                let slab = st("minecraft:smooth_stone_slab");
                for (x, z) in [
                    (4, 4),
                    (4, 5),
                    (4, 6),
                    (6, 4),
                    (6, 5),
                    (6, 6),
                    (5, 4),
                    (5, 6),
                ] {
                    self.put(slab, x, 1, z);
                }
            }
            1 => {
                for i in 0..5 {
                    self.put(bricks, 3, 1, 3 + i);
                    self.put(bricks, 7, 1, 3 + i);
                    self.put(bricks, 3 + i, 1, 3);
                    self.put(bricks, 3 + i, 1, 7);
                }
                for y in 1..=3 {
                    self.put(bricks, 5, y, 5);
                }
                self.put(st("minecraft:water"), 5, 4, 5);
            }
            2 => {
                let cobble = st("minecraft:cobblestone");
                for z in 1..=9 {
                    self.put(cobble, 1, 3, z);
                    self.put(cobble, 9, 3, z);
                }
                for x in 1..=9 {
                    self.put(cobble, x, 3, 1);
                    self.put(cobble, x, 3, 9);
                }
                for (x, y, z) in [
                    (5, 1, 4),
                    (5, 1, 6),
                    (5, 3, 4),
                    (5, 3, 6),
                    (4, 1, 5),
                    (6, 1, 5),
                    (4, 3, 5),
                    (6, 3, 5),
                ] {
                    self.put(cobble, x, y, z);
                }
                for y in 1..=3 {
                    for (x, z) in [(4, 4), (6, 4), (4, 6), (6, 6)] {
                        self.put(cobble, x, y, z);
                    }
                }
                self.put(st("minecraft:wall_torch"), 5, 3, 5);
                let planks = st("minecraft:oak_planks");
                for z in 2..=8 {
                    self.put(planks, 2, 3, z);
                    self.put(planks, 3, 3, z);
                    if z <= 3 || z >= 7 {
                        self.put(planks, 4, 3, z);
                        self.put(planks, 5, 3, z);
                        self.put(planks, 6, 3, z);
                    }
                    self.put(planks, 7, 3, z);
                    self.put(planks, 8, 3, z);
                }
                let ladder = st("minecraft:ladder[facing=west]");
                for y in 1..=3 {
                    self.put(ladder, 9, y, 3);
                }
                self.chest(3, 4, 8, "minecraft:chests/stronghold_crossing");
            }
            _ => {}
        }
    }

    fn straight_stairs_down(&mut self) {
        self.stone([0, 0, 0, 4, 10, 7], true);
        self.small_door(self.piece.door, 1, 7, 0);
        self.small_door(0, 1, 1, 7);
        let stairs = st("minecraft:cobblestone_stairs[facing=south]");
        let bricks = st("minecraft:stone_bricks");
        for i in 0..6 {
            for x in 1..=3 {
                self.put(stairs, x, 6 - i, 1 + i);
            }
            if i >= 5 {
                continue;
            }
            for x in 1..=3 {
                self.put(bricks, x, 5 - i, 1 + i);
            }
        }
    }

    fn stairs_down(&mut self) {
        self.stone([0, 0, 0, 4, 10, 4], true);
        self.small_door(if self.piece.start { 0 } else { self.piece.door }, 1, 7, 0);
        self.small_door(0, 1, 1, 4);
        let bricks = st("minecraft:stone_bricks");
        let slab = st("minecraft:smooth_stone_slab");
        for (x, y, z) in [
            (2, 6, 1),
            (1, 5, 1),
            (1, 5, 2),
            (1, 4, 3),
            (2, 4, 3),
            (3, 3, 3),
            (3, 3, 2),
            (3, 2, 1),
            (2, 2, 1),
            (1, 1, 1),
            (1, 1, 2),
        ] {
            self.put(bricks, x, y, z);
        }
        for (x, y, z) in [
            (1, 6, 1),
            (1, 5, 3),
            (3, 4, 3),
            (3, 3, 1),
            (1, 2, 1),
            (1, 1, 3),
        ] {
            self.put(slab, x, y, z);
        }
    }

    fn five_crossing(&mut self) {
        let [left_low, left_high, right_low, right_high] = self.piece.flags;
        self.stone([0, 0, 0, 9, 8, 10], true);
        self.small_door(self.piece.door, 4, 3, 0);
        if left_low {
            self.air([0, 3, 1, 0, 5, 3]);
        }
        if right_low {
            self.air([9, 3, 1, 9, 5, 3]);
        }
        if left_high {
            self.air([0, 5, 7, 0, 7, 9]);
        }
        if right_high {
            self.air([9, 5, 7, 9, 7, 9]);
        }
        self.air([5, 1, 10, 7, 3, 10]);
        self.stone([1, 2, 1, 8, 2, 6], false);
        self.stone([4, 1, 5, 4, 4, 9], false);
        self.stone([8, 1, 5, 8, 4, 9], false);
        self.stone([1, 4, 7, 3, 4, 9], false);
        self.stone([1, 3, 5, 3, 3, 6], false);
        let slab = st("minecraft:smooth_stone_slab");
        self.solid_fill([1, 3, 4, 3, 3, 4], slab);
        self.solid_fill([1, 4, 6, 3, 4, 6], slab);
        self.stone([5, 1, 7, 7, 1, 8], false);
        self.solid_fill([5, 1, 9, 7, 1, 9], slab);
        self.solid_fill([5, 2, 7, 7, 2, 7], slab);
        self.solid_fill([4, 5, 7, 4, 5, 9], slab);
        self.solid_fill([8, 5, 7, 8, 5, 9], slab);
        self.solid_fill(
            [5, 5, 7, 7, 5, 9],
            st("minecraft:smooth_stone_slab[type=double]"),
        );
        self.put(st("minecraft:wall_torch[facing=south]"), 6, 5, 6);
    }

    fn chest_corridor(&mut self) {
        self.stone([0, 0, 0, 4, 4, 6], true);
        self.small_door(self.piece.door, 1, 1, 0);
        self.small_door(0, 1, 1, 6);
        self.solid_fill([3, 1, 2, 3, 1, 4], st("minecraft:stone_bricks"));
        let slab = st("minecraft:stone_brick_slab");
        for (x, y, z) in [(3, 1, 1), (3, 1, 5), (3, 2, 2), (3, 2, 4)] {
            self.put(slab, x, y, z);
        }
        for z in 2..=4 {
            self.put(slab, 2, 1, z);
        }
        if self.inside(3, 2, 3) {
            self.chest(3, 2, 3, "minecraft:chests/stronghold_corridor");
        }
    }

    fn library(&mut self) {
        let tall = self.piece.bounds[4] - self.piece.bounds[1] + 1 > 6;
        let height = if tall { 11 } else { 6 };
        self.stone([0, 0, 0, 13, height - 1, 14], true);
        self.small_door(self.piece.door, 4, 1, 0);
        self.maybe_box(0.07, [2, 1, 1, 11, 4, 13], st("minecraft:cobweb"), false);
        let planks = st("minecraft:oak_planks");
        let shelf = st("minecraft:bookshelf");
        for d in 1..=13 {
            if (d - 1) % 4 == 0 {
                self.solid_fill([1, 1, d, 1, 4, d], planks);
                self.solid_fill([12, 1, d, 12, 4, d], planks);
                self.put(st("minecraft:wall_torch[facing=east]"), 2, 3, d);
                self.put(st("minecraft:wall_torch[facing=west]"), 11, 3, d);
                if tall {
                    self.solid_fill([1, 6, d, 1, 9, d], planks);
                    self.solid_fill([12, 6, d, 12, 9, d], planks);
                }
            } else {
                self.solid_fill([1, 1, d, 1, 4, d], shelf);
                self.solid_fill([12, 1, d, 12, 4, d], shelf);
                if tall {
                    self.solid_fill([1, 6, d, 1, 9, d], shelf);
                    self.solid_fill([12, 6, d, 12, 9, d], shelf);
                }
            }
        }
        let mut d = 3;
        while d < 12 {
            self.solid_fill([3, 1, d, 4, 3, d], shelf);
            self.solid_fill([6, 1, d, 7, 3, d], shelf);
            self.solid_fill([9, 1, d, 10, 3, d], shelf);
            d += 2;
        }
        if tall {
            self.solid_fill([1, 5, 1, 3, 5, 13], planks);
            self.solid_fill([10, 5, 1, 12, 5, 13], planks);
            self.solid_fill([4, 5, 1, 9, 5, 2], planks);
            self.solid_fill([4, 5, 12, 9, 5, 13], planks);
            self.put(planks, 9, 5, 11);
            self.put(planks, 8, 5, 11);
            self.put(planks, 9, 5, 10);
            let we = st("minecraft:oak_fence[west=true,east=true]");
            let ns = st("minecraft:oak_fence[north=true,south=true]");
            self.solid_fill([3, 6, 3, 3, 6, 11], ns);
            self.solid_fill([10, 6, 3, 10, 6, 9], ns);
            self.solid_fill([4, 6, 2, 9, 6, 2], we);
            self.solid_fill([4, 6, 12, 7, 6, 12], we);
            self.put(st("minecraft:oak_fence[north=true,east=true]"), 3, 6, 2);
            self.put(st("minecraft:oak_fence[south=true,east=true]"), 3, 6, 12);
            self.put(st("minecraft:oak_fence[north=true,west=true]"), 10, 6, 2);
            for i in 0..=2 {
                self.put(
                    st("minecraft:oak_fence[south=true,west=true]"),
                    8 + i,
                    6,
                    12 - i,
                );
                if i != 2 {
                    self.put(
                        st("minecraft:oak_fence[north=true,east=true]"),
                        8 + i,
                        6,
                        11 - i,
                    );
                }
            }
            let ladder = st("minecraft:ladder[facing=south]");
            for y in 1..=7 {
                self.put(ladder, 10, y, 13);
            }
            let e = st("minecraft:oak_fence[east=true]");
            let w = st("minecraft:oak_fence[west=true]");
            self.put(e, 6, 9, 7);
            self.put(w, 7, 9, 7);
            self.put(e, 6, 8, 7);
            self.put(w, 7, 8, 7);
            let nswe = st("minecraft:oak_fence[north=true,south=true,west=true,east=true]");
            self.put(nswe, 6, 7, 7);
            self.put(nswe, 7, 7, 7);
            self.put(e, 5, 7, 7);
            self.put(w, 8, 7, 7);
            self.put(st("minecraft:oak_fence[east=true,north=true]"), 6, 7, 6);
            self.put(st("minecraft:oak_fence[east=true,south=true]"), 6, 7, 8);
            self.put(st("minecraft:oak_fence[west=true,north=true]"), 7, 7, 6);
            self.put(st("minecraft:oak_fence[west=true,south=true]"), 7, 7, 8);
            let torch = st("minecraft:torch");
            for (x, z) in [(5, 7), (8, 7), (6, 6), (6, 8), (7, 6), (7, 8)] {
                self.put(torch, x, 8, z);
            }
        }
        self.chest(3, 3, 5, "minecraft:chests/stronghold_library");
        if tall {
            self.put(st("minecraft:cave_air"), 12, 9, 1);
            self.chest(12, 8, 1, "minecraft:chests/stronghold_library");
        }
    }

    fn portal_room(&mut self) {
        self.stone([0, 0, 0, 10, 7, 15], false);
        self.small_door(2, 4, 1, 0);
        for b in [
            [1, 6, 1, 1, 6, 14],
            [9, 6, 1, 9, 6, 14],
            [2, 6, 1, 8, 6, 2],
            [2, 6, 14, 8, 6, 14],
            [1, 1, 1, 2, 1, 4],
            [8, 1, 1, 9, 1, 4],
        ] {
            self.stone(b, false);
        }
        let lava = st("minecraft:lava");
        self.solid_fill([1, 1, 1, 1, 1, 3], lava);
        self.solid_fill([9, 1, 1, 9, 1, 3], lava);
        self.stone([3, 1, 8, 7, 1, 12], false);
        self.solid_fill([4, 1, 9, 6, 1, 11], lava);
        let ns = st("minecraft:iron_bars[north=true,south=true]");
        let we = st("minecraft:iron_bars[west=true,east=true]");
        let mut z = 3;
        while z < 14 {
            self.solid_fill([0, 3, z, 0, 4, z], ns);
            self.solid_fill([10, 3, z, 10, 4, z], ns);
            z += 2;
        }
        let mut x = 2;
        while x < 9 {
            self.solid_fill([x, 3, 15, x, 4, 15], we);
            x += 2;
        }
        let stairs = st("minecraft:stone_brick_stairs[facing=north]");
        self.stone([4, 1, 5, 6, 1, 7], false);
        self.stone([4, 2, 6, 6, 2, 7], false);
        self.stone([4, 3, 7, 6, 3, 7], false);
        for x in 4..=6 {
            self.put(stairs, x, 1, 4);
            self.put(stairs, x, 2, 5);
            self.put(stairs, x, 3, 6);
        }
        let mut eyes = [false; 12];
        let mut all_eyes = true;
        for eye in &mut eyes {
            *eye = self.random.next_f32() > 0.9;
            all_eyes &= *eye;
        }
        let frame = |facing: &str, eye: bool| -> u16 {
            match (facing, eye) {
                ("north", false) => st("minecraft:end_portal_frame[facing=north,eye=false]"),
                ("north", true) => st("minecraft:end_portal_frame[facing=north,eye=true]"),
                ("south", false) => st("minecraft:end_portal_frame[facing=south,eye=false]"),
                ("south", true) => st("minecraft:end_portal_frame[facing=south,eye=true]"),
                ("east", false) => st("minecraft:end_portal_frame[facing=east,eye=false]"),
                ("east", true) => st("minecraft:end_portal_frame[facing=east,eye=true]"),
                (_, false) => st("minecraft:end_portal_frame[facing=west,eye=false]"),
                (_, true) => st("minecraft:end_portal_frame[facing=west,eye=true]"),
            }
        };
        let slots: [(&str, i32, i32); 12] = [
            ("north", 4, 8),
            ("north", 5, 8),
            ("north", 6, 8),
            ("south", 4, 12),
            ("south", 5, 12),
            ("south", 6, 12),
            ("east", 3, 9),
            ("east", 3, 10),
            ("east", 3, 11),
            ("west", 7, 9),
            ("west", 7, 10),
            ("west", 7, 11),
        ];
        for (i, (facing, x, z)) in slots.into_iter().enumerate() {
            self.put(frame(facing, eyes[i]), x, 3, z);
        }
        if all_eyes {
            let portal = st("minecraft:end_portal");
            for z in 9..=11 {
                for x in 4..=6 {
                    self.put(portal, x, 3, z);
                }
            }
        }
        if self.inside(5, 3, 6) {
            let pos = self.world(5, 3, 6);
            if let Some(index) = self.index(pos) {
                self.chunk.blocks[index] = st("minecraft:spawner");
                self.chunk.max_written_y = self.chunk.max_written_y.max(pos[1]);
                let lx = (pos[0] - self.chunk.chunk_x * 16) as u8;
                let lz = (pos[2] - self.chunk.chunk_z * 16) as u8;
                self.chunk.entities.push((
                    (lx, pos[1], lz),
                    DecoratedBlockEntity::MobSpawner {
                        entity_id: "minecraft:silverfish",
                    },
                ));
            }
        }
    }

    fn filler(&mut self) {
        let [_, _, _, _, _, _] = self.piece.bounds;
        let steps = match self.piece.dir {
            Dir::North | Dir::South => self.piece.bounds[5] - self.piece.bounds[2] + 1,
            _ => self.piece.bounds[3] - self.piece.bounds[0] + 1,
        };
        let bricks = st("minecraft:stone_bricks");
        let cave = st("minecraft:cave_air");
        for i in 0..steps {
            for x in 0..=4 {
                self.put(bricks, x, 0, i);
                self.put(bricks, x, 4, i);
            }
            for y in 1..=3 {
                self.put(bricks, 0, y, i);
                self.put(cave, 1, y, i);
                self.put(cave, 2, y, i);
                self.put(cave, 3, y, i);
                self.put(bricks, 4, y, i);
            }
        }
    }
}

/// Places every piece of a stronghold that touches the chunk, sharing `random`.
pub(super) fn place_chunk(pieces: &[Piece], chunk: &mut Chunk<'_>, random: &mut XoroshiroRandom) {
    let (x0, z0) = (chunk.chunk_x * 16, chunk.chunk_z * 16);
    for piece in pieces {
        let b = piece.bounds;
        if b[3] < x0 || b[0] > x0 + 15 || b[5] < z0 || b[2] > z0 + 15 {
            continue;
        }
        let (rotation, mirror) = rotation_and_mirror(piece.dir);
        let mut placer = Placer {
            chunk,
            random,
            piece: *piece,
            rotation,
            mirror,
        };
        match piece.kind {
            Kind::Straight => placer.straight(),
            Kind::PrisonHall => placer.prison_hall(),
            Kind::LeftTurn => placer.turn(true),
            Kind::RightTurn => placer.turn(false),
            Kind::RoomCrossing => placer.room_crossing(),
            Kind::StraightStairsDown => placer.straight_stairs_down(),
            Kind::StairsDown => placer.stairs_down(),
            Kind::FiveCrossing => placer.five_crossing(),
            Kind::ChestCorridor => placer.chest_corridor(),
            Kind::Library => placer.library(),
            Kind::PortalRoom => placer.portal_room(),
            Kind::Filler => placer.filler(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::fortress::Dir;
    use super::*;

    fn piece(kind: Kind, bounds: [i32; 6]) -> Piece {
        Piece {
            kind,
            dir: Dir::North,
            depth: 1,
            bounds,
            flags: [false; 4],
            door: 0,
            room: 0,
            start: false,
        }
    }

    type Built = (Vec<u16>, Vec<((u8, i32, u8), DecoratedBlockEntity)>);

    fn build(piece: Piece) -> Built {
        let mut blocks = vec![st("minecraft:stone"); 256 * 128];
        let mut chunk = Chunk {
            blocks: &mut blocks,
            min_y: 0,
            chunk_x: 0,
            chunk_z: 0,
            max_written_y: -1,
            entities: Vec::new(),
        };
        let mut random = feature_random(777, 0, 0, 37);
        place_chunk(&[piece], &mut chunk, &mut random);
        let entities = chunk.entities;
        (blocks, entities)
    }

    #[test]
    fn a_corridor_is_a_brick_shell_around_a_walkable_tunnel() {
        let (blocks, _) = build(piece(Kind::Straight, [2, 20, 2, 6, 24, 8]));
        let at = |x: usize, y: usize, z: usize| blocks[y * 256 + z * 16 + x];
        // The tunnel (local x 1..=3, y 1..=3) is open, the floor is brick.
        assert_eq!(at(4, 22, 5), st("minecraft:cave_air"));
        assert_ne!(at(4, 20, 5), st("minecraft:stone"));
        assert_ne!(at(4, 20, 5), st("minecraft:cave_air"));
    }

    #[test]
    fn the_portal_room_holds_twelve_frames_and_a_silverfish_spawner() {
        let (blocks, entities) = build(piece(Kind::PortalRoom, [0, 10, 0, 10, 17, 15]));
        let frames = blocks
            .iter()
            .filter(|&&s| {
                ferrite_data::blocks::state(s)
                    .is_some_and(|(n, _)| n == "minecraft:end_portal_frame")
            })
            .count();
        assert_eq!(frames, 12);
        assert!(entities.iter().any(|(_, e)| matches!(
            e,
            DecoratedBlockEntity::MobSpawner { entity_id } if *entity_id == "minecraft:silverfish"
        )));
    }

    #[test]
    fn the_feature_random_is_deterministic_per_chunk() {
        let a = feature_random(777, 3, -4, 37).next_u64();
        assert_eq!(a, feature_random(777, 3, -4, 37).next_u64());
        assert_ne!(a, feature_random(777, 3, -4, 38).next_u64());
        assert_ne!(a, feature_random(777, 4, -4, 37).next_u64());
    }
}
