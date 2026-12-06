//! Piece boxes of woodland mansions, after vanilla `WoodlandMansionPieces` (room grid, outer
//! walls, roofs and furnished rooms) and `WoodlandMansionStructure`.

use super::fortress::Legacy;
use super::{Dimension, RustGenerator};

// Horizontal directions in vanilla's `Direction.Plane.HORIZONTAL` order; `UP` marks a secret door.
const N: u8 = 0;
const E: u8 = 1;
const S: u8 = 2;
const W: u8 = 3;
const UP: u8 = 4;

// Rotations by quarter turns clockwise.
const CW90: u8 = 1;
const CW180: u8 = 2;
const CCW90: u8 = 3;

const MIRROR_NONE: u8 = 0;
const LEFT_RIGHT: u8 = 1;
const FRONT_BACK: u8 = 2;

type Pos = [i32; 3];

fn step(direction: u8) -> (i32, i32) {
    match direction & 3 {
        N => (0, -1),
        E => (1, 0),
        S => (0, 1),
        _ => (-1, 0),
    }
}

fn clockwise(direction: u8) -> u8 {
    (direction + 1) & 3
}

fn counter_clockwise(direction: u8) -> u8 {
    (direction + 3) & 3
}

fn opposite(direction: u8) -> u8 {
    (direction + 2) & 3
}

/// `Direction.from2DDataValue`: south, west, north, east.
fn from_2d(value: i32) -> u8 {
    [S, W, N, E][(value % 4).unsigned_abs() as usize]
}

/// `Rotation.rotate(Direction)`.
fn rotate(rotation: u8, direction: u8) -> u8 {
    (direction + rotation) & 3
}

fn relative(pos: Pos, rotation: u8, direction: u8, amount: i32) -> Pos {
    let (dx, dz) = step(rotate(rotation, direction));
    [pos[0] + dx * amount, pos[1], pos[2] + dz * amount]
}

fn above(pos: Pos, amount: i32) -> Pos {
    [pos[0], pos[1] + amount, pos[2]]
}

/// `BlockPos.rotate(Rotation)` around the origin.
fn rotate_pos(pos: Pos, rotation: u8) -> Pos {
    match rotation & 3 {
        1 => [-pos[2], pos[1], pos[0]],
        2 => [-pos[0], pos[1], -pos[2]],
        3 => [pos[2], pos[1], -pos[0]],
        _ => pos,
    }
}

struct SimpleGrid {
    cells: Vec<Vec<i32>>,
    width: i32,
    height: i32,
    outside: i32,
}

impl SimpleGrid {
    fn new(width: i32, height: i32, outside: i32) -> Self {
        Self {
            cells: vec![vec![0; height as usize]; width as usize],
            width,
            height,
            outside,
        }
    }

    fn set(&mut self, x: i32, y: i32, value: i32) {
        if x >= 0 && x < self.width && y >= 0 && y < self.height {
            self.cells[x as usize][y as usize] = value;
        }
    }

    fn set_area(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, value: i32) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set(x, y, value);
            }
        }
    }

    fn get(&self, x: i32, y: i32) -> i32 {
        if x >= 0 && x < self.width && y >= 0 && y < self.height {
            self.cells[x as usize][y as usize]
        } else {
            self.outside
        }
    }

    fn set_if(&mut self, x: i32, y: i32, if_value: i32, value: i32) {
        if self.get(x, y) == if_value {
            self.set(x, y, value);
        }
    }

    fn edges_to(&self, x: i32, y: i32, value: i32) -> bool {
        self.get(x - 1, y) == value
            || self.get(x + 1, y) == value
            || self.get(x, y + 1) == value
            || self.get(x, y - 1) == value
    }
}

fn is_house(grid: &SimpleGrid, x: i32, y: i32) -> bool {
    matches!(grid.get(x, y), 1..=4)
}

struct MansionGrid {
    random: Legacy,
    base: SimpleGrid,
    third: SimpleGrid,
    floors: [SimpleGrid; 3],
    entrance_x: i32,
    entrance_y: i32,
}

impl MansionGrid {
    fn new(random: Legacy) -> Self {
        let (entrance_x, entrance_y) = (7, 4);
        let mut base = SimpleGrid::new(11, 11, 5);
        base.set_area(entrance_x, entrance_y, entrance_x + 1, entrance_y + 1, 3);
        base.set_area(
            entrance_x - 1,
            entrance_y,
            entrance_x - 1,
            entrance_y + 1,
            2,
        );
        base.set_area(
            entrance_x + 2,
            entrance_y - 2,
            entrance_x + 3,
            entrance_y + 3,
            5,
        );
        base.set_area(
            entrance_x + 1,
            entrance_y - 2,
            entrance_x + 1,
            entrance_y - 1,
            1,
        );
        base.set_area(
            entrance_x + 1,
            entrance_y + 2,
            entrance_x + 1,
            entrance_y + 3,
            1,
        );
        base.set(entrance_x - 1, entrance_y - 1, 1);
        base.set(entrance_x - 1, entrance_y + 2, 1);
        base.set_area(0, 0, 11, 1, 5);
        base.set_area(0, 9, 11, 11, 5);
        let mut grid = Self {
            random,
            third: SimpleGrid::new(11, 11, 5),
            floors: [
                SimpleGrid::new(11, 11, 5),
                SimpleGrid::new(11, 11, 5),
                SimpleGrid::new(11, 11, 5),
            ],
            base,
            entrance_x,
            entrance_y,
        };
        let mut base = std::mem::replace(&mut grid.base, SimpleGrid::new(0, 0, 0));
        grid.recursive_corridor(&mut base, entrance_x, entrance_y - 2, W, 6);
        grid.recursive_corridor(&mut base, entrance_x, entrance_y + 3, W, 6);
        grid.recursive_corridor(&mut base, entrance_x - 2, entrance_y - 1, W, 3);
        grid.recursive_corridor(&mut base, entrance_x - 2, entrance_y + 2, W, 3);
        while Self::clean_edges(&mut base) {}
        let mut floor0 = SimpleGrid::new(11, 11, 5);
        let mut floor1 = SimpleGrid::new(11, 11, 5);
        grid.identify_rooms(&base, &mut floor0);
        grid.identify_rooms(&base, &mut floor1);
        floor0.set_area(
            entrance_x + 1,
            entrance_y,
            entrance_x + 1,
            entrance_y + 1,
            8_388_608,
        );
        floor1.set_area(
            entrance_x + 1,
            entrance_y,
            entrance_x + 1,
            entrance_y + 1,
            8_388_608,
        );
        grid.base = base;
        grid.floors = [floor0, floor1, SimpleGrid::new(11, 11, 5)];
        grid.third = SimpleGrid::new(grid.base.width, grid.base.height, 5);
        grid.setup_third_floor();
        let mut floor2 = std::mem::replace(&mut grid.floors[2], SimpleGrid::new(0, 0, 0));
        let third = std::mem::replace(&mut grid.third, SimpleGrid::new(0, 0, 0));
        grid.identify_rooms(&third, &mut floor2);
        grid.third = third;
        grid.floors[2] = floor2;
        grid
    }

    fn is_room_id(&self, x: i32, y: i32, floor: usize, room_id: i32) -> bool {
        self.floors[floor].get(x, y) & 65535 == room_id
    }

    fn room_direction_1x2(&self, x: i32, y: i32, floor: usize, room_id: i32) -> Option<u8> {
        (0..4u8).find(|&d| {
            let (dx, dz) = step(d);
            self.is_room_id(x + dx, y + dz, floor, room_id)
        })
    }

    fn recursive_corridor(
        &mut self,
        grid: &mut SimpleGrid,
        x: i32,
        y: i32,
        heading: u8,
        depth: i32,
    ) {
        if depth <= 0 {
            return;
        }
        let (hx, hz) = step(heading);
        grid.set(x, y, 1);
        grid.set_if(x + hx, y + hz, 0, 1);
        for _ in 0..8 {
            let next = from_2d(self.random.next_int(4));
            if next != opposite(heading) && (next != E || self.random.next(1) == 0) {
                let (nx, nz) = step(next);
                let (bx, by) = (x + hx, y + hz);
                if grid.get(bx + nx, by + nz) == 0 && grid.get(bx + nx * 2, by + nz * 2) == 0 {
                    self.recursive_corridor(grid, x + hx + nx, y + hz + nz, next, depth - 1);
                    break;
                }
            }
        }
        let (cx, cz) = step(clockwise(heading));
        let (ax, az) = step(counter_clockwise(heading));
        grid.set_if(x + cx, y + cz, 0, 2);
        grid.set_if(x + ax, y + az, 0, 2);
        grid.set_if(x + hx + cx, y + hz + cz, 0, 2);
        grid.set_if(x + hx + ax, y + hz + az, 0, 2);
        grid.set_if(x + hx * 2, y + hz * 2, 0, 2);
        grid.set_if(x + cx * 2, y + cz * 2, 0, 2);
        grid.set_if(x + ax * 2, y + az * 2, 0, 2);
    }

    fn clean_edges(grid: &mut SimpleGrid) -> bool {
        let mut touched = false;
        for y in 0..grid.height {
            for x in 0..grid.width {
                if grid.get(x, y) != 0 {
                    continue;
                }
                let direct = i32::from(is_house(grid, x + 1, y))
                    + i32::from(is_house(grid, x - 1, y))
                    + i32::from(is_house(grid, x, y + 1))
                    + i32::from(is_house(grid, x, y - 1));
                if direct >= 3 {
                    grid.set(x, y, 2);
                    touched = true;
                } else if direct == 2 {
                    let diagonal = i32::from(is_house(grid, x + 1, y + 1))
                        + i32::from(is_house(grid, x - 1, y + 1))
                        + i32::from(is_house(grid, x + 1, y - 1))
                        + i32::from(is_house(grid, x - 1, y - 1));
                    if diagonal <= 1 {
                        grid.set(x, y, 2);
                        touched = true;
                    }
                }
            }
        }
        touched
    }

    fn setup_third_floor(&mut self) {
        let mut potential = Vec::new();
        for y in 0..self.third.height {
            for x in 0..self.third.width {
                let data = self.floors[1].get(x, y);
                if data & 983_040 == 131_072 && data & 2_097_152 == 2_097_152 {
                    potential.push((x, y));
                }
            }
        }
        let (width, height) = (self.third.width, self.third.height);
        if potential.is_empty() {
            self.third.set_area(0, 0, width, height, 5);
            return;
        }
        let (px, py) = potential[self.random.next_int(potential.len() as i32) as usize];
        let data = self.floors[1].get(px, py);
        self.floors[1].set(px, py, data | 4_194_304);
        let direction = self
            .room_direction_1x2(px, py, 1, data & 65535)
            .expect("a 1x2 room has a partner");
        let (dx, dz) = step(direction);
        let (end_x, end_y) = (px + dx, py + dz);
        for y in 0..height {
            for x in 0..width {
                if !is_house(&self.base, x, y) {
                    self.third.set(x, y, 5);
                } else if x == px && y == py {
                    self.third.set(x, y, 3);
                } else if x == end_x && y == end_y {
                    self.third.set(x, y, 3);
                    self.floors[2].set(x, y, 8_388_608);
                }
            }
        }
        let corridors: Vec<u8> = (0..4u8)
            .filter(|&d| {
                let (sx, sz) = step(d);
                self.third.get(end_x + sx, end_y + sz) == 0
            })
            .collect();
        if corridors.is_empty() {
            self.third.set_area(0, 0, width, height, 5);
            self.floors[1].set(px, py, data);
        } else {
            let corridor = corridors[self.random.next_int(corridors.len() as i32) as usize];
            let (sx, sz) = step(corridor);
            let mut third = std::mem::replace(&mut self.third, SimpleGrid::new(0, 0, 0));
            self.recursive_corridor(&mut third, end_x + sx, end_y + sz, corridor, 4);
            while Self::clean_edges(&mut third) {}
            self.third = third;
        }
    }

    fn identify_rooms(&mut self, from: &SimpleGrid, rooms: &mut SimpleGrid) {
        let mut positions = Vec::new();
        for y in 0..from.height {
            for x in 0..from.width {
                if from.get(x, y) == 2 {
                    positions.push((x, y));
                }
            }
        }
        // `Util.shuffle`
        for i in (2..=positions.len()).rev() {
            let swap = self.random.next_int(i as i32) as usize;
            positions.swap(i - 1, swap);
        }
        let mut room_id = 10;
        for (xx, y) in positions {
            if rooms.get(xx, y) != 0 {
                continue;
            }
            let (mut x0, mut x1, mut y0, mut y1) = (xx, xx, y, y);
            let mut kind = 65536;
            if rooms.get(xx + 1, y) == 0
                && rooms.get(xx, y + 1) == 0
                && rooms.get(xx + 1, y + 1) == 0
                && from.get(xx + 1, y) == 2
                && from.get(xx, y + 1) == 2
                && from.get(xx + 1, y + 1) == 2
            {
                x1 = xx + 1;
                y1 = y + 1;
                kind = 262_144;
            } else if rooms.get(xx - 1, y) == 0
                && rooms.get(xx, y + 1) == 0
                && rooms.get(xx - 1, y + 1) == 0
                && from.get(xx - 1, y) == 2
                && from.get(xx, y + 1) == 2
                && from.get(xx - 1, y + 1) == 2
            {
                x0 = xx - 1;
                y1 = y + 1;
                kind = 262_144;
            } else if rooms.get(xx - 1, y) == 0
                && rooms.get(xx, y - 1) == 0
                && rooms.get(xx - 1, y - 1) == 0
                && from.get(xx - 1, y) == 2
                && from.get(xx, y - 1) == 2
                && from.get(xx - 1, y - 1) == 2
            {
                x0 = xx - 1;
                y0 = y - 1;
                kind = 262_144;
            } else if rooms.get(xx + 1, y) == 0 && from.get(xx + 1, y) == 2 {
                x1 = xx + 1;
                kind = 131_072;
            } else if rooms.get(xx, y + 1) == 0 && from.get(xx, y + 1) == 2 {
                y1 = y + 1;
                kind = 131_072;
            } else if rooms.get(xx - 1, y) == 0 && from.get(xx - 1, y) == 2 {
                x0 = xx - 1;
                kind = 131_072;
            } else if rooms.get(xx, y - 1) == 0 && from.get(xx, y - 1) == 2 {
                y0 = y - 1;
                kind = 131_072;
            }
            let mut door_x = if self.random.next(1) != 0 { x0 } else { x1 };
            let mut door_y = if self.random.next(1) != 0 { y0 } else { y1 };
            let mut door_flag = 2_097_152;
            if !from.edges_to(door_x, door_y, 1) {
                door_x = if door_x == x0 { x1 } else { x0 };
                door_y = if door_y == y0 { y1 } else { y0 };
                if !from.edges_to(door_x, door_y, 1) {
                    door_y = if door_y == y0 { y1 } else { y0 };
                    if !from.edges_to(door_x, door_y, 1) {
                        door_x = if door_x == x0 { x1 } else { x0 };
                        door_y = if door_y == y0 { y1 } else { y0 };
                        if !from.edges_to(door_x, door_y, 1) {
                            door_flag = 0;
                            door_x = x0;
                            door_y = y0;
                        }
                    }
                }
            }
            for ry in y0..=y1 {
                for rx in x0..=x1 {
                    if rx == door_x && ry == door_y {
                        rooms.set(rx, ry, 1_048_576 | door_flag | kind | room_id);
                    } else {
                        rooms.set(rx, ry, kind | room_id);
                    }
                }
            }
            room_id += 1;
        }
    }
}

#[derive(Clone)]
struct Placement {
    position: Pos,
    rotation: u8,
    wall: &'static str,
}

/// Which furnishing set a floor uses (`FirstFloorRoomCollection` / `SecondFloorRoomCollection`;
/// the third floor shares the second's).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Floor {
    First,
    Upper,
}

impl Floor {
    fn room_1x1(self, random: &mut Legacy) -> String {
        format!(
            "1x1_{}{}",
            if self == Floor::First { "a" } else { "b" },
            random.next_int(5) + 1
        )
    }

    fn room_1x1_secret(random: &mut Legacy) -> String {
        format!("1x1_as{}", random.next_int(4) + 1)
    }

    fn side_entrance(self, random: &mut Legacy, stairs: bool) -> String {
        if self == Floor::First {
            format!("1x2_a{}", random.next_int(9) + 1)
        } else if stairs {
            "1x2_c_stairs".into()
        } else {
            format!("1x2_c{}", random.next_int(4) + 1)
        }
    }

    fn front_entrance(self, random: &mut Legacy, stairs: bool) -> String {
        if self == Floor::First {
            format!("1x2_b{}", random.next_int(5) + 1)
        } else if stairs {
            "1x2_d_stairs".into()
        } else {
            format!("1x2_d{}", random.next_int(5) + 1)
        }
    }

    fn secret_1x2(self, random: &mut Legacy) -> String {
        if self == Floor::First {
            format!("1x2_s{}", random.next_int(2) + 1)
        } else {
            format!("1x2_se{}", random.next_int(1) + 1)
        }
    }

    fn room_2x2(self, random: &mut Legacy) -> String {
        if self == Floor::First {
            format!("2x2_a{}", random.next_int(4) + 1)
        } else {
            format!("2x2_b{}", random.next_int(5) + 1)
        }
    }
}

struct Placer<'a> {
    generator: &'a RustGenerator,
    random: Legacy,
    pieces: Vec<super::pieces::TemplatePiece>,
    missing: bool,
    start_x: i32,
    start_y: i32,
}

impl Placer<'_> {
    /// `new WoodlandMansionPiece(...)`: the template's bounding box at the position.
    fn add(&mut self, name: &str, pos: Pos, rotation: u8, mirror: u8) {
        let location = format!("woodland_mansion/{name}");
        let Some(size) = self.generator.assembly.template_size(&location) else {
            self.missing = true;
            return;
        };
        let transform = |p: [i32; 3]| {
            let (mut x, z0) = (p[0], p[2]);
            let mut z = z0;
            if mirror == LEFT_RIGHT {
                z = -z;
            } else if mirror == FRONT_BACK {
                x = -x;
            }
            rotate_pos([x, p[1], z], rotation)
        };
        let a = transform([0, 0, 0]);
        let b = transform([size[0] - 1, size[1] - 1, size[2] - 1]);
        let bounds = [
            a[0].min(b[0]) + pos[0],
            a[1].min(b[1]) + pos[1],
            a[2].min(b[2]) + pos[2],
            a[0].max(b[0]) + pos[0],
            a[1].max(b[1]) + pos[1],
            a[2].max(b[2]) + pos[2],
        ];
        self.pieces.push(super::pieces::TemplatePiece {
            location,
            origin: pos,
            rotation,
            mirror,
            pivot: [0, 0],
            bounds,
            snap_to_surface: false,
            ocean_floor: false,
            mossiness: 0.0,
            air_pocket: false,
            ruined_portal: false,
            overgrown: false,
            cold: false,
            vines: false,
            replace_with_blackstone: false,
            in_nether: false,
            feature_index: 0,
        });
    }

    fn piece(&mut self, name: &str, pos: Pos, rotation: u8) {
        self.add(name, pos, rotation, MIRROR_NONE);
    }

    fn create_mansion(&mut self, origin: Pos, rotation: u8, mansion: &MansionGrid) {
        let mut data = Placement {
            position: origin,
            rotation,
            wall: "wall_flat",
        };
        // `entrance`
        self.piece(
            "entrance",
            relative(data.position, data.rotation, W, 9),
            data.rotation,
        );
        data.position = relative(data.position, data.rotation, S, 16);
        let mut second = Placement {
            position: above(data.position, 8),
            rotation: data.rotation,
            wall: "wall_window",
        };
        let base = &mansion.base;
        let third = &mansion.third;
        self.start_x = mansion.entrance_x + 1;
        self.start_y = mansion.entrance_y + 1;
        let (end_x, end_y) = (mansion.entrance_x + 1, mansion.entrance_y);
        self.traverse_outer_walls(&mut data, base, S, self.start_x, self.start_y, end_x, end_y);
        self.traverse_outer_walls(
            &mut second,
            base,
            S,
            self.start_x,
            self.start_y,
            end_x,
            end_y,
        );
        let mut third_data = Placement {
            position: above(data.position, 19),
            rotation: data.rotation,
            wall: "wall_window",
        };
        let mut done = false;
        let mut y = 0;
        while y < third.height && !done {
            let mut x = third.width - 1;
            while x >= 0 && !done {
                if is_house(third, x, y) {
                    third_data.position =
                        relative(third_data.position, rotation, S, 8 + (y - self.start_y) * 8);
                    third_data.position =
                        relative(third_data.position, rotation, E, (x - self.start_x) * 8);
                    self.traverse_wall_piece(&mut third_data);
                    self.traverse_outer_walls(&mut third_data, third, S, x, y, x, y);
                    done = true;
                }
                x -= 1;
            }
            y += 1;
        }
        self.create_roof(above(origin, 16), rotation, base, Some(third));
        self.create_roof(above(origin, 27), rotation, third, None);

        let collections = [Floor::First, Floor::Upper, Floor::Upper];
        for floor_num in 0..3usize {
            let floor_origin = above(
                origin,
                8 * floor_num as i32 + if floor_num == 2 { 3 } else { 0 },
            );
            let rooms = &mansion.floors[floor_num];
            let grid = if floor_num == 2 { third } else { base };
            let south_piece = if floor_num == 0 {
                "carpet_south_1"
            } else {
                "carpet_south_2"
            };
            let west_piece = if floor_num == 0 {
                "carpet_west_1"
            } else {
                "carpet_west_2"
            };
            for y in 0..grid.height {
                for x in 0..grid.width {
                    if grid.get(x, y) != 1 {
                        continue;
                    }
                    let mut pos = relative(floor_origin, rotation, S, 8 + (y - self.start_y) * 8);
                    pos = relative(pos, rotation, E, (x - self.start_x) * 8);
                    self.piece("corridor_floor", pos, rotation);
                    if grid.get(x, y - 1) == 1 || rooms.get(x, y - 1) & 8_388_608 == 8_388_608 {
                        self.piece(
                            "carpet_north",
                            above(relative(pos, rotation, E, 1), 1),
                            rotation,
                        );
                    }
                    if grid.get(x + 1, y) == 1 || rooms.get(x + 1, y) & 8_388_608 == 8_388_608 {
                        let p = above(relative(relative(pos, rotation, S, 1), rotation, E, 5), 1);
                        self.piece("carpet_east", p, rotation);
                    }
                    if grid.get(x, y + 1) == 1 || rooms.get(x, y + 1) & 8_388_608 == 8_388_608 {
                        let p = relative(relative(pos, rotation, S, 5), rotation, W, 1);
                        self.piece(south_piece, p, rotation);
                    }
                    if grid.get(x - 1, y) == 1 || rooms.get(x - 1, y) & 8_388_608 == 8_388_608 {
                        let p = relative(relative(pos, rotation, W, 1), rotation, N, 1);
                        self.piece(west_piece, p, rotation);
                    }
                }
            }
            let wall_piece = if floor_num == 0 {
                "indoors_wall_1"
            } else {
                "indoors_wall_2"
            };
            let door_piece = if floor_num == 0 {
                "indoors_door_1"
            } else {
                "indoors_door_2"
            };
            for y in 0..grid.height {
                for x in 0..grid.width {
                    let mut third_start = floor_num == 2 && grid.get(x, y) == 3;
                    if grid.get(x, y) != 2 && !third_start {
                        continue;
                    }
                    let room_data = rooms.get(x, y);
                    let room_type = room_data & 983_040;
                    let room_id = room_data & 65535;
                    third_start = third_start && room_data & 8_388_608 == 8_388_608;
                    let mut door_dirs = Vec::new();
                    if room_data & 2_097_152 == 2_097_152 {
                        for d in 0..4u8 {
                            let (dx, dz) = step(d);
                            if grid.get(x + dx, y + dz) == 1 {
                                door_dirs.push(d);
                            }
                        }
                    }
                    let door_dir = if !door_dirs.is_empty() {
                        Some(door_dirs[self.random.next_int(door_dirs.len() as i32) as usize])
                    } else if room_data & 1_048_576 == 1_048_576 {
                        Some(UP)
                    } else {
                        None
                    };
                    let mut room_pos =
                        relative(floor_origin, rotation, S, 8 + (y - self.start_y) * 8);
                    room_pos = relative(room_pos, rotation, E, -1 + (x - self.start_x) * 8);
                    if is_house(grid, x - 1, y) && !mansion.is_room_id(x - 1, y, floor_num, room_id)
                    {
                        let name = if door_dir == Some(W) {
                            door_piece
                        } else {
                            wall_piece
                        };
                        self.piece(name, room_pos, rotation);
                    }
                    if grid.get(x + 1, y) == 1 && !third_start {
                        let pos = relative(room_pos, rotation, E, 8);
                        let name = if door_dir == Some(E) {
                            door_piece
                        } else {
                            wall_piece
                        };
                        self.piece(name, pos, rotation);
                    }
                    if is_house(grid, x, y + 1) && !mansion.is_room_id(x, y + 1, floor_num, room_id)
                    {
                        let pos = relative(relative(room_pos, rotation, S, 7), rotation, E, 7);
                        let name = if door_dir == Some(S) {
                            door_piece
                        } else {
                            wall_piece
                        };
                        self.piece(name, pos, (rotation + CW90) & 3);
                    }
                    if grid.get(x, y - 1) == 1 && !third_start {
                        let pos = relative(relative(room_pos, rotation, N, 1), rotation, E, 7);
                        let name = if door_dir == Some(N) {
                            door_piece
                        } else {
                            wall_piece
                        };
                        self.piece(name, pos, (rotation + CW90) & 3);
                    }
                    let collection = collections[floor_num];
                    if room_type == 65536 {
                        self.add_room_1x1(room_pos, rotation, door_dir, collection);
                    } else if room_type == 131_072 && door_dir.is_some() {
                        let room_dir = mansion
                            .room_direction_1x2(x, y, floor_num, room_id)
                            .expect("a 1x2 room has a partner");
                        let stairs = room_data & 4_194_304 == 4_194_304;
                        self.add_room_1x2(
                            room_pos,
                            rotation,
                            room_dir,
                            door_dir.unwrap_or(UP),
                            collection,
                            stairs,
                        );
                    } else if room_type == 262_144 && door_dir.is_some() && door_dir != Some(UP) {
                        let door = door_dir.unwrap_or(UP);
                        let mut room_dir = clockwise(door);
                        let (dx, dz) = step(room_dir);
                        if !mansion.is_room_id(x + dx, y + dz, floor_num, room_id) {
                            room_dir = opposite(room_dir);
                        }
                        self.add_room_2x2(room_pos, rotation, room_dir, door, collection);
                    } else if room_type == 262_144 && door_dir == Some(UP) {
                        let pos = relative(room_pos, rotation, E, 1);
                        self.add("2x2_s1", pos, rotation, MIRROR_NONE);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn traverse_outer_walls(
        &mut self,
        data: &mut Placement,
        grid: &SimpleGrid,
        mut direction: u8,
        start_x: i32,
        start_y: i32,
        end_x: i32,
        end_y: i32,
    ) {
        let (mut x, mut y) = (start_x, start_y);
        let start_direction = direction;
        loop {
            let (dx, dz) = step(direction);
            let (ax, az) = step(counter_clockwise(direction));
            if !is_house(grid, x + dx, y + dz) {
                self.traverse_turn(data);
                direction = clockwise(direction);
                if x != end_x || y != end_y || start_direction != direction {
                    self.traverse_wall_piece(data);
                }
            } else if is_house(grid, x + dx + ax, y + dz + az) {
                // `traverseInnerTurn`
                data.position = relative(data.position, data.rotation, S, 6);
                data.position = relative(data.position, data.rotation, E, 8);
                data.rotation = (data.rotation + CCW90) & 3;
                x += dx;
                y += dz;
                direction = counter_clockwise(direction);
            } else {
                x += dx;
                y += dz;
                if x != end_x || y != end_y || start_direction != direction {
                    self.traverse_wall_piece(data);
                }
            }
            if x == end_x && y == end_y && start_direction == direction {
                break;
            }
        }
    }

    fn traverse_wall_piece(&mut self, data: &mut Placement) {
        let pos = relative(data.position, data.rotation, E, 7);
        self.piece(data.wall, pos, data.rotation);
        data.position = relative(data.position, data.rotation, S, 8);
    }

    fn traverse_turn(&mut self, data: &mut Placement) {
        data.position = relative(data.position, data.rotation, S, -1);
        self.piece("wall_corner", data.position, data.rotation);
        data.position = relative(data.position, data.rotation, S, -7);
        data.position = relative(data.position, data.rotation, W, -6);
        data.rotation = (data.rotation + CW90) & 3;
    }

    fn create_roof(
        &mut self,
        origin: Pos,
        rotation: u8,
        grid: &SimpleGrid,
        above_grid: Option<&SimpleGrid>,
    ) {
        let at = |s: &Self, x: i32, y: i32| {
            let p = relative(origin, rotation, S, 8 + (y - s.start_y) * 8);
            relative(p, rotation, E, (x - s.start_x) * 8)
        };
        for y in 0..grid.height {
            for x in 0..grid.width {
                let position = at(self, x, y);
                let is_above = above_grid.is_some_and(|g| is_house(g, x, y));
                if is_house(grid, x, y) && !is_above {
                    self.piece("roof", above(position, 3), rotation);
                    if !is_house(grid, x + 1, y) {
                        self.piece("roof_front", relative(position, rotation, E, 6), rotation);
                    }
                    if !is_house(grid, x - 1, y) {
                        let p = relative(relative(position, rotation, E, 0), rotation, S, 7);
                        self.piece("roof_front", p, (rotation + CW180) & 3);
                    }
                    if !is_house(grid, x, y - 1) {
                        self.piece(
                            "roof_front",
                            relative(position, rotation, W, 1),
                            (rotation + CCW90) & 3,
                        );
                    }
                    if !is_house(grid, x, y + 1) {
                        let p = relative(relative(position, rotation, E, 6), rotation, S, 6);
                        self.piece("roof_front", p, (rotation + CW90) & 3);
                    }
                }
            }
        }
        if let Some(above_grid) = above_grid {
            for y in 0..grid.height {
                for x in 0..grid.width {
                    let position = at(self, x, y);
                    let is_above = is_house(above_grid, x, y);
                    if !(is_house(grid, x, y) && is_above) {
                        continue;
                    }
                    if !is_house(grid, x + 1, y) {
                        self.piece("small_wall", relative(position, rotation, E, 7), rotation);
                    }
                    if !is_house(grid, x - 1, y) {
                        let p = relative(relative(position, rotation, W, 1), rotation, S, 6);
                        self.piece("small_wall", p, (rotation + CW180) & 3);
                    }
                    if !is_house(grid, x, y - 1) {
                        let p = relative(relative(position, rotation, W, 0), rotation, N, 1);
                        self.piece("small_wall", p, (rotation + CCW90) & 3);
                    }
                    if !is_house(grid, x, y + 1) {
                        let p = relative(relative(position, rotation, E, 6), rotation, S, 7);
                        self.piece("small_wall", p, (rotation + CW90) & 3);
                    }
                    if !is_house(grid, x + 1, y) {
                        if !is_house(grid, x, y - 1) {
                            let p = relative(relative(position, rotation, E, 7), rotation, N, 2);
                            self.piece("small_wall_corner", p, rotation);
                        }
                        if !is_house(grid, x, y + 1) {
                            let p = relative(relative(position, rotation, E, 8), rotation, S, 7);
                            self.piece("small_wall_corner", p, (rotation + CW90) & 3);
                        }
                    }
                    if !is_house(grid, x - 1, y) {
                        if !is_house(grid, x, y - 1) {
                            let p = relative(relative(position, rotation, W, 2), rotation, N, 1);
                            self.piece("small_wall_corner", p, (rotation + CCW90) & 3);
                        }
                        if !is_house(grid, x, y + 1) {
                            let p = relative(relative(position, rotation, W, 1), rotation, S, 8);
                            self.piece("small_wall_corner", p, (rotation + CW180) & 3);
                        }
                    }
                }
            }
        }
        for y in 0..grid.height {
            for x in 0..grid.width {
                let position = at(self, x, y);
                let is_above = above_grid.is_some_and(|g| is_house(g, x, y));
                if !is_house(grid, x, y) || is_above {
                    continue;
                }
                if !is_house(grid, x + 1, y) {
                    let p2 = relative(position, rotation, E, 6);
                    if !is_house(grid, x, y + 1) {
                        self.piece("roof_corner", relative(p2, rotation, S, 6), rotation);
                    } else if is_house(grid, x + 1, y + 1) {
                        self.piece("roof_inner_corner", relative(p2, rotation, S, 5), rotation);
                    }
                    if !is_house(grid, x, y - 1) {
                        self.piece("roof_corner", p2, (rotation + CCW90) & 3);
                    } else if is_house(grid, x + 1, y - 1) {
                        let p3 = relative(relative(position, rotation, E, 9), rotation, N, 2);
                        self.piece("roof_inner_corner", p3, (rotation + CW90) & 3);
                    }
                }
                if !is_house(grid, x - 1, y) {
                    let p2 = relative(relative(position, rotation, E, 0), rotation, S, 0);
                    if !is_house(grid, x, y + 1) {
                        self.piece(
                            "roof_corner",
                            relative(p2, rotation, S, 6),
                            (rotation + CW90) & 3,
                        );
                    } else if is_house(grid, x - 1, y + 1) {
                        let p3 = relative(relative(p2, rotation, S, 8), rotation, W, 3);
                        self.piece("roof_inner_corner", p3, (rotation + CCW90) & 3);
                    }
                    if !is_house(grid, x, y - 1) {
                        self.piece("roof_corner", p2, (rotation + CW180) & 3);
                    } else if is_house(grid, x - 1, y - 1) {
                        self.piece(
                            "roof_inner_corner",
                            relative(p2, rotation, S, 1),
                            (rotation + CW180) & 3,
                        );
                    }
                }
            }
        }
    }

    fn add_room_1x1(&mut self, room_pos: Pos, rotation: u8, door_dir: Option<u8>, floor: Floor) {
        let mut piece_rotation = 0u8;
        let mut name = floor.room_1x1(&mut self.random);
        if door_dir != Some(E) {
            match door_dir {
                Some(N) => piece_rotation = (piece_rotation + CCW90) & 3,
                Some(W) => piece_rotation = (piece_rotation + CW180) & 3,
                Some(S) => piece_rotation = (piece_rotation + CW90) & 3,
                _ => name = Floor::room_1x1_secret(&mut self.random),
            }
        }
        // `getZeroPositionWithTransform((1, 0, 0), NONE, rotation, 7, 7)`
        let zero = match piece_rotation {
            CCW90 => [1, 0, 6],
            CW90 => [7, 0, 0],
            CW180 => [7, 0, 6],
            _ => [1, 0, 0],
        };
        piece_rotation = (piece_rotation + rotation) & 3;
        let orientation = rotate_pos(zero, rotation);
        let pos = [
            room_pos[0] + orientation[0],
            room_pos[1],
            room_pos[2] + orientation[2],
        ];
        self.piece(&name, pos, piece_rotation);
    }

    fn add_room_1x2(
        &mut self,
        room_pos: Pos,
        rotation: u8,
        room_dir: u8,
        door_dir: u8,
        floor: Floor,
        stairs: bool,
    ) {
        let r = rotation;
        let rot = |extra: u8| (r + extra) & 3;
        match (door_dir, room_dir) {
            (E, S) => {
                let pos = relative(room_pos, r, E, 1);
                let name = floor.side_entrance(&mut self.random, stairs);
                self.piece(&name, pos, r);
            }
            (E, N) => {
                let pos = relative(relative(room_pos, r, E, 1), r, S, 6);
                let name = floor.side_entrance(&mut self.random, stairs);
                self.add(&name, pos, r, LEFT_RIGHT);
            }
            (W, N) => {
                let pos = relative(relative(room_pos, r, E, 7), r, S, 6);
                let name = floor.side_entrance(&mut self.random, stairs);
                self.piece(&name, pos, rot(CW180));
            }
            (W, S) => {
                let pos = relative(room_pos, r, E, 7);
                let name = floor.side_entrance(&mut self.random, stairs);
                self.add(&name, pos, r, FRONT_BACK);
            }
            (S, E) => {
                let pos = relative(room_pos, r, E, 1);
                let name = floor.side_entrance(&mut self.random, stairs);
                self.add(&name, pos, rot(CW90), LEFT_RIGHT);
            }
            (S, W) => {
                let pos = relative(room_pos, r, E, 7);
                let name = floor.side_entrance(&mut self.random, stairs);
                self.piece(&name, pos, rot(CW90));
            }
            (N, W) => {
                let pos = relative(relative(room_pos, r, E, 7), r, S, 6);
                let name = floor.side_entrance(&mut self.random, stairs);
                self.add(&name, pos, rot(CW90), FRONT_BACK);
            }
            (N, E) => {
                let pos = relative(relative(room_pos, r, E, 1), r, S, 6);
                let name = floor.side_entrance(&mut self.random, stairs);
                self.piece(&name, pos, rot(CCW90));
            }
            (S, N) => {
                let pos = relative(relative(room_pos, r, E, 1), r, N, 8);
                let name = floor.front_entrance(&mut self.random, stairs);
                self.piece(&name, pos, r);
            }
            (N, S) => {
                let pos = relative(relative(room_pos, r, E, 7), r, S, 14);
                let name = floor.front_entrance(&mut self.random, stairs);
                self.piece(&name, pos, rot(CW180));
            }
            (W, E) => {
                let pos = relative(room_pos, r, E, 15);
                let name = floor.front_entrance(&mut self.random, stairs);
                self.piece(&name, pos, rot(CW90));
            }
            (E, W) => {
                let pos = relative(relative(room_pos, r, W, 7), r, S, 6);
                let name = floor.front_entrance(&mut self.random, stairs);
                self.piece(&name, pos, rot(CCW90));
            }
            (UP, E) => {
                let pos = relative(room_pos, r, E, 15);
                let name = floor.secret_1x2(&mut self.random);
                self.piece(&name, pos, rot(CW90));
            }
            (UP, S) => {
                let pos = relative(relative(room_pos, r, E, 1), r, N, 0);
                let name = floor.secret_1x2(&mut self.random);
                self.piece(&name, pos, r);
            }
            _ => {}
        }
    }

    fn add_room_2x2(
        &mut self,
        room_pos: Pos,
        rotation: u8,
        room_dir: u8,
        door_dir: u8,
        floor: Floor,
    ) {
        let (mut east, mut south) = (0, 0);
        let mut rot = rotation;
        let mut mirror = MIRROR_NONE;
        match (door_dir, room_dir) {
            (E, S) => east = -7,
            (E, N) => {
                east = -7;
                south = 6;
                mirror = LEFT_RIGHT;
            }
            (N, E) => {
                east = 1;
                south = 14;
                rot = (rotation + CCW90) & 3;
            }
            (N, W) => {
                east = 7;
                south = 14;
                rot = (rotation + CCW90) & 3;
                mirror = LEFT_RIGHT;
            }
            (S, W) => {
                east = 7;
                south = -8;
                rot = (rotation + CW90) & 3;
            }
            (S, E) => {
                east = 1;
                south = -8;
                rot = (rotation + CW90) & 3;
                mirror = LEFT_RIGHT;
            }
            (W, N) => {
                east = 15;
                south = 6;
                rot = (rotation + CW180) & 3;
            }
            (W, S) => {
                east = 15;
                mirror = FRONT_BACK;
            }
            _ => {}
        }
        let pos = relative(relative(room_pos, rotation, E, east), rotation, S, south);
        let name = floor.room_2x2(&mut self.random);
        self.add(&name, pos, rot, mirror);
    }
}

impl RustGenerator {
    /// The piece boxes of the woodland mansion starting in chunk `(cx, cz)`.
    pub(super) fn mansion(&self, cx: i32, cz: i32) -> Option<Vec<[i32; 6]>> {
        self.mansion_pieces(cx, cz)
            .map(|ps| ps.into_iter().map(|p| p.bounds).collect())
    }

    /// The placed template pieces of the woodland mansion starting in chunk `(cx, cz)`.
    pub(super) fn mansion_pieces(
        &self,
        cx: i32,
        cz: i32,
    ) -> Option<Vec<super::pieces::TemplatePiece>> {
        let (x, y, z) = self.generation_point(Dimension::Overworld, "mansion", cx, cz)?;
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        let rotation = random.next_int(4) as u8;
        // `generateMansion`: the grid draws first, then the placer shares the same random.
        let mut grid = MansionGrid::new(random);
        let random = std::mem::replace(&mut grid.random, Legacy::large_feature_seed(0, 0, 0));
        let mut placer = Placer {
            generator: self,
            random,
            pieces: Vec::new(),
            missing: false,
            start_x: 0,
            start_y: 0,
        };
        placer.create_mansion([x, y, z], rotation, &grid);
        (!placer.missing).then_some(placer.pieces)
    }
}
