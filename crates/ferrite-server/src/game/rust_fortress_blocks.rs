//! The blocks of the nether fortress, one function per `NetherFortressPieces` piece type, written
//! from the behaviour of the 26.3 server (`postProcess` of each piece). Every call mirrors a
//! `generateBox` / `placeBlock` / `fillColumnDown` of the vanilla piece, in the piece's local
//! coordinates, clipped to the chunk being generated.

use super::fortress::{Dir, Kind, Legacy, PlacedPiece};
use crate::game::structure_template::{Mirror, Rotation, parse_state, transform_state};

const NORTH: usize = 1;
const EAST: usize = 2;
const SOUTH: usize = 4;
const WEST: usize = 8;

/// A chest or spawner the fortress asks the caller to create a block entity for.
pub(super) enum FortressEntity {
    Chest { seed: i64 },
    Spawner,
}

/// The block ids the fortress is built from, already turned to a piece's orientation.
struct States {
    air: u16,
    bricks: u16,
    fence: [u16; 16],
    stairs: [u16; 4],
    soul_sand: u16,
    wart: u16,
    lava: u16,
    spawner: u16,
}

fn base(text: &str) -> u16 {
    parse_state(text).unwrap_or_else(|| panic!("unknown block state {text}"))
}

impl States {
    fn new(rotation: Rotation, mirror: Mirror) -> Self {
        let t = |state: u16| transform_state(state, rotation, mirror);
        let mut fence = [0; 16];
        for (bits, slot) in fence.iter_mut().enumerate() {
            let flag = |bit: usize| if bits & bit != 0 { "true" } else { "false" };
            *slot = t(base(&format!(
                "minecraft:nether_brick_fence[north={},east={},south={},west={}]",
                flag(NORTH),
                flag(EAST),
                flag(SOUTH),
                flag(WEST)
            )));
        }
        let mut stairs = [0; 4];
        for (slot, facing) in stairs.iter_mut().zip(["north", "east", "south", "west"]) {
            *slot = t(base(&format!(
                "minecraft:nether_brick_stairs[facing={facing}]"
            )));
        }
        Self {
            air: base("minecraft:air"),
            bricks: base("minecraft:nether_bricks"),
            fence,
            stairs,
            soul_sand: base("minecraft:soul_sand"),
            wart: base("minecraft:nether_wart"),
            lava: base("minecraft:lava"),
            spawner: base("minecraft:spawner"),
        }
    }

    fn fence(&self, bits: usize) -> u16 {
        self.fence[bits]
    }
}

/// `StructurePiece.setOrientation`: the rotation and mirror of an orientation.
fn rotation_and_mirror(dir: Dir) -> (Rotation, Mirror) {
    match dir {
        Dir::South => (Rotation::None, Mirror::LeftRight),
        Dir::West => (Rotation::Clockwise90, Mirror::LeftRight),
        Dir::East => (Rotation::Clockwise90, Mirror::None),
        Dir::North => (Rotation::None, Mirror::None),
    }
}

/// Writes the blocks of one chunk. `blocks` is the chunk's `[y][z][x]` buffer starting at
/// `min_y`; the chunk's block corner is `(chunk_x * 16, chunk_z * 16)`.
pub(super) struct ChunkWriter<'a> {
    pub blocks: &'a mut [u16],
    pub min_y: i32,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub max_written_y: i32,
    pub entities: Vec<((u8, i32, u8), FortressEntity)>,
    pub world_seed: u64,
    /// World positions of the fences placed, whose connections the post-processing recomputes.
    pub fences: Vec<[i32; 3]>,
}

struct Placer<'a, 'b> {
    out: &'a mut ChunkWriter<'b>,
    piece: PlacedPiece,
    s: States,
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
        let lx = pos[0] - self.out.chunk_x * 16;
        let lz = pos[2] - self.out.chunk_z * 16;
        let height = (self.out.blocks.len() / 256) as i32;
        if !(0..16).contains(&lx)
            || !(0..16).contains(&lz)
            || pos[1] < self.out.min_y
            || pos[1] >= self.out.min_y + height
        {
            return None;
        }
        Some(((pos[1] - self.out.min_y) as usize) * 256 + lz as usize * 16 + lx as usize)
    }

    /// `StructurePiece.placeBlock`.
    fn place(&mut self, state: u16, x: i32, y: i32, z: i32) {
        let pos = self.world(x, y, z);
        if let Some(index) = self.index(pos) {
            self.out.blocks[index] = state;
            self.out.max_written_y = self.out.max_written_y.max(pos[1]);
            if self.s.fence.contains(&state) {
                self.out.fences.push(pos);
            }
        }
    }

    /// `generateBox` with the same edge and fill block.
    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, state: u16) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    self.place(state, x, y, z);
                }
            }
        }
    }

    fn bricks(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
        self.fill(x0, y0, z0, x1, y1, z1, self.s.bricks);
    }

    fn air(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
        self.fill(x0, y0, z0, x1, y1, z1, self.s.air);
    }

    /// `StructurePiece.isReplaceableByStructures`-style check used by `fillColumnDown`.
    fn replaceable(state: u16) -> bool {
        let Some((name, _)) = ferrite_data::blocks::state(state) else {
            return false;
        };
        matches!(
            name,
            "minecraft:air"
                | "minecraft:cave_air"
                | "minecraft:void_air"
                | "minecraft:water"
                | "minecraft:lava"
                | "minecraft:bubble_column"
                | "minecraft:glow_lichen"
                | "minecraft:seagrass"
                | "minecraft:tall_seagrass"
        )
    }

    /// `fillColumnDown(bricks, x, -1, z)`.
    fn column(&mut self, x: i32, z: i32) {
        let mut pos = self.world(x, -1, z);
        while pos[1] > self.out.min_y + 1 {
            let Some(index) = self.index(pos) else {
                break;
            };
            if !Self::replaceable(self.out.blocks[index]) {
                break;
            }
            self.out.blocks[index] = self.s.bricks;
            pos[1] -= 1;
        }
    }

    fn solid(&self, pos: [i32; 3]) -> bool {
        self.index(pos).is_some_and(|index| {
            let state = self.out.blocks[index];
            ferrite_data::blocks::state(state).is_some_and(|(name, _)| {
                matches!(
                    name,
                    "minecraft:nether_bricks" | "minecraft:soul_sand" | "minecraft:netherrack"
                )
            })
        })
    }

    /// `createChest` with `StructurePiece.reorient`.
    fn chest(&mut self, x: i32, y: i32, z: i32) {
        let pos = self.world(x, y, z);
        let Some(index) = self.index(pos) else {
            return;
        };
        let step = |name: &str| match name {
            "north" => [0, 0, -1],
            "east" => [1, 0, 0],
            "south" => [0, 0, 1],
            _ => [-1, 0, 0],
        };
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
        let at = |name: &str| {
            let s = step(name);
            [pos[0] + s[0], pos[1] + s[1], pos[2] + s[2]]
        };
        let mut solid_neighbor: Option<&'static str> = None;
        for name in ["north", "east", "south", "west"] {
            if self.solid(at(name)) {
                if solid_neighbor.is_some() {
                    solid_neighbor = None;
                    break;
                }
                solid_neighbor = Some(name);
            }
        }
        let facing = if let Some(side) = solid_neighbor {
            opposite(side)
        } else {
            let mut lock = "north";
            if self.solid(at(lock)) {
                lock = opposite(lock);
            }
            if self.solid(at(lock)) {
                lock = clockwise(lock);
            }
            if self.solid(at(lock)) {
                lock = opposite(lock);
            }
            lock
        };
        self.out.blocks[index] = base(&format!("minecraft:chest[facing={facing}]"));
        self.out.max_written_y = self.out.max_written_y.max(pos[1]);
        let lx = (pos[0] - self.out.chunk_x * 16) as u8;
        let lz = (pos[2] - self.out.chunk_z * 16) as u8;
        let mut hash = self.out.world_seed
            ^ (pos[0] as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (pos[1] as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ (pos[2] as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
        hash = (hash ^ (hash >> 31)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.out.entities.push((
            (lx, pos[1], lz),
            FortressEntity::Chest { seed: hash as i64 },
        ));
    }

    fn spawner(&mut self, x: i32, y: i32, z: i32) {
        let pos = self.world(x, y, z);
        let Some(index) = self.index(pos) else {
            return;
        };
        self.out.blocks[index] = self.s.spawner;
        self.out.max_written_y = self.out.max_written_y.max(pos[1]);
        let lx = (pos[0] - self.out.chunk_x * 16) as u8;
        let lz = (pos[2] - self.out.chunk_z * 16) as u8;
        self.out
            .entities
            .push(((lx, pos[1], lz), FortressEntity::Spawner));
    }

    fn inside(&self, x: i32, y: i32, z: i32) -> bool {
        self.index(self.world(x, y, z)).is_some()
    }

    fn stairs(&self, facing: Dir) -> u16 {
        self.s.stairs[match facing {
            Dir::North => 0,
            Dir::East => 1,
            Dir::South => 2,
            Dir::West => 3,
        }]
    }

    fn columns(&mut self, x0: i32, x1: i32, z0: i32, z1: i32) {
        for x in x0..=x1 {
            for z in z0..=z1 {
                self.column(x, z);
            }
        }
    }

    fn bridge_crossing(&mut self) {
        self.bricks(7, 3, 0, 11, 4, 18);
        self.bricks(0, 3, 7, 18, 4, 11);
        self.air(8, 5, 0, 10, 7, 18);
        self.air(0, 5, 8, 18, 7, 10);
        self.bricks(7, 5, 0, 7, 5, 7);
        self.bricks(7, 5, 11, 7, 5, 18);
        self.bricks(11, 5, 0, 11, 5, 7);
        self.bricks(11, 5, 11, 11, 5, 18);
        self.bricks(0, 5, 7, 7, 5, 7);
        self.bricks(11, 5, 7, 18, 5, 7);
        self.bricks(0, 5, 11, 7, 5, 11);
        self.bricks(11, 5, 11, 18, 5, 11);
        self.bricks(7, 2, 0, 11, 2, 5);
        self.bricks(7, 2, 13, 11, 2, 18);
        self.bricks(7, 0, 0, 11, 1, 3);
        self.bricks(7, 0, 15, 11, 1, 18);
        for x in 7..=11 {
            for z in 0..=2 {
                self.column(x, z);
                self.column(x, 18 - z);
            }
        }
        self.bricks(0, 2, 7, 5, 2, 11);
        self.bricks(13, 2, 7, 18, 2, 11);
        self.bricks(0, 0, 7, 3, 1, 11);
        self.bricks(15, 0, 7, 18, 1, 11);
        for x in 0..=2 {
            for z in 7..=11 {
                self.column(x, z);
                self.column(18 - x, z);
            }
        }
    }

    fn bridge_end(&mut self) {
        let mut random = Legacy::new(i64::from(self.piece.seed));
        for x in 0..=4 {
            for y in 3..=4 {
                let z = random.next_int(8);
                self.bricks(x, y, 0, x, y, z);
            }
        }
        let z = random.next_int(8);
        self.bricks(0, 5, 0, 0, 5, z);
        let z = random.next_int(8);
        self.bricks(4, 5, 0, 4, 5, z);
        for x in 0..=4 {
            let z = random.next_int(5);
            self.bricks(x, 2, 0, x, 2, z);
        }
        for x in 0..=4 {
            for y in 0..=1 {
                let z = random.next_int(3);
                self.bricks(x, y, 0, x, y, z);
            }
        }
    }

    fn bridge_straight(&mut self) {
        self.bricks(0, 3, 0, 4, 4, 18);
        self.air(1, 5, 0, 3, 7, 18);
        self.bricks(0, 5, 0, 0, 5, 18);
        self.bricks(4, 5, 0, 4, 5, 18);
        self.bricks(0, 2, 0, 4, 2, 5);
        self.bricks(0, 2, 13, 4, 2, 18);
        self.bricks(0, 0, 0, 4, 1, 3);
        self.bricks(0, 0, 15, 4, 1, 18);
        for x in 0..=4 {
            for z in 0..=2 {
                self.column(x, z);
                self.column(x, 18 - z);
            }
        }
        let nse = self.s.fence(NORTH | SOUTH | EAST);
        let nsw = self.s.fence(NORTH | SOUTH | WEST);
        self.fill(0, 1, 1, 0, 4, 1, nse);
        self.fill(0, 3, 4, 0, 4, 4, nse);
        self.fill(0, 3, 14, 0, 4, 14, nse);
        self.fill(0, 1, 17, 0, 4, 17, nse);
        self.fill(4, 1, 1, 4, 4, 1, nsw);
        self.fill(4, 3, 4, 4, 4, 4, nsw);
        self.fill(4, 3, 14, 4, 4, 14, nsw);
        self.fill(4, 1, 17, 4, 4, 17, nsw);
    }

    fn corridor_stairs(&mut self) {
        let stairs = self.stairs(Dir::South);
        let ns = self.s.fence(NORTH | SOUTH);
        for step in 0..=9 {
            let floor = 1.max(7 - step);
            let roof = (floor + 5).max(14 - step).min(13);
            self.bricks(0, 0, step, 4, floor, step);
            self.air(1, floor + 1, step, 3, roof - 1, step);
            if step <= 6 {
                self.place(stairs, 1, floor + 1, step);
                self.place(stairs, 2, floor + 1, step);
                self.place(stairs, 3, floor + 1, step);
            }
            self.bricks(0, roof, step, 4, roof, step);
            self.bricks(0, floor + 1, step, 0, roof - 1, step);
            self.bricks(4, floor + 1, step, 4, roof - 1, step);
            if step & 1 == 0 {
                self.fill(0, floor + 2, step, 0, floor + 3, step, ns);
                self.fill(4, floor + 2, step, 4, floor + 3, step, ns);
            }
            for x in 0..=4 {
                self.column(x, step);
            }
        }
    }

    fn corridor_balcony(&mut self) {
        let ns = self.s.fence(NORTH | SOUTH);
        let we = self.s.fence(WEST | EAST);
        self.bricks(0, 0, 0, 8, 1, 8);
        self.air(0, 2, 0, 8, 5, 8);
        self.bricks(0, 6, 0, 8, 6, 5);
        self.bricks(0, 2, 0, 2, 5, 0);
        self.bricks(6, 2, 0, 8, 5, 0);
        self.fill(1, 3, 0, 1, 4, 0, we);
        self.fill(7, 3, 0, 7, 4, 0, we);
        self.bricks(0, 2, 4, 8, 2, 8);
        self.air(1, 1, 4, 2, 2, 4);
        self.air(6, 1, 4, 7, 2, 4);
        self.fill(1, 3, 8, 7, 3, 8, we);
        let es = self.s.fence(EAST | SOUTH);
        let ws = self.s.fence(WEST | SOUTH);
        self.place(es, 0, 3, 8);
        self.place(ws, 8, 3, 8);
        self.fill(0, 3, 6, 0, 3, 7, ns);
        self.fill(8, 3, 6, 8, 3, 7, ns);
        self.bricks(0, 3, 4, 0, 5, 5);
        self.bricks(8, 3, 4, 8, 5, 5);
        self.bricks(1, 3, 5, 2, 5, 5);
        self.bricks(6, 3, 5, 7, 5, 5);
        self.fill(1, 4, 5, 1, 5, 5, we);
        self.fill(7, 4, 5, 7, 5, 5, we);
        self.columns(0, 8, 0, 5);
    }

    /// The part of `CastleEntrance` and `CastleStalkRoom` that is the same.
    fn castle_hall_shell(&mut self) {
        self.bricks(0, 3, 0, 12, 4, 12);
        self.air(0, 5, 0, 12, 13, 12);
        self.bricks(0, 5, 0, 1, 12, 12);
        self.bricks(11, 5, 0, 12, 12, 12);
        self.bricks(2, 5, 11, 4, 12, 12);
        self.bricks(8, 5, 11, 10, 12, 12);
        self.bricks(5, 9, 11, 7, 12, 12);
        self.bricks(2, 5, 0, 4, 12, 1);
        self.bricks(8, 5, 0, 10, 12, 1);
        self.bricks(5, 9, 0, 7, 12, 1);
        self.bricks(2, 11, 2, 10, 12, 10);
    }

    fn castle_hall_rails(&mut self) {
        let we = self.s.fence(WEST | EAST);
        let ns = self.s.fence(NORTH | SOUTH);
        let bricks = self.s.bricks;
        let mut i = 1;
        while i <= 11 {
            self.fill(i, 10, 0, i, 11, 0, we);
            self.fill(i, 10, 12, i, 11, 12, we);
            self.fill(0, 10, i, 0, 11, i, ns);
            self.fill(12, 10, i, 12, 11, i, ns);
            self.place(bricks, i, 13, 0);
            self.place(bricks, i, 13, 12);
            self.place(bricks, 0, 13, i);
            self.place(bricks, 12, 13, i);
            if i != 11 {
                self.place(we, i + 1, 13, 0);
                self.place(we, i + 1, 13, 12);
                self.place(ns, 0, 13, i + 1);
                self.place(ns, 12, 13, i + 1);
            }
            i += 2;
        }
        let ne = self.s.fence(NORTH | EAST);
        let se = self.s.fence(SOUTH | EAST);
        let sw = self.s.fence(SOUTH | WEST);
        let nw = self.s.fence(NORTH | WEST);
        self.place(ne, 0, 13, 0);
        self.place(se, 0, 13, 12);
        self.place(sw, 12, 13, 12);
        self.place(nw, 12, 13, 0);
    }

    fn castle_hall_floor(&mut self) {
        self.bricks(4, 2, 0, 8, 2, 12);
        self.bricks(0, 2, 4, 12, 2, 8);
        self.bricks(4, 0, 0, 8, 1, 3);
        self.bricks(4, 0, 9, 8, 1, 12);
        self.bricks(0, 0, 4, 3, 1, 8);
        self.bricks(9, 0, 4, 12, 1, 8);
        for x in 4..=8 {
            for z in 0..=2 {
                self.column(x, z);
                self.column(x, 12 - z);
            }
        }
        for x in 0..=2 {
            for z in 4..=8 {
                self.column(x, z);
                self.column(12 - x, z);
            }
        }
    }

    fn castle_entrance(&mut self) {
        self.castle_hall_shell();
        let plain = self.s.fence(0);
        self.fill(5, 8, 0, 7, 8, 0, plain);
        self.castle_hall_rails();
        let nsw = self.s.fence(NORTH | SOUTH | WEST);
        let nse = self.s.fence(NORTH | SOUTH | EAST);
        let mut z = 3;
        while z <= 9 {
            self.fill(1, 7, z, 1, 8, z, nsw);
            self.fill(11, 7, z, 11, 8, z, nse);
            z += 2;
        }
        self.castle_hall_floor();
        self.bricks(5, 5, 5, 7, 5, 7);
        self.air(6, 1, 6, 6, 4, 6);
        let bricks = self.s.bricks;
        self.place(bricks, 6, 0, 6);
        let lava = self.s.lava;
        self.place(lava, 6, 5, 6);
    }

    fn stalk_room(&mut self) {
        self.castle_hall_shell();
        self.castle_hall_rails();
        let nsw = self.s.fence(NORTH | SOUTH | WEST);
        let nse = self.s.fence(NORTH | SOUTH | EAST);
        let mut z = 3;
        while z <= 9 {
            self.fill(1, 7, z, 1, 8, z, nsw);
            self.fill(11, 7, z, 11, 8, z, nse);
            z += 2;
        }
        let stairs = self.stairs(Dir::North);
        for i in 0..=6 {
            let z = i + 4;
            for x in 5..=7 {
                self.place(stairs, x, 5 + i, z);
            }
            if (5..=8).contains(&z) {
                self.bricks(5, 5, z, 7, i + 4, z);
            } else if (9..=10).contains(&z) {
                self.bricks(5, 8, z, 7, i + 4, z);
            }
            if i >= 1 {
                self.air(5, 6 + i, z, 7, 9 + i, z);
            }
        }
        for x in 5..=7 {
            self.place(stairs, x, 12, 11);
        }
        self.fill(5, 6, 7, 5, 7, 7, nse);
        self.fill(7, 6, 7, 7, 7, 7, nsw);
        self.air(5, 13, 12, 7, 13, 12);
        self.bricks(2, 5, 2, 3, 5, 3);
        self.bricks(2, 5, 9, 3, 5, 10);
        self.bricks(2, 5, 4, 2, 5, 8);
        self.bricks(9, 5, 2, 10, 5, 3);
        self.bricks(9, 5, 9, 10, 5, 10);
        self.bricks(10, 5, 4, 10, 5, 8);
        let east = self.stairs(Dir::East);
        let west = self.stairs(Dir::West);
        for z in [2, 3, 9, 10] {
            self.place(west, 4, 5, z);
            self.place(east, 8, 5, z);
        }
        let (soul, wart) = (self.s.soul_sand, self.s.wart);
        self.fill(3, 4, 4, 4, 4, 8, soul);
        self.fill(8, 4, 4, 9, 4, 8, soul);
        self.fill(3, 5, 4, 4, 5, 8, wart);
        self.fill(8, 5, 4, 9, 5, 8, wart);
        self.castle_hall_floor();
    }

    fn corridor_crossing(&mut self) {
        self.bricks(0, 0, 0, 4, 1, 4);
        self.air(0, 2, 0, 4, 5, 4);
        self.bricks(0, 2, 0, 0, 5, 0);
        self.bricks(4, 2, 0, 4, 5, 0);
        self.bricks(0, 2, 4, 0, 5, 4);
        self.bricks(4, 2, 4, 4, 5, 4);
        self.bricks(0, 6, 0, 4, 6, 4);
        self.columns(0, 4, 0, 4);
    }

    fn corridor_left(&mut self) {
        self.bricks(0, 0, 0, 4, 1, 4);
        self.air(0, 2, 0, 4, 5, 4);
        let we = self.s.fence(WEST | EAST);
        let ns = self.s.fence(NORTH | SOUTH);
        self.bricks(4, 2, 0, 4, 5, 4);
        self.fill(4, 3, 1, 4, 4, 1, ns);
        self.fill(4, 3, 3, 4, 4, 3, ns);
        self.bricks(0, 2, 0, 0, 5, 0);
        self.bricks(0, 2, 4, 3, 5, 4);
        self.fill(1, 3, 4, 1, 4, 4, we);
        self.fill(3, 3, 4, 3, 4, 4, we);
        if self.piece.chest && self.inside(3, 2, 3) {
            self.chest(3, 2, 3);
        }
        self.bricks(0, 6, 0, 4, 6, 4);
        self.columns(0, 4, 0, 4);
    }

    fn corridor_straight(&mut self) {
        self.bricks(0, 0, 0, 4, 1, 4);
        self.air(0, 2, 0, 4, 5, 4);
        let ns = self.s.fence(NORTH | SOUTH);
        self.bricks(0, 2, 0, 0, 5, 4);
        self.bricks(4, 2, 0, 4, 5, 4);
        self.fill(0, 3, 1, 0, 4, 1, ns);
        self.fill(0, 3, 3, 0, 4, 3, ns);
        self.fill(4, 3, 1, 4, 4, 1, ns);
        self.fill(4, 3, 3, 4, 4, 3, ns);
        self.bricks(0, 6, 0, 4, 6, 4);
        self.columns(0, 4, 0, 4);
    }

    fn corridor_right(&mut self) {
        self.bricks(0, 0, 0, 4, 1, 4);
        self.air(0, 2, 0, 4, 5, 4);
        let we = self.s.fence(WEST | EAST);
        let ns = self.s.fence(NORTH | SOUTH);
        self.bricks(0, 2, 0, 0, 5, 4);
        self.fill(0, 3, 1, 0, 4, 1, ns);
        self.fill(0, 3, 3, 0, 4, 3, ns);
        self.bricks(4, 2, 0, 4, 5, 0);
        self.bricks(1, 2, 4, 4, 5, 4);
        self.fill(1, 3, 4, 1, 4, 4, we);
        self.fill(3, 3, 4, 3, 4, 4, we);
        if self.piece.chest && self.inside(1, 2, 3) {
            self.chest(1, 2, 3);
        }
        self.bricks(0, 6, 0, 4, 6, 4);
        self.columns(0, 4, 0, 4);
    }

    fn throne(&mut self) {
        self.air(0, 2, 0, 6, 7, 7);
        self.bricks(1, 0, 0, 5, 1, 7);
        self.bricks(1, 2, 1, 5, 2, 7);
        self.bricks(1, 3, 2, 5, 3, 7);
        self.bricks(1, 4, 3, 5, 4, 7);
        self.bricks(1, 2, 0, 1, 4, 2);
        self.bricks(5, 2, 0, 5, 4, 2);
        self.bricks(1, 5, 2, 1, 5, 3);
        self.bricks(5, 5, 2, 5, 5, 3);
        self.bricks(0, 5, 3, 0, 5, 8);
        self.bricks(6, 5, 3, 6, 5, 8);
        self.bricks(1, 5, 8, 5, 5, 8);
        let we = self.s.fence(WEST | EAST);
        let ns = self.s.fence(NORTH | SOUTH);
        let w = self.s.fence(WEST);
        let e = self.s.fence(EAST);
        self.place(w, 1, 6, 3);
        self.place(e, 5, 6, 3);
        let en = self.s.fence(EAST | NORTH);
        let wn = self.s.fence(WEST | NORTH);
        self.place(en, 0, 6, 3);
        self.place(wn, 6, 6, 3);
        self.fill(0, 6, 4, 0, 6, 7, ns);
        self.fill(6, 6, 4, 6, 6, 7, ns);
        let es = self.s.fence(EAST | SOUTH);
        let ws = self.s.fence(WEST | SOUTH);
        self.place(es, 0, 6, 8);
        self.place(ws, 6, 6, 8);
        self.fill(1, 6, 8, 5, 6, 8, we);
        self.place(e, 1, 7, 8);
        self.fill(2, 7, 8, 4, 7, 8, we);
        self.place(w, 5, 7, 8);
        self.place(e, 2, 8, 8);
        self.place(we, 3, 8, 8);
        self.place(w, 4, 8, 8);
        if self.inside(3, 5, 5) {
            self.spawner(3, 5, 5);
        }
        self.columns(0, 6, 0, 6);
    }

    fn room_crossing(&mut self) {
        self.bricks(0, 0, 0, 6, 1, 6);
        self.air(0, 2, 0, 6, 7, 6);
        self.bricks(0, 2, 0, 1, 6, 0);
        self.bricks(0, 2, 6, 1, 6, 6);
        self.bricks(5, 2, 0, 6, 6, 0);
        self.bricks(5, 2, 6, 6, 6, 6);
        self.bricks(0, 2, 0, 0, 6, 1);
        self.bricks(0, 2, 5, 0, 6, 6);
        self.bricks(6, 2, 0, 6, 6, 1);
        self.bricks(6, 2, 5, 6, 6, 6);
        let we = self.s.fence(WEST | EAST);
        let ns = self.s.fence(NORTH | SOUTH);
        self.bricks(2, 6, 0, 4, 6, 0);
        self.fill(2, 5, 0, 4, 5, 0, we);
        self.bricks(2, 6, 6, 4, 6, 6);
        self.fill(2, 5, 6, 4, 5, 6, we);
        self.bricks(0, 6, 2, 0, 6, 4);
        self.fill(0, 5, 2, 0, 5, 4, ns);
        self.bricks(6, 6, 2, 6, 6, 4);
        self.fill(6, 5, 2, 6, 5, 4, ns);
        self.columns(0, 6, 0, 6);
    }

    fn stairs_room(&mut self) {
        self.bricks(0, 0, 0, 6, 1, 6);
        self.air(0, 2, 0, 6, 10, 6);
        self.bricks(0, 2, 0, 1, 8, 0);
        self.bricks(5, 2, 0, 6, 8, 0);
        self.bricks(0, 2, 1, 0, 8, 6);
        self.bricks(6, 2, 1, 6, 8, 6);
        self.bricks(1, 2, 6, 5, 8, 6);
        let we = self.s.fence(WEST | EAST);
        let ns = self.s.fence(NORTH | SOUTH);
        self.fill(0, 3, 2, 0, 5, 4, ns);
        self.fill(6, 3, 2, 6, 5, 2, ns);
        self.fill(6, 3, 4, 6, 5, 4, ns);
        let bricks = self.s.bricks;
        self.place(bricks, 5, 2, 5);
        self.bricks(4, 2, 5, 4, 3, 5);
        self.bricks(3, 2, 5, 3, 4, 5);
        self.bricks(2, 2, 5, 2, 5, 5);
        self.bricks(1, 2, 5, 1, 6, 5);
        self.bricks(1, 7, 1, 5, 7, 4);
        self.air(6, 8, 2, 6, 8, 4);
        self.bricks(2, 6, 0, 4, 8, 0);
        self.fill(2, 5, 0, 4, 5, 0, we);
        self.columns(0, 6, 0, 6);
    }
}

/// Places every part of the fortress `pieces` that lies in the chunk of `writer`.
pub(super) fn place_chunk(pieces: &[PlacedPiece], writer: &mut ChunkWriter<'_>) {
    let (cx0, cz0) = (writer.chunk_x * 16, writer.chunk_z * 16);
    for piece in pieces {
        let b = piece.bounds;
        if b[3] < cx0 || b[0] > cx0 + 15 || b[5] < cz0 || b[2] > cz0 + 15 {
            continue;
        }
        let (rotation, mirror) = rotation_and_mirror(piece.dir);
        let mut placer = Placer {
            out: writer,
            piece: *piece,
            s: States::new(rotation, mirror),
        };
        match piece.kind {
            Kind::BridgeCrossing => placer.bridge_crossing(),
            Kind::BridgeEnd => placer.bridge_end(),
            Kind::BridgeStraight => placer.bridge_straight(),
            Kind::CorridorStairs => placer.corridor_stairs(),
            Kind::CorridorBalcony => placer.corridor_balcony(),
            Kind::Entrance => placer.castle_entrance(),
            Kind::StalkRoom => placer.stalk_room(),
            Kind::CorridorCrossing => placer.corridor_crossing(),
            Kind::CorridorLeft => placer.corridor_left(),
            Kind::CorridorStraight => placer.corridor_straight(),
            Kind::CorridorRight => placer.corridor_right(),
            Kind::Throne => placer.throne(),
            Kind::RoomCrossing => placer.room_crossing(),
            Kind::StairsRoom => placer.stairs_room(),
        }
    }
}

/// The connection of a `nether_brick_fence` to a neighbour (`FenceBlock.connectsTo`): another
/// nether brick fence, or a block whose face towards the fence is sturdy. `direction` is the
/// step from the fence to the neighbour.
pub(super) fn fence_connects(neighbour: u16, direction: Dir) -> bool {
    let Some((name, props)) = ferrite_data::blocks::state(neighbour) else {
        return false;
    };
    match name {
        "minecraft:nether_brick_fence" => true,
        "minecraft:nether_bricks"
        | "minecraft:red_nether_bricks"
        | "minecraft:netherrack"
        | "minecraft:bedrock"
        | "minecraft:glowstone"
        | "minecraft:soul_soil"
        | "minecraft:soul_sand"
        | "minecraft:bone_block"
        | "minecraft:gravel"
        | "minecraft:magma_block"
        | "minecraft:basalt"
        | "minecraft:blackstone"
        | "minecraft:nether_quartz_ore"
        | "minecraft:nether_gold_ore"
        | "minecraft:ancient_debris"
        | "minecraft:crimson_nylium"
        | "minecraft:warped_nylium"
        | "minecraft:nether_wart_block"
        | "minecraft:warped_wart_block"
        | "minecraft:shroomlight" => true,
        "minecraft:nether_brick_stairs" => {
            // A stair's `facing` is the side of its tall back, which is its full face; the
            // fence sits on the opposite side of the step from the neighbour to the fence.
            let facing = props
                .iter()
                .find(|(k, _)| *k == "facing")
                .map(|(_, v)| *v)
                .unwrap_or("north");
            let towards_fence = match direction {
                Dir::North => "south",
                Dir::East => "west",
                Dir::South => "north",
                Dir::West => "east",
            };
            facing == towards_fence
        }
        _ => false,
    }
}
