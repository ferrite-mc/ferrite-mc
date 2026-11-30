//! The vanilla piece layout of the `stronghold` structure: `StrongholdStructure.generatePieces`
//! and `StrongholdPieces` (weighted piece choice, the small-door children, the filler corridor,
//! and the shift below sea level), with the exact random-number sequence.
//!
//! Only the layout is produced (piece kinds and boxes): the terrain adaptation (`bury`) of the
//! Beardifier needs the boxes, and the blocks are not generated yet. Written from the behaviour
//! of the 26.3 server; it contains no Mojang code or assets.

use super::fortress::{Bounds, Dir, Legacy, intersects, orient_box};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Straight,
    PrisonHall,
    LeftTurn,
    RightTurn,
    RoomCrossing,
    StraightStairsDown,
    StairsDown,
    FiveCrossing,
    ChestCorridor,
    Library,
    PortalRoom,
    Filler,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Piece {
    pub(super) kind: Kind,
    pub(super) dir: Dir,
    pub(super) depth: i32,
    pub(super) bounds: Bounds,
    /// `FiveCrossing`'s `leftLow`, `leftHigh`, `rightLow`, `rightHigh`; `Straight`'s
    /// `leftChild`, `rightChild` in the first two slots.
    pub(super) flags: [bool; 4],
    /// `SmallDoorType` of the entry door: 0 opening, 1 wood door, 2 grates, 3 iron door.
    pub(super) door: u8,
    /// `RoomCrossing.type` (0..=4).
    pub(super) room: u8,
    /// The `StairsDown` the whole stronghold starts from.
    pub(super) start: bool,
}

/// `StrongholdPieces.PieceWeight`.
#[derive(Clone, Copy)]
struct Weight {
    kind: Kind,
    weight: i32,
    max: i32,
    placed: i32,
}

impl Weight {
    fn is_valid(&self) -> bool {
        self.max == 0 || self.placed < self.max
    }

    fn do_place(&self, depth: i32) -> bool {
        self.is_valid()
            && match self.kind {
                Kind::Library => depth > 4,
                Kind::PortalRoom => depth > 5,
                _ => true,
            }
    }
}

fn weights() -> Vec<Weight> {
    [
        (Kind::Straight, 40, 0),
        (Kind::PrisonHall, 5, 5),
        (Kind::LeftTurn, 20, 0),
        (Kind::RightTurn, 20, 0),
        (Kind::RoomCrossing, 10, 6),
        (Kind::StraightStairsDown, 5, 5),
        (Kind::StairsDown, 5, 5),
        (Kind::FiveCrossing, 5, 4),
        (Kind::ChestCorridor, 5, 4),
        (Kind::Library, 10, 2),
        (Kind::PortalRoom, 20, 1),
    ]
    .into_iter()
    .map(|(kind, weight, max)| Weight {
        kind,
        weight,
        max,
        placed: 0,
    })
    .collect()
}

/// `(offset, size)` of the box `createPiece` orients.
fn shape(kind: Kind) -> ([i32; 3], [i32; 3]) {
    match kind {
        Kind::Straight | Kind::ChestCorridor => ([-1, -1, 0], [5, 5, 7]),
        Kind::PrisonHall => ([-1, -1, 0], [9, 5, 11]),
        Kind::LeftTurn | Kind::RightTurn => ([-1, -1, 0], [5, 5, 5]),
        Kind::RoomCrossing => ([-4, -1, 0], [11, 7, 11]),
        Kind::StraightStairsDown => ([-1, -7, 0], [5, 11, 8]),
        Kind::StairsDown => ([-1, -7, 0], [5, 11, 5]),
        Kind::FiveCrossing => ([-4, -3, 0], [10, 9, 11]),
        Kind::Library => ([-4, -1, 0], [14, 11, 15]),
        Kind::PortalRoom => ([-4, -1, 0], [11, 8, 16]),
        Kind::Filler => ([-1, -1, 0], [5, 5, 4]),
    }
}

fn next_boolean(random: &mut Legacy) -> bool {
    random.next(1) != 0
}

struct Builder {
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    weights: Vec<Weight>,
    total_weight: i32,
    /// Index into `weights` of `StartPiece.previousPiece`, by kind.
    previous: Option<Kind>,
    imposed: Option<Kind>,
    start_min: (i32, i32),
    portal_room: bool,
}

impl Builder {
    fn collides(&self, bounds: &Bounds) -> bool {
        self.pieces.iter().any(|p| intersects(&p.bounds, bounds))
    }

    fn update_weights(&mut self) -> bool {
        self.total_weight = 0;
        let mut any = false;
        for w in &self.weights {
            if w.max > 0 && w.placed < w.max {
                any = true;
            }
            self.total_weight += w.weight;
        }
        any
    }

    /// `findAndCreatePieceFactory` + the piece constructor (which draws its random numbers).
    fn create(
        &self,
        kind: Kind,
        random: &mut Legacy,
        (x, y, z): (i32, i32, i32),
        dir: Dir,
        depth: i32,
    ) -> Option<Piece> {
        let ok = |b: &Bounds| b[1] > 10 && !self.collides(b);
        let (offset, size) = shape(kind);
        let mut bounds = orient_box([x, y, z], offset, size, dir);
        if kind == Kind::Library && !ok(&bounds) {
            bounds = orient_box([x, y, z], offset, [14, 6, 15], dir);
        }
        if !ok(&bounds) {
            return None;
        }
        let mut flags = [false; 4];
        let mut door = 0u8;
        let mut room = 0u8;
        // `randomSmallDoor` is the first draw of every constructor except the portal room's.
        if kind != Kind::PortalRoom {
            door = match random.next_int(5) {
                2 => 1,
                3 => 2,
                4 => 3,
                _ => 0,
            };
        }
        match kind {
            Kind::Straight => {
                flags[0] = random.next_int(2) == 0;
                flags[1] = random.next_int(2) == 0;
            }
            Kind::RoomCrossing => {
                room = random.next_int(5) as u8;
            }
            Kind::FiveCrossing => {
                flags[0] = next_boolean(random);
                flags[1] = next_boolean(random);
                flags[2] = next_boolean(random);
                flags[3] = random.next_int(3) > 0;
            }
            _ => {}
        }
        Some(Piece {
            kind,
            dir,
            depth,
            bounds,
            flags,
            door,
            room,
            start: false,
        })
    }

    /// `FillerCorridor.findPieceBox`.
    fn filler_box(&self, (x, y, z): (i32, i32, i32), dir: Dir) -> Option<Bounds> {
        let probe = orient_box([x, y, z], [-1, -1, 0], [5, 5, 4], dir);
        let collision = self.pieces.iter().find(|p| intersects(&p.bounds, &probe))?;
        if collision.bounds[1] == probe[1] {
            for i in (1..=2).rev() {
                let shorter = orient_box([x, y, z], [-1, -1, 0], [5, 5, i], dir);
                if !intersects(&collision.bounds, &shorter) {
                    return Some(orient_box([x, y, z], [-1, -1, 0], [5, 5, i + 1], dir));
                }
            }
        }
        None
    }

    /// `generatePieceFromSmallDoor`.
    fn generate_piece(
        &mut self,
        random: &mut Legacy,
        at: (i32, i32, i32),
        dir: Dir,
        depth: i32,
    ) -> Option<Piece> {
        if !self.update_weights() {
            return None;
        }
        if let Some(kind) = self.imposed.take()
            && let Some(piece) = self.create(kind, random, at, dir, depth)
        {
            return Some(piece);
        }
        for _ in 0..5 {
            let mut roll = random.next_int(self.total_weight);
            for index in 0..self.weights.len() {
                let weight = self.weights[index];
                roll -= weight.weight;
                if roll < 0 {
                    if !weight.do_place(depth) || Some(weight.kind) == self.previous {
                        break;
                    }
                    if let Some(piece) = self.create(weight.kind, random, at, dir, depth) {
                        self.weights[index].placed += 1;
                        self.previous = Some(weight.kind);
                        if !self.weights[index].is_valid() {
                            self.weights.remove(index);
                        }
                        return Some(piece);
                    }
                }
            }
        }
        let bounds = self.filler_box(at, dir)?;
        (bounds[1] > 1).then_some(Piece {
            kind: Kind::Filler,
            dir,
            depth,
            bounds,
            flags: [false; 4],
            door: 0,
            room: 0,
            start: false,
        })
    }

    /// `generateAndAddPiece`.
    fn generate_and_add(&mut self, random: &mut Legacy, at: (i32, i32, i32), dir: Dir, depth: i32) {
        if depth > 50
            || (self.start_min.0 - at.0).abs() > 112
            || (self.start_min.1 - at.2).abs() > 112
        {
            return;
        }
        if let Some(piece) = self.generate_piece(random, at, dir, depth + 1) {
            self.pieces.push(piece);
            self.pending.push(self.pieces.len() - 1);
        }
    }

    fn forward(&mut self, random: &mut Legacy, p: &Piece, x_off: i32, y_off: i32) {
        let b = p.bounds;
        let at = match p.dir {
            Dir::North => (b[0] + x_off, b[1] + y_off, b[2] - 1),
            Dir::South => (b[0] + x_off, b[1] + y_off, b[5] + 1),
            Dir::West => (b[0] - 1, b[1] + y_off, b[2] + x_off),
            Dir::East => (b[3] + 1, b[1] + y_off, b[2] + x_off),
        };
        self.generate_and_add(random, at, p.dir, p.depth);
    }

    fn left(&mut self, random: &mut Legacy, p: &Piece, y_off: i32, z_off: i32) {
        let b = p.bounds;
        let (at, dir) = match p.dir {
            Dir::North | Dir::South => ((b[0] - 1, b[1] + y_off, b[2] + z_off), Dir::West),
            Dir::West | Dir::East => ((b[0] + z_off, b[1] + y_off, b[2] - 1), Dir::North),
        };
        self.generate_and_add(random, at, dir, p.depth);
    }

    fn right(&mut self, random: &mut Legacy, p: &Piece, y_off: i32, z_off: i32) {
        let b = p.bounds;
        let (at, dir) = match p.dir {
            Dir::North | Dir::South => ((b[3] + 1, b[1] + y_off, b[2] + z_off), Dir::East),
            Dir::West | Dir::East => ((b[0] + z_off, b[1] + y_off, b[5] + 1), Dir::South),
        };
        self.generate_and_add(random, at, dir, p.depth);
    }

    /// Each piece's `addChildren`.
    fn add_children(&mut self, random: &mut Legacy, p: &Piece, is_start: bool) {
        match p.kind {
            Kind::Straight => {
                self.forward(random, p, 1, 1);
                if p.flags[0] {
                    self.left(random, p, 1, 2);
                }
                if p.flags[1] {
                    self.right(random, p, 1, 2);
                }
            }
            Kind::ChestCorridor | Kind::StraightStairsDown | Kind::PrisonHall => {
                self.forward(random, p, 1, 1);
            }
            Kind::StairsDown => {
                if is_start {
                    self.imposed = Some(Kind::FiveCrossing);
                }
                self.forward(random, p, 1, 1);
            }
            Kind::LeftTurn | Kind::RightTurn => {
                let north_or_east = matches!(p.dir, Dir::North | Dir::East);
                if (p.kind == Kind::LeftTurn) == north_or_east {
                    self.left(random, p, 1, 1);
                } else {
                    self.right(random, p, 1, 1);
                }
            }
            Kind::RoomCrossing => {
                self.forward(random, p, 4, 1);
                self.left(random, p, 1, 4);
                self.right(random, p, 1, 4);
            }
            Kind::FiveCrossing => {
                let (mut y_a, mut y_b) = (3, 5);
                if matches!(p.dir, Dir::West | Dir::North) {
                    y_a = 8 - y_a;
                    y_b = 8 - y_b;
                }
                self.forward(random, p, 5, 1);
                // The low and high exits sit 3 / 5 blocks up (mirrored for west and north) and 1 / 7
                // blocks along the wall.
                if p.flags[0] {
                    self.left(random, p, y_a, 1);
                }
                if p.flags[1] {
                    self.left(random, p, y_b, 7);
                }
                if p.flags[2] {
                    self.right(random, p, y_a, 1);
                }
                if p.flags[3] {
                    self.right(random, p, y_b, 7);
                }
            }
            Kind::PortalRoom => self.portal_room = true,
            Kind::Library | Kind::Filler => {}
        }
    }
}

/// `StrongholdStructure.generatePieces`: the piece boxes of the stronghold whose start chunk is
/// `(chunk_x, chunk_z)`, shifted below sea level.
pub(super) fn layout(
    seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    sea_level: i32,
    min_y: i32,
) -> Vec<Piece> {
    let mut attempt = 0i64;
    loop {
        let mut random = Legacy::large_feature_seed(seed as i64 + attempt, chunk_x, chunk_z);
        attempt += 1;
        let (x, z) = (chunk_x * 16 + 2, chunk_z * 16 + 2);
        let dir = [Dir::North, Dir::East, Dir::South, Dir::West][random.next_int(4) as usize];
        let start = Piece {
            kind: Kind::StairsDown,
            dir,
            depth: 0,
            bounds: [x, 64, z, x + 4, 74, z + 4],
            flags: [false; 4],
            door: 0,
            room: 0,
            start: true,
        };
        let mut builder = Builder {
            pieces: vec![start],
            pending: Vec::new(),
            weights: weights(),
            total_weight: 0,
            previous: None,
            imposed: None,
            start_min: (x, z),
            portal_room: false,
        };
        builder.add_children(&mut random, &start, true);
        while !builder.pending.is_empty() {
            let index = random.next_int(builder.pending.len() as i32) as usize;
            let piece = builder.pieces[builder.pending.remove(index)];
            builder.add_children(&mut random, &piece, false);
        }
        // `StructurePiecesBuilder.moveBelowSeaLevel(seaLevel, minY, random, 10)`.
        let top = builder
            .pieces
            .iter()
            .map(|p| p.bounds[4])
            .max()
            .unwrap_or(0);
        let bottom = builder
            .pieces
            .iter()
            .map(|p| p.bounds[1])
            .min()
            .unwrap_or(0);
        let ceiling = sea_level - 10;
        let mut j = (top - bottom + 1) + min_y + 1;
        if j < ceiling {
            j += random.next_int(ceiling - j);
        }
        let shift = j - top;
        if builder.portal_room {
            let mut pieces = builder.pieces;
            for piece in &mut pieces {
                piece.bounds[1] += shift;
                piece.bounds[4] += shift;
            }
            return pieces;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stronghold_is_a_disjoint_tree_with_a_portal_room_below_sea_level() {
        let pieces = layout(777, 40, -25, 63, -64);
        assert!(pieces.iter().any(|p| p.kind == Kind::PortalRoom));
        assert!(pieces.len() > 10);
        // Filler corridors deliberately end one block inside the piece they butt against.
        let solid: Vec<_> = pieces.iter().filter(|p| p.kind != Kind::Filler).collect();
        for (i, a) in solid.iter().enumerate() {
            for b in &solid[i + 1..] {
                assert!(!intersects(&a.bounds, &b.bounds), "{a:?} overlaps {b:?}");
            }
        }
    }

    /// Compares the layout with the stronghold starts of real 26.3 server worlds (seed 777),
    /// dumped by `mca.py` into `tests/fixtures/stronghold_starts.jsonl` (`id`, `cx`, `cz`,
    /// `children`: `[type, [minX, minY, minZ, maxX, maxY, maxZ]]`).
    #[test]
    fn stronghold_layouts_match_the_26_3_server() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/stronghold_starts.jsonl");
        let text = std::fs::read_to_string(path).expect("fixture");
        let mut starts = 0;
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (cx, cz) = (
                v["cx"].as_i64().unwrap() as i32,
                v["cz"].as_i64().unwrap() as i32,
            );
            let mut want: Vec<[i32; 6]> = v["children"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| {
                    let b = c[1].as_array().unwrap();
                    std::array::from_fn(|i| b[i].as_i64().unwrap() as i32)
                })
                .collect();
            let mut got: Vec<[i32; 6]> = layout(777, cx, cz, 63, -64)
                .iter()
                .map(|p| p.bounds)
                .collect();
            want.sort_unstable();
            got.sort_unstable();
            assert_eq!(got, want, "stronghold at chunk ({cx}, {cz})");
            starts += 1;
        }
        assert!(starts > 0);
    }

    #[test]
    #[ignore]
    fn debug_print_layout() {
        for p in layout(777, -29, -105, 63, -64) {
            eprintln!("DBGSH {:?} {:?} d{} {:?}", p.kind, p.dir, p.depth, p.bounds);
        }
    }

    #[test]
    fn the_layout_is_deterministic() {
        let a: Vec<_> = layout(777, 12, 9, 63, -64)
            .iter()
            .map(|p| p.bounds)
            .collect();
        let b: Vec<_> = layout(777, 12, 9, 63, -64)
            .iter()
            .map(|p| p.bounds)
            .collect();
        assert_eq!(a, b);
    }
}
