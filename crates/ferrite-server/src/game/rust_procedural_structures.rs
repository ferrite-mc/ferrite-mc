//! Procedural block placement for the 5 non-jigsaw, non-template overworld structures:
//! `buried_treasure`, `swamp_hut`, `desert_pyramid`, `jungle_pyramid`, and `monument`.
//!
//! Written from the behaviour of vanilla 26.3 (`BuriedTreasurePieces`, `SwampHutPiece`,
//! `DesertPyramidPiece`, `JungleTemplePiece`, `OceanMonumentPieces`), clipped to the chunk
//! currently being generated.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use ferrite_nbt::{Compound, List, Tag};

use super::decorate::DecoratedBlockEntity;
use super::fortress::{Dir, Legacy};
use super::ore_features::WorldgenRandom;
use super::stronghold_blocks::Chunk;
use crate::game::structure_template::{Mirror, Rotation, parse_state, transform_state};

/// Whether `short` (structure id without `minecraft:`) is handled by this module.
pub(super) fn has_procedural_structure(short: &str) -> bool {
    matches!(
        short,
        "buried_treasure" | "swamp_hut" | "desert_pyramid" | "jungle_pyramid" | "monument"
    )
}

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

/// `Direction.Plane.HORIZONTAL.getRandomDirection(random)` order: north, east, south, west.
fn horizontal_dir(idx: i32) -> Dir {
    match idx.rem_euclid(4) {
        0 => Dir::North,
        1 => Dir::East,
        2 => Dir::South,
        _ => Dir::West,
    }
}

/// `StructurePiece.makeBoundingBox(x, y, z, dir, width, height, depth)`.
fn make_bounds(x: i32, y: i32, z: i32, dir: Dir, width: i32, height: i32, depth: i32) -> [i32; 6] {
    let (sx, sz) = match dir {
        Dir::North | Dir::South => (width, depth),
        Dir::East | Dir::West => (depth, width),
    };
    [x, y, z, x + sx - 1, y + height - 1, z + sz - 1]
}

struct PiecePlacer<'a, 'b> {
    chunk: &'a mut Chunk<'b>,
    random: &'a mut WorldgenRandom,
    bounds: [i32; 6],
    dir: Dir,
    rotation: Rotation,
    mirror: Mirror,
}

impl<'a, 'b> PiecePlacer<'a, 'b> {
    fn new(
        chunk: &'a mut Chunk<'b>,
        random: &'a mut WorldgenRandom,
        bounds: [i32; 6],
        dir: Dir,
    ) -> Self {
        let (rotation, mirror) = rotation_and_mirror(dir);
        Self {
            chunk,
            random,
            bounds,
            dir,
            rotation,
            mirror,
        }
    }

    fn world(&self, x: i32, y: i32, z: i32) -> [i32; 3] {
        let b = self.bounds;
        let (wx, wz) = match self.dir {
            Dir::North => (b[0] + x, b[5] - z),
            Dir::South => (b[0] + x, b[2] + z),
            Dir::West => (b[3] - z, b[2] + x),
            Dir::East => (b[0] + z, b[2] + x),
        };
        [wx, y + b[1], wz]
    }

    fn spawn_mob_if_in_chunk(
        &self,
        out: &mut Vec<Compound>,
        id: &'static str,
        x: i32,
        y: i32,
        z: i32,
        extra: &[(&'static str, Tag)],
    ) {
        let pos = self.world(x, y, z);
        if pos[0].div_euclid(16) != self.chunk.chunk_x
            || pos[2].div_euclid(16) != self.chunk.chunk_z
        {
            return;
        }
        let mut c = Compound::new();
        c.insert("id".into(), Tag::String(id.to_owned()));
        c.insert(
            "Pos".into(),
            Tag::List(List::Double(vec![
                f64::from(pos[0]) + 0.5,
                f64::from(pos[1]),
                f64::from(pos[2]) + 0.5,
            ])),
        );
        c.insert("PersistenceRequired".into(), Tag::Byte(1));
        for (k, v) in extra {
            c.insert((*k).to_owned(), v.clone());
        }
        out.push(c);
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
        Some(((pos[1] - self.chunk.min_y) * 256 + lz * 16 + lx) as usize)
    }

    fn place(&mut self, state: u16, x: i32, y: i32, z: i32) {
        let pos = self.world(x, y, z);
        if let Some(i) = self.index(pos) {
            self.chunk.blocks[i] = transform_state(state, self.rotation, self.mirror);
            self.chunk.max_written_y = self.chunk.max_written_y.max(pos[1]);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_box(
        &mut self,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        edge: u16,
        inside: u16,
    ) {
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let on_edge = x == x0 || x == x1 || y == y0 || y == y1 || z == z0 || z == z1;
                    self.place(if on_edge { edge } else { inside }, x, y, z);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_box_fn<F: FnMut(&mut WorldgenRandom, bool) -> u16>(
        &mut self,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        mut pick: F,
    ) {
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let on_edge = x == x0 || x == x1 || y == y0 || y == y1 || z == z0 || z == z1;
                    let state = pick(self.random, on_edge);
                    self.place(state, x, y, z);
                }
            }
        }
    }

    fn fill_column_down(&mut self, state: u16, x: i32, y: i32, z: i32) {
        let air = st("minecraft:air");
        let water = st("minecraft:water");
        let lava = st("minecraft:lava");
        let pos = self.world(x, y, z);
        let lx = pos[0] - self.chunk.chunk_x * 16;
        let lz = pos[2] - self.chunk.chunk_z * 16;
        if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
            return;
        }
        let placed = transform_state(state, self.rotation, self.mirror);
        let mut wy = pos[1];
        while wy > self.chunk.min_y + 1 {
            if let Some(i) = self.index([pos[0], wy, pos[2]]) {
                let cur = self.chunk.blocks[i];
                if cur != air && cur != water && cur != lava {
                    break;
                }
                self.chunk.blocks[i] = placed;
                self.chunk.max_written_y = self.chunk.max_written_y.max(wy);
            }
            wy -= 1;
        }
    }

    fn create_chest(&mut self, x: i32, y: i32, z: i32, facing: &'static str, loot: &'static str) {
        let pos = self.world(x, y, z);
        let Some(i) = self.index(pos) else {
            return;
        };
        let chest_state = match facing {
            "north" => st("minecraft:chest[facing=north,type=single,waterlogged=false]"),
            "south" => st("minecraft:chest[facing=south,type=single,waterlogged=false]"),
            "east" => st("minecraft:chest[facing=east,type=single,waterlogged=false]"),
            _ => st("minecraft:chest[facing=west,type=single,waterlogged=false]"),
        };
        self.chunk.blocks[i] = transform_state(chest_state, self.rotation, self.mirror);
        self.chunk.max_written_y = self.chunk.max_written_y.max(pos[1]);
        let seed = self.random.next_i64();
        self.chunk.entities.push((
            (
                (pos[0] - self.chunk.chunk_x * 16) as u8,
                pos[1],
                (pos[2] - self.chunk.chunk_z * 16) as u8,
            ),
            DecoratedBlockEntity::LootChest {
                loot_table: loot,
                seed,
            },
        ));
    }
}

/// `BuriedTreasurePieces$BuriedTreasurePiece.postProcess`.
pub(super) fn place_buried_treasure(
    chunk: &mut Chunk<'_>,
    random: &mut WorldgenRandom,
    scx: i32,
    scz: i32,
    ocean_floor_y: i32,
) {
    let wx = scx * 16 + 9;
    let wz = scz * 16 + 9;
    let lx = wx - chunk.chunk_x * 16;
    let lz = wz - chunk.chunk_z * 16;
    if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
        return;
    }
    let height = (chunk.blocks.len() / 256) as i32;
    let idx = |x: i32, y: i32, z: i32| -> Option<usize> {
        let bx = x - chunk.chunk_x * 16;
        let bz = z - chunk.chunk_z * 16;
        if !(0..16).contains(&bx)
            || !(0..16).contains(&bz)
            || y < chunk.min_y
            || y >= chunk.min_y + height
        {
            return None;
        }
        Some(((y - chunk.min_y) * 256 + bz * 16 + bx) as usize)
    };
    let air = st("minecraft:air");
    let water = st("minecraft:water");
    let lava = st("minecraft:lava");
    let sand = st("minecraft:sand");
    let sandstone = st("minecraft:sandstone");
    let stone = st("minecraft:stone");
    let andesite = st("minecraft:andesite");
    let granite = st("minecraft:granite");
    let diorite = st("minecraft:diorite");
    let is_air_or_liquid = |b: u16| b == air || b == water || b == lava;
    let is_base =
        |b: u16| b == sandstone || b == stone || b == andesite || b == granite || b == diorite;

    let mut y = ocean_floor_y.min(chunk.min_y + height - 1);
    while y > chunk.min_y + 1 {
        let Some(cur_i) = idx(wx, y, wz) else { break };
        let Some(below_i) = idx(wx, y - 1, wz) else {
            break;
        };
        let current = chunk.blocks[cur_i];
        let below = chunk.blocks[below_i];
        if is_base(below) {
            let cover = if is_air_or_liquid(current) {
                sand
            } else {
                current
            };
            const DIRS: [(i32, i32, i32, bool); 6] = [
                (0, -1, 0, false),
                (0, 1, 0, true),
                (0, 0, -1, false),
                (0, 0, 1, false),
                (-1, 0, 0, false),
                (1, 0, 0, false),
            ];
            for (dx, dy, dz, is_up) in DIRS {
                let (nx, ny, nz) = (wx + dx, y + dy, wz + dz);
                let Some(ni) = idx(nx, ny, nz) else {
                    continue;
                };
                if is_air_or_liquid(chunk.blocks[ni]) {
                    let below_n_empty =
                        idx(nx, ny - 1, nz).is_some_and(|bi| is_air_or_liquid(chunk.blocks[bi]));
                    chunk.blocks[ni] = if below_n_empty && !is_up {
                        below
                    } else {
                        cover
                    };
                    chunk.max_written_y = chunk.max_written_y.max(ny);
                }
            }
            chunk.blocks[cur_i] = st("minecraft:chest[facing=north,type=single,waterlogged=false]");
            chunk.max_written_y = chunk.max_written_y.max(y);
            let seed = random.next_i64();
            chunk.entities.push((
                (lx as u8, y, lz as u8),
                DecoratedBlockEntity::LootChest {
                    loot_table: "minecraft:chests/buried_treasure",
                    seed,
                },
            ));
            return;
        }
        y -= 1;
    }
}

/// `SwampHutPiece.postProcess` (7×7×9), returning the hut's persistent witch & black cat when
/// inside `chunk`.
pub(super) fn place_swamp_hut(
    chunk: &mut Chunk<'_>,
    random: &mut WorldgenRandom,
    world_seed: u64,
    scx: i32,
    scz: i32,
    ground_y: i32,
) -> Vec<Compound> {
    let mut spawned = Vec::new();
    let mut rng = Legacy::large_feature_seed(world_seed as i64, scx, scz);
    let dir = horizontal_dir(rng.next_int(4));
    let bounds = make_bounds(scx * 16, ground_y, scz * 16, dir, 7, 7, 9);
    if !overlaps_chunk(&bounds, chunk.chunk_x, chunk.chunk_z) {
        return spawned;
    }
    let mut p = PiecePlacer::new(chunk, random, bounds, dir);
    let spruce = st("minecraft:spruce_planks");
    let oak_log = st("minecraft:oak_log[axis=y]");
    let fence = st("minecraft:oak_fence");
    let air = st("minecraft:air");

    // Floor, ceiling, porch, and walls
    p.fill_box(1, 1, 1, 5, 1, 7, spruce, spruce);
    p.fill_box(1, 4, 2, 5, 4, 7, spruce, spruce);
    p.fill_box(2, 1, 0, 4, 1, 0, spruce, spruce);
    p.fill_box(2, 2, 2, 3, 3, 2, spruce, spruce);
    p.fill_box(1, 2, 3, 1, 3, 6, spruce, spruce);
    p.fill_box(5, 2, 3, 5, 3, 6, spruce, spruce);
    p.fill_box(2, 2, 7, 4, 3, 7, spruce, spruce);

    // Corner oak log pillars
    p.fill_box(1, 0, 2, 1, 3, 2, oak_log, oak_log);
    p.fill_box(5, 0, 2, 5, 3, 2, oak_log, oak_log);
    p.fill_box(1, 0, 7, 1, 3, 7, oak_log, oak_log);
    p.fill_box(5, 0, 7, 5, 3, 7, oak_log, oak_log);

    // Porch fence and windows
    p.place(fence, 2, 3, 2);
    p.place(fence, 3, 3, 7);
    p.place(air, 1, 3, 4);
    p.place(air, 5, 3, 4);
    p.place(air, 5, 3, 5);
    p.place(st("minecraft:potted_red_mushroom"), 1, 3, 5);

    // Interior furnishings
    p.place(st("minecraft:crafting_table"), 3, 2, 6);
    p.place(st("minecraft:cauldron"), 4, 2, 6);
    p.place(fence, 1, 2, 1);
    p.place(fence, 5, 2, 1);

    // Spruce stairs roof overhang
    let north_stairs =
        st("minecraft:spruce_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]");
    let east_stairs =
        st("minecraft:spruce_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]");
    let west_stairs =
        st("minecraft:spruce_stairs[facing=west,half=bottom,shape=straight,waterlogged=false]");
    let south_stairs =
        st("minecraft:spruce_stairs[facing=south,half=bottom,shape=straight,waterlogged=false]");
    p.fill_box(0, 4, 1, 6, 4, 1, north_stairs, north_stairs);
    p.fill_box(0, 4, 2, 0, 4, 7, east_stairs, east_stairs);
    p.fill_box(6, 4, 2, 6, 4, 7, west_stairs, west_stairs);
    p.fill_box(0, 4, 8, 6, 4, 8, south_stairs, south_stairs);
    p.place(north_stairs, 0, 4, 1);
    p.place(north_stairs, 6, 4, 1);
    p.place(south_stairs, 0, 4, 8);
    p.place(south_stairs, 6, 4, 8);

    // Stilts down to terrain
    for z in [2, 7] {
        for x in [1, 5] {
            p.fill_column_down(oak_log, x, -1, z);
        }
    }

    // Vanilla `SwampHutPiece`: 1 persistent witch + 1 persistent all_black cat inside the hut.
    p.spawn_mob_if_in_chunk(&mut spawned, "minecraft:witch", 2, 2, 5, &[]);
    p.spawn_mob_if_in_chunk(
        &mut spawned,
        "minecraft:cat",
        3,
        2,
        4,
        &[("variant", Tag::String("minecraft:all_black".to_owned()))],
    );
    spawned
}

/// `DesertPyramidPiece.postProcess` (21×15×21).
pub(super) fn place_desert_pyramid(
    chunk: &mut Chunk<'_>,
    random: &mut WorldgenRandom,
    world_seed: u64,
    scx: i32,
    scz: i32,
    ground_y: i32,
) {
    let mut rng = Legacy::large_feature_seed(world_seed as i64, scx, scz);
    let dir = horizontal_dir(rng.next_int(4));
    let bounds = make_bounds(scx * 16, ground_y - 4, scz * 16, dir, 21, 15, 21);
    if !overlaps_chunk(&bounds, chunk.chunk_x, chunk.chunk_z) {
        return;
    }
    let mut p = PiecePlacer::new(chunk, random, bounds, dir);
    let sandstone = st("minecraft:sandstone");
    let cut = st("minecraft:cut_sandstone");
    let chiseled = st("minecraft:chiseled_sandstone");
    let orange = st("minecraft:orange_terracotta");
    let blue = st("minecraft:blue_terracotta");
    let slab = st("minecraft:sandstone_slab[type=bottom,waterlogged=false]");
    let air = st("minecraft:air");

    // Base platform & stepped pyramid
    p.fill_box(0, -4, 0, 20, 0, 20, sandstone, sandstone);
    for step in 1..=9 {
        p.fill_box(
            step,
            step,
            step,
            20 - step,
            step,
            20 - step,
            sandstone,
            sandstone,
        );
        p.fill_box(
            step + 1,
            step,
            step + 1,
            19 - step,
            step,
            19 - step,
            air,
            air,
        );
    }
    for x in 0..21 {
        for z in 0..21 {
            p.fill_column_down(sandstone, x, -5, z);
        }
    }

    // Twin front towers
    for &tx in &[0, 16] {
        p.fill_box(tx, 0, 0, tx + 4, 9, 4, sandstone, air);
        p.fill_box(tx + 1, 10, 1, tx + 3, 10, 3, sandstone, sandstone);
        p.place(orange, tx + 2, 4, 0);
        p.place(orange, tx + 1, 5, 0);
        p.place(orange, tx + 3, 5, 0);
        p.place(orange, tx + 2, 6, 0);
        p.place(orange, tx + 2, 7, 0);
        p.place(chiseled, tx + 2, 5, 0);
        p.fill_box(tx + 1, 8, 0, tx + 3, 8, 0, cut, cut);
    }

    // Front entrance portal
    p.fill_box(8, 0, 0, 12, 4, 4, sandstone, air);
    p.fill_box(9, 1, 0, 11, 3, 4, air, air);
    p.place(chiseled, 9, 5, 0);
    p.place(orange, 10, 5, 0);
    p.place(chiseled, 11, 5, 0);

    // Central chamber floor pattern
    p.fill_box(8, 0, 8, 12, 0, 12, sandstone, sandstone);
    p.place(blue, 10, 0, 10);
    for &(ox, oz) in &[
        (9, 10),
        (11, 10),
        (10, 9),
        (10, 11),
        (8, 8),
        (12, 8),
        (8, 12),
        (12, 12),
    ] {
        p.place(orange, ox, 0, oz);
    }

    // Corner pillars inside main room
    for &(px, pz) in &[(8, 8), (12, 8), (8, 12), (12, 12)] {
        p.fill_box(px, 1, pz, px, 3, pz, cut, cut);
    }
    p.fill_box(9, 10, 9, 11, 10, 11, slab, slab);

    // Underground treasure pit (y = -14..-1)
    p.fill_box(9, -11, 9, 11, -1, 11, sandstone, air);
    p.fill_box(8, -14, 8, 12, -11, 12, cut, cut);
    p.fill_box(8, -10, 8, 12, -10, 12, chiseled, chiseled);
    p.fill_box(
        9,
        -13,
        9,
        11,
        -13,
        11,
        st("minecraft:tnt[unstable=false]"),
        st("minecraft:tnt[unstable=false]"),
    );
    p.fill_box(9, -12, 9, 11, -12, 11, sandstone, sandstone);
    p.fill_box(9, -11, 9, 11, -11, 11, air, air);
    p.place(
        st("minecraft:stone_pressure_plate[powered=false]"),
        10,
        -11,
        10,
    );

    // 4 loot chests around the pressure plate
    p.fill_box(10, -11, 8, 10, -10, 8, air, air);
    p.fill_box(10, -11, 12, 10, -10, 12, air, air);
    p.fill_box(8, -11, 10, 8, -10, 10, air, air);
    p.fill_box(12, -11, 10, 12, -10, 10, air, air);
    p.create_chest(10, -11, 8, "south", "minecraft:chests/desert_pyramid");
    p.create_chest(10, -11, 12, "north", "minecraft:chests/desert_pyramid");
    p.create_chest(8, -11, 10, "east", "minecraft:chests/desert_pyramid");
    p.create_chest(12, -11, 10, "west", "minecraft:chests/desert_pyramid");

    // 1.20+ / 26.3 archaeology cellar room (`addCellar`: origin at (16, -4, 13))
    let sand = st("minecraft:sand");
    let suspicious_sand = st("minecraft:suspicious_sand[dusted=0]");
    let stairs_w =
        st("minecraft:sandstone_stairs[facing=west,half=bottom,shape=straight,waterlogged=false]");
    p.fill_box(13, -4, 13, 19, -1, 19, cut, air);
    p.fill_box(14, -4, 14, 18, -4, 18, sand, sand);
    p.fill_box(14, -3, 14, 18, -2, 18, sand, sand);
    // Stairway leading down into the cellar from (13, -1, 17)
    p.place(stairs_w, 13, -1, 17);
    p.place(stairs_w, 14, -2, 17);
    p.place(stairs_w, 15, -3, 17);
    p.fill_box(13, 0, 17, 15, 0, 17, air, air);
    // Suspicious sand pockets in the cellar floor
    for &(sx, sy, sz) in &[
        (15, -3, 15),
        (17, -3, 15),
        (16, -3, 16),
        (15, -3, 18),
        (17, -3, 18),
    ] {
        p.place(suspicious_sand, sx, sy, sz);
    }
}

/// `JungleTemplePiece.postProcess` (12×10×15).
pub(super) fn place_jungle_pyramid(
    chunk: &mut Chunk<'_>,
    random: &mut WorldgenRandom,
    world_seed: u64,
    scx: i32,
    scz: i32,
    ground_y: i32,
) {
    let mut rng = Legacy::large_feature_seed(world_seed as i64, scx, scz);
    let dir = horizontal_dir(rng.next_int(4));
    let bounds = make_bounds(scx * 16, ground_y, scz * 16, dir, 12, 10, 15);
    if !overlaps_chunk(&bounds, chunk.chunk_x, chunk.chunk_z) {
        return;
    }
    let mut p = PiecePlacer::new(chunk, random, bounds, dir);
    let cobble = st("minecraft:cobblestone");
    let mossy = st("minecraft:mossy_cobblestone");
    let chiseled = st("minecraft:chiseled_stone_bricks");
    let air = st("minecraft:air");
    let moss_stone = |r: &mut WorldgenRandom, on_edge: bool| -> u16 {
        if !on_edge {
            air
        } else if r.next_f32() < 0.4 {
            cobble
        } else {
            mossy
        }
    };
    let moss_solid = |r: &mut WorldgenRandom, _on_edge: bool| -> u16 {
        if r.next_f32() < 0.4 { cobble } else { mossy }
    };

    // Lower floor, main body, second floor, and roof tiers
    p.fill_box_fn(0, -4, 0, 11, 0, 14, moss_stone);
    p.fill_box_fn(2, 1, 2, 9, 2, 2, moss_solid);
    p.fill_box_fn(2, 1, 12, 9, 2, 12, moss_solid);
    p.fill_box_fn(2, 1, 3, 2, 2, 11, moss_solid);
    p.fill_box_fn(9, 1, 3, 9, 2, 11, moss_solid);
    p.fill_box_fn(1, 3, 1, 10, 6, 1, moss_solid);
    p.fill_box_fn(1, 3, 13, 10, 6, 13, moss_solid);
    p.fill_box_fn(1, 3, 2, 1, 6, 12, moss_solid);
    p.fill_box_fn(10, 3, 2, 10, 6, 12, moss_solid);
    p.fill_box_fn(2, 3, 2, 9, 6, 12, moss_stone);
    p.fill_box_fn(2, 7, 2, 9, 7, 12, moss_solid);
    p.fill_box_fn(3, 8, 3, 8, 8, 11, moss_solid);
    p.fill_box_fn(4, 9, 4, 7, 9, 10, moss_solid);

    // Entrance opening & stairs
    p.fill_box(5, 1, 0, 6, 3, 2, air, air);
    let stairs_s = st(
        "minecraft:cobblestone_stairs[facing=south,half=bottom,shape=straight,waterlogged=false]",
    );
    p.place(stairs_s, 5, 0, 1);
    p.place(stairs_s, 6, 0, 1);

    // Lower puzzle & trap corridor
    p.fill_box(1, -3, 1, 10, -1, 13, air, air);
    p.place(chiseled, 8, -2, 3);
    p.place(chiseled, 9, -2, 3);
    p.place(chiseled, 10, -2, 3);
    p.place(
        st("minecraft:lever[face=wall,facing=north,powered=false]"),
        8,
        -2,
        2,
    );
    p.place(
        st("minecraft:lever[face=wall,facing=north,powered=false]"),
        9,
        -2,
        2,
    );
    p.place(
        st("minecraft:lever[face=wall,facing=north,powered=false]"),
        10,
        -2,
        2,
    );
    p.place(
        st("minecraft:dispenser[facing=north,triggered=false]"),
        3,
        -2,
        1,
    );
    p.place(
        st("minecraft:dispenser[facing=east,triggered=false]"),
        9,
        -2,
        11,
    );
    // Tripwire hooks, string, redstone dust, and sticky pistons
    p.place(
        st("minecraft:tripwire_hook[attached=true,facing=east,powered=false]"),
        1,
        -3,
        8,
    );
    p.place(
        st("minecraft:tripwire_hook[attached=true,facing=west,powered=false]"),
        4,
        -3,
        8,
    );
    let wire = st(
        "minecraft:tripwire[attached=true,disarmed=false,east=true,north=false,powered=false,south=false,west=true]",
    );
    p.place(wire, 2, -3, 8);
    p.place(wire, 3, -3, 8);
    let redstone = st("minecraft:redstone_wire");
    p.fill_box(5, -3, 7, 5, -3, 9, redstone, redstone);
    p.place(
        st("minecraft:sticky_piston[extended=false,facing=up]"),
        9,
        -3,
        3,
    );

    // Main chest and hidden chest
    p.create_chest(8, -3, 3, "north", "minecraft:chests/jungle_temple");
    p.create_chest(9, -3, 10, "west", "minecraft:chests/jungle_temple");

    // Foundation pillars down to terrain
    for x in 0..12 {
        for z in 0..15 {
            p.fill_column_down(cobble, x, -5, z);
        }
    }
}

/// `OceanMonumentPieces` (58×23×58 at `(scx * 16 - 29, 39, scz * 16 - 29)`).
pub(super) fn place_ocean_monument(
    chunk: &mut Chunk<'_>,
    random: &mut WorldgenRandom,
    world_seed: u64,
    scx: i32,
    scz: i32,
) -> Vec<Compound> {
    let mut spawned = Vec::new();
    let mut rng = Legacy::large_feature_seed(world_seed as i64, scx, scz);
    let dir = horizontal_dir(rng.next_int(4));
    let bounds = [
        scx * 16 - 29,
        39,
        scz * 16 - 29,
        scx * 16 - 29 + 57,
        39 + 22,
        scz * 16 - 29 + 57,
    ];
    if !overlaps_chunk(&bounds, chunk.chunk_x, chunk.chunk_z) {
        return spawned;
    }
    let mut p = PiecePlacer::new(chunk, random, bounds, dir);
    let prismarine = st("minecraft:prismarine");
    let bricks = st("minecraft:prismarine_bricks");
    let dark = st("minecraft:dark_prismarine");
    let lantern = st("minecraft:sea_lantern");
    let water = st("minecraft:water");
    let gold = st("minecraft:gold_block");

    // Base slab (y = 0..=3)
    p.fill_box(0, 0, 0, 57, 0, 57, prismarine, prismarine);
    p.fill_box(1, 1, 1, 56, 3, 56, bricks, water);

    // Left & right wings (x = 0..=17 and 40..=57, z = 0..=21)
    p.fill_box(0, 1, 0, 17, 11, 21, bricks, water);
    p.fill_box(40, 1, 0, 57, 11, 21, bricks, water);
    p.fill_box(1, 12, 1, 16, 12, 20, dark, dark);
    p.fill_box(41, 12, 1, 56, 12, 20, dark, dark);

    // Stepped central pyramid (y = 4..=21)
    for step in 0..=17 {
        let lo = 4 + step;
        let hi = 53 - step;
        if lo > hi {
            break;
        }
        let edge = if step % 4 == 0 { dark } else { bricks };
        p.fill_box(lo, 4 + step, lo, hi, 4 + step, hi, edge, water);
    }
    // Crown at y = 22
    p.fill_box(22, 22, 22, 35, 22, 35, dark, prismarine);
    p.place(lantern, 22, 22, 22);
    p.place(lantern, 35, 22, 22);
    p.place(lantern, 22, 22, 35);
    p.place(lantern, 35, 22, 35);

    // Front entrance archway (z = 0..=12, x = 23..=34)
    p.fill_box(23, 1, 0, 34, 12, 12, bricks, water);
    p.fill_box(26, 1, 0, 31, 8, 12, water, water);
    for &px in &[23, 26, 31, 34] {
        p.fill_box(px, 1, 1, px, 11, 1, dark, dark);
    }
    p.place(lantern, 25, 9, 0);
    p.place(lantern, 32, 9, 0);

    // Central core treasure chamber (8 gold blocks encased in dark prismarine)
    p.fill_box(25, 4, 25, 32, 11, 32, bricks, water);
    p.fill_box(27, 5, 27, 30, 8, 30, dark, dark);
    p.fill_box(28, 6, 28, 29, 7, 29, gold, gold);
    p.place(lantern, 26, 10, 26);
    p.place(lantern, 31, 10, 26);
    p.place(lantern, 26, 10, 31);
    p.place(lantern, 31, 10, 31);

    // Interior room grid & colonnades across wings and central hall
    for &rx in &[8, 16, 41, 49] {
        for &rz in &[8, 16] {
            p.fill_box(rx, 1, rz, rx + 1, 10, rz + 1, bricks, bricks);
            p.place(lantern, rx, 6, rz);
        }
    }
    for &rx in &[16, 24, 33, 41] {
        for &rz in &[24, 33, 41] {
            if !(25..=32).contains(&rx) || !(25..=32).contains(&rz) {
                p.fill_box(rx, 4, rz, rx, 11, rz, dark, dark);
                p.place(lantern, rx, 8, rz);
            }
        }
    }

    // Deterministic wet sponge ceiling clusters (vanilla `OceanMonumentSimpleTopRoom`)
    let wet_sponge = st("minecraft:wet_sponge");
    let left_sponge = rng.next_int(2) == 0;
    let right_sponge = rng.next_int(2) == 0 || !left_sponge;
    if left_sponge {
        p.fill_box(10, 9, 10, 14, 10, 14, wet_sponge, wet_sponge);
    }
    if right_sponge {
        p.fill_box(43, 9, 10, 47, 10, 14, wet_sponge, wet_sponge);
    }

    // Underwater prismarine support stilts along the perimeter grid
    for x in (0..=57).step_by(7) {
        for z in (0..=57).step_by(7) {
            if x == 0 || x >= 56 || z == 0 || z >= 56 {
                p.fill_column_down(prismarine, x, -1, z);
            }
        }
    }

    // Vanilla `OceanMonumentPieces`: 3 persistent elder guardians (penthouse + left & right wings).
    p.spawn_mob_if_in_chunk(&mut spawned, "minecraft:elder_guardian", 29, 16, 29, &[]);
    p.spawn_mob_if_in_chunk(&mut spawned, "minecraft:elder_guardian", 9, 6, 11, &[]);
    p.spawn_mob_if_in_chunk(&mut spawned, "minecraft:elder_guardian", 48, 6, 11, &[]);
    spawned
}

fn overlaps_chunk(bounds: &[i32; 6], cx: i32, cz: i32) -> bool {
    let base_x = cx * 16;
    let base_z = cz * 16;
    bounds[3] >= base_x
        && bounds[0] <= base_x + 15
        && bounds[5] >= base_z
        && bounds[2] <= base_z + 15
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_chunk() -> (Vec<u16>, i32) {
        let min_y = 0;
        let height = 96;
        let mut blocks = vec![st("minecraft:air"); height * 256];
        let stone = st("minecraft:stone");
        let sand = st("minecraft:sand");
        for y in 0..55 {
            for i in 0..256 {
                blocks[y * 256 + i] = stone;
            }
        }
        for y in 55..60 {
            for i in 0..256 {
                blocks[y * 256 + i] = sand;
            }
        }
        (blocks, min_y)
    }

    #[test]
    fn buried_treasure_places_loot_chest() {
        let (mut blocks, min_y) = test_chunk();
        let mut chunk = Chunk {
            blocks: &mut blocks,
            min_y,
            chunk_x: 0,
            chunk_z: 0,
            max_written_y: min_y - 1,
            entities: Vec::new(),
        };
        let mut random = super::super::ore_features::decoration_random(777, 0, 0, 0, 4);
        place_buried_treasure(&mut chunk, &mut random, 0, 0, 60);
        assert_eq!(chunk.entities.len(), 1);
        assert!(matches!(
            chunk.entities[0].1,
            DecoratedBlockEntity::LootChest {
                loot_table: "minecraft:chests/buried_treasure",
                ..
            }
        ));
    }

    #[test]
    fn swamp_hut_places_spruce_and_cauldron() {
        let (mut blocks, min_y) = test_chunk();
        let mut chunk = Chunk {
            blocks: &mut blocks,
            min_y,
            chunk_x: 0,
            chunk_z: 0,
            max_written_y: min_y - 1,
            entities: Vec::new(),
        };
        let mut random = super::super::ore_features::decoration_random(777, 0, 0, 0, 4);
        let spawned = place_swamp_hut(&mut chunk, &mut random, 777, 0, 0, 64);
        assert!(chunk.blocks.contains(&st("minecraft:spruce_planks")));
        assert!(chunk.blocks.contains(&st("minecraft:cauldron")));
        assert!(chunk.blocks.contains(&st("minecraft:crafting_table")));
        assert_eq!(spawned.len(), 2);
    }

    #[test]
    fn desert_pyramid_places_tnt_and_chests() {
        let (mut blocks, min_y) = test_chunk();
        let mut chunk = Chunk {
            blocks: &mut blocks,
            min_y,
            chunk_x: 0,
            chunk_z: 0,
            max_written_y: min_y - 1,
            entities: Vec::new(),
        };
        let mut random = super::super::ore_features::decoration_random(777, 0, 0, 0, 4);
        place_desert_pyramid(&mut chunk, &mut random, 777, 0, 0, 64);
        assert!(chunk.blocks.contains(&st("minecraft:sandstone")));
        assert!(chunk.blocks.contains(&st("minecraft:tnt[unstable=false]")));
        assert!(
            chunk
                .blocks
                .contains(&st("minecraft:suspicious_sand[dusted=0]"))
        );
        assert_eq!(chunk.entities.len(), 4);
    }

    #[test]
    fn jungle_pyramid_places_mossy_cobble_and_chests() {
        let (mut blocks, min_y) = test_chunk();
        let mut chunk = Chunk {
            blocks: &mut blocks,
            min_y,
            chunk_x: 0,
            chunk_z: 0,
            max_written_y: min_y - 1,
            entities: Vec::new(),
        };
        let mut random = super::super::ore_features::decoration_random(777, 0, 0, 0, 4);
        place_jungle_pyramid(&mut chunk, &mut random, 777, 0, 0, 64);
        assert!(chunk.blocks.contains(&st("minecraft:mossy_cobblestone")));
        assert!(
            chunk
                .blocks
                .contains(&st("minecraft:sticky_piston[extended=false,facing=up]"))
        );
        assert_eq!(chunk.entities.len(), 2);
    }

    #[test]
    fn ocean_monument_places_prismarine_and_gold_core() {
        let (mut blocks, min_y) = test_chunk();
        let mut chunk = Chunk {
            blocks: &mut blocks,
            min_y,
            chunk_x: 0,
            chunk_z: 0,
            max_written_y: min_y - 1,
            entities: Vec::new(),
        };
        let mut random = super::super::ore_features::decoration_random(777, 0, 0, 0, 4);
        let _ = place_ocean_monument(&mut chunk, &mut random, 777, 0, 0);
        assert!(chunk.blocks.contains(&st("minecraft:prismarine_bricks")));
        assert!(chunk.blocks.contains(&st("minecraft:gold_block")));
    }
}
