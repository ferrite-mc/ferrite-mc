//! The vanilla placement and piece layout of the `nether_complexes` structure set (nether
//! fortress and bastion remnant): the `random_spread` start chunk, the weighted choice between
//! the two structures, and the fortress's piece tree with its exact random-number sequence.
//!
//! Everything here is a Rust re-implementation written from the behaviour of the 26.3 server
//! (placement, `NetherFortressStructure`, `NetherFortressPieces`, `StructurePiecesBuilder`); it
//! contains no Mojang code or assets. Piece boxes are what `spawn_overrides` with
//! `bounding_box: piece` test, and what a fortress's blocks would be placed inside.

/// `net.minecraft.world.level.levelgen.LegacyRandomSource` (the `java.util.Random` LCG).
pub(super) struct Legacy(u64);

const MULTIPLIER: u64 = 0x5_DEEC_E66D;
const MASK: u64 = (1 << 48) - 1;

impl Legacy {
    pub(super) fn new(seed: i64) -> Self {
        let mut random = Self(0);
        random.set_seed(seed);
        random
    }

    pub(super) fn set_seed(&mut self, seed: i64) {
        self.0 = (seed as u64 ^ MULTIPLIER) & MASK;
    }

    pub(super) fn next(&mut self, bits: u32) -> i32 {
        self.0 = self.0.wrapping_mul(MULTIPLIER).wrapping_add(0xB) & MASK;
        (self.0 >> (48 - bits)) as i64 as i32
    }

    pub(super) fn next_int(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }

    pub(super) fn next_long(&mut self) -> i64 {
        (i64::from(self.next(32)) << 32).wrapping_add(i64::from(self.next(32)))
    }

    pub(super) fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }

    pub(super) fn next_double(&mut self) -> f64 {
        let high = i64::from(self.next(26));
        let low = i64::from(self.next(27));
        ((high << 27) + low) as f64 * (1.0 / (1_u64 << 53) as f64)
    }

    /// `WorldgenRandom.setLargeFeatureSeed`.
    pub(super) fn large_feature_seed(seed: i64, chunk_x: i32, chunk_z: i32) -> Self {
        let mut random = Self::new(seed);
        let x_scale = random.next_long();
        let z_scale = random.next_long();
        random.set_seed(
            i64::from(chunk_x).wrapping_mul(x_scale)
                ^ i64::from(chunk_z).wrapping_mul(z_scale)
                ^ seed,
        );
        random
    }

    /// `WorldgenRandom.setLargeFeatureWithSalt`.
    pub(super) fn with_salt(seed: i64, x: i32, z: i32, salt: i32) -> Self {
        let mut random = Self::new(0);
        random.set_seed(
            i64::from(x)
                .wrapping_mul(341_873_128_712)
                .wrapping_add(i64::from(z).wrapping_mul(132_897_987_541))
                .wrapping_add(seed)
                .wrapping_add(i64::from(salt)),
        );
        random
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Dir {
    North,
    East,
    South,
    West,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    BridgeStraight,
    BridgeCrossing,
    RoomCrossing,
    StairsRoom,
    Throne,
    Entrance,
    BridgeEnd,
    CorridorStraight,
    CorridorCrossing,
    CorridorRight,
    CorridorLeft,
    CorridorStairs,
    CorridorBalcony,
    StalkRoom,
}

pub(super) type Bounds = [i32; 6];

/// `BoundingBox.orientBox`.
#[allow(clippy::too_many_arguments)]
pub(super) fn orient_box(foot: [i32; 3], off: [i32; 3], size: [i32; 3], dir: Dir) -> Bounds {
    let [fx, fy, fz] = foot;
    let [ox, oy, oz] = off;
    let [w, h, d] = size;
    match dir {
        Dir::South => [
            fx + ox,
            fy + oy,
            fz + oz,
            fx + w - 1 + ox,
            fy + h - 1 + oy,
            fz + d - 1 + oz,
        ],
        Dir::North => [
            fx + ox,
            fy + oy,
            fz - d + 1 + oz,
            fx + w - 1 + ox,
            fy + h - 1 + oy,
            fz + oz,
        ],
        Dir::West => [
            fx - d + 1 + oz,
            fy + oy,
            fz + ox,
            fx + oz,
            fy + h - 1 + oy,
            fz + w - 1 + ox,
        ],
        Dir::East => [
            fx + oz,
            fy + oy,
            fz + ox,
            fx + d - 1 + oz,
            fy + h - 1 + oy,
            fz + w - 1 + ox,
        ],
    }
}

pub(super) fn intersects(a: &Bounds, b: &Bounds) -> bool {
    a[3] >= b[0] && a[0] <= b[3] && a[5] >= b[2] && a[2] <= b[5] && a[4] >= b[1] && a[1] <= b[4]
}

#[derive(Clone, Copy)]
struct Piece {
    kind: Kind,
    dir: Dir,
    depth: i32,
    bounds: Bounds,
    /// `BridgeEndFiller.selfSeed`.
    seed: i32,
    /// `isNeedingChest` of the corridor turns.
    chest: bool,
}

/// `(offset, size)` of a piece kind's `createPiece` box.
fn shape(kind: Kind) -> ([i32; 3], [i32; 3]) {
    match kind {
        Kind::BridgeStraight => ([-1, -3, 0], [5, 10, 19]),
        Kind::BridgeCrossing => ([-8, -3, 0], [19, 10, 19]),
        Kind::RoomCrossing => ([-2, 0, 0], [7, 9, 7]),
        Kind::StairsRoom => ([-2, 0, 0], [7, 11, 7]),
        Kind::Throne => ([-2, 0, 0], [7, 8, 9]),
        Kind::Entrance => ([-5, -3, 0], [13, 14, 13]),
        Kind::BridgeEnd => ([-1, -3, 0], [5, 10, 8]),
        Kind::CorridorStraight
        | Kind::CorridorCrossing
        | Kind::CorridorRight
        | Kind::CorridorLeft => ([-1, 0, 0], [5, 7, 5]),
        Kind::CorridorStairs => ([-1, -7, 0], [5, 14, 10]),
        Kind::CorridorBalcony => ([-3, 0, 0], [9, 7, 9]),
        Kind::StalkRoom => ([-5, -3, 0], [13, 14, 13]),
    }
}

/// `PieceWeight`: kind, weight, max count (0 unlimited), allowed twice in a row, count placed.
#[derive(Clone, Copy)]
struct Weight {
    id: u8,
    kind: Kind,
    weight: i32,
    max: i32,
    in_row: bool,
    placed: i32,
}

fn weights(castle: bool) -> Vec<Weight> {
    let list: &[(Kind, i32, i32, bool)] = if castle {
        &[
            (Kind::CorridorStraight, 25, 0, true),
            (Kind::CorridorCrossing, 15, 5, false),
            (Kind::CorridorRight, 5, 10, false),
            (Kind::CorridorLeft, 5, 10, false),
            (Kind::CorridorStairs, 10, 3, true),
            (Kind::CorridorBalcony, 7, 2, false),
            (Kind::StalkRoom, 5, 2, false),
        ]
    } else {
        &[
            (Kind::BridgeStraight, 30, 0, true),
            (Kind::BridgeCrossing, 10, 4, false),
            (Kind::RoomCrossing, 10, 4, false),
            (Kind::StairsRoom, 10, 3, false),
            (Kind::Throne, 5, 2, false),
            (Kind::Entrance, 5, 1, false),
        ]
    };
    list.iter()
        .enumerate()
        .map(|(i, &(kind, weight, max, in_row))| Weight {
            id: i as u8 + if castle { 10 } else { 0 },
            kind,
            weight,
            max,
            in_row,
            placed: 0,
        })
        .collect()
}

struct Builder {
    pieces: Vec<Piece>,
    start_min_x: i32,
    bridge: Vec<Weight>,
    castle: Vec<Weight>,
    previous: Option<u8>,
    pending: Vec<Piece>,
}

impl Builder {
    fn collides(&self, bounds: &Bounds) -> bool {
        self.pieces.iter().any(|p| intersects(&p.bounds, bounds))
    }

    /// The `createPiece` of every kind: `isOkBox` (above y 10) and no collision; the kinds that
    /// roll a seed in their constructor draw from `random` only when the piece is made.
    fn create(
        &self,
        kind: Kind,
        random: &mut Legacy,
        foot: [i32; 3],
        dir: Dir,
        depth: i32,
    ) -> Option<Piece> {
        let (off, size) = shape(kind);
        let bounds = orient_box(foot, off, size, dir);
        if bounds[1] <= 10 || self.collides(&bounds) {
            return None;
        }
        let (mut seed, mut chest) = (0, false);
        match kind {
            Kind::BridgeEnd => seed = random.next(32),
            Kind::CorridorLeft | Kind::CorridorRight => chest = random.next_int(3) == 0,
            _ => {}
        }
        Some(Piece {
            kind,
            dir,
            depth,
            bounds,
            seed,
            chest,
        })
    }

    /// `NetherBridgePiece.generatePiece`.
    fn generate_piece(
        &mut self,
        castle: bool,
        random: &mut Legacy,
        foot: [i32; 3],
        dir: Dir,
        depth: i32,
    ) -> Option<Piece> {
        let list = if castle {
            self.castle.clone()
        } else {
            self.bridge.clone()
        };
        let mut list = list;
        let mut has_any = false;
        let mut total = 0;
        for piece in &list {
            if piece.max > 0 && piece.placed < piece.max {
                has_any = true;
            }
            total += piece.weight;
        }
        let total = if has_any { total } else { -1 };
        let do_stuff = total > 0 && depth <= 30;
        let mut attempts = 0;
        while attempts < 5 && do_stuff {
            attempts += 1;
            let mut selection = random.next_int(total);
            let mut index = 0;
            while index < list.len() {
                let piece = list[index];
                selection -= piece.weight;
                if selection < 0 {
                    let can_place = piece.max == 0 || piece.placed < piece.max;
                    if !can_place || (self.previous == Some(piece.id) && !piece.in_row) {
                        break;
                    }
                    if let Some(made) = self.create(piece.kind, random, foot, dir, depth) {
                        list[index].placed += 1;
                        self.previous = Some(piece.id);
                        if !(list[index].max == 0 || list[index].placed < list[index].max) {
                            list.remove(index);
                        }
                        if castle {
                            self.castle = list;
                        } else {
                            self.bridge = list;
                        }
                        return Some(made);
                    }
                }
                index += 1;
            }
        }
        // The loop never changed the list on a failed attempt, only counts persist on success.
        if castle {
            self.castle = list;
        } else {
            self.bridge = list;
        }
        self.create(Kind::BridgeEnd, random, foot, dir, depth)
    }

    /// `NetherBridgePiece.generateAndAddPiece`.
    fn generate_and_add(
        &mut self,
        random: &mut Legacy,
        foot: [i32; 3],
        dir: Dir,
        depth: i32,
        castle: bool,
    ) {
        if (foot[0] - self.start_min_x).abs() <= 112 && (foot[2] - self.start_min_z()).abs() <= 112
        {
            if let Some(piece) = self.generate_piece(castle, random, foot, dir, depth + 1) {
                self.pieces.push(piece);
                self.pending.push(piece);
            }
        } else {
            // The filler is made (and its seed drawn) but never added.
            let _ = self.create(Kind::BridgeEnd, random, foot, dir, depth);
        }
    }

    fn start_min_z(&self) -> i32 {
        self.pieces[0].bounds[2]
    }
}

fn forward(b: &mut Builder, r: &mut Legacy, p: &Piece, x_off: i32, y_off: i32, castle: bool) {
    let bb = p.bounds;
    let (foot, dir) = match p.dir {
        Dir::North => ([bb[0] + x_off, bb[1] + y_off, bb[2] - 1], p.dir),
        Dir::South => ([bb[0] + x_off, bb[1] + y_off, bb[5] + 1], p.dir),
        Dir::West => ([bb[0] - 1, bb[1] + y_off, bb[2] + x_off], p.dir),
        Dir::East => ([bb[3] + 1, bb[1] + y_off, bb[2] + x_off], p.dir),
    };
    b.generate_and_add(r, foot, dir, p.depth, castle);
}

fn left(b: &mut Builder, r: &mut Legacy, p: &Piece, y_off: i32, z_off: i32, castle: bool) {
    let bb = p.bounds;
    let (foot, dir) = match p.dir {
        Dir::North | Dir::South => ([bb[0] - 1, bb[1] + y_off, bb[2] + z_off], Dir::West),
        Dir::West | Dir::East => ([bb[0] + z_off, bb[1] + y_off, bb[2] - 1], Dir::North),
    };
    b.generate_and_add(r, foot, dir, p.depth, castle);
}

fn right(b: &mut Builder, r: &mut Legacy, p: &Piece, y_off: i32, z_off: i32, castle: bool) {
    let bb = p.bounds;
    let (foot, dir) = match p.dir {
        Dir::North | Dir::South => ([bb[3] + 1, bb[1] + y_off, bb[2] + z_off], Dir::East),
        Dir::West | Dir::East => ([bb[0] + z_off, bb[1] + y_off, bb[5] + 1], Dir::South),
    };
    b.generate_and_add(r, foot, dir, p.depth, castle);
}

/// Each kind's `addChildren`.
fn add_children(b: &mut Builder, r: &mut Legacy, p: &Piece) {
    match p.kind {
        Kind::BridgeCrossing => {
            forward(b, r, p, 8, 3, false);
            left(b, r, p, 3, 8, false);
            right(b, r, p, 3, 8, false);
        }
        Kind::BridgeStraight => forward(b, r, p, 1, 3, false),
        Kind::CorridorStairs => forward(b, r, p, 1, 0, true),
        Kind::CorridorBalcony => {
            let z_off = if matches!(p.dir, Dir::West | Dir::North) {
                5
            } else {
                1
            };
            let castle = r.next_int(8) > 0;
            left(b, r, p, 0, z_off, castle);
            let castle = r.next_int(8) > 0;
            right(b, r, p, 0, z_off, castle);
        }
        Kind::Entrance => forward(b, r, p, 5, 3, true),
        Kind::CorridorCrossing => {
            forward(b, r, p, 1, 0, true);
            left(b, r, p, 0, 1, true);
            right(b, r, p, 0, 1, true);
        }
        Kind::CorridorLeft => left(b, r, p, 0, 1, true),
        Kind::CorridorRight => right(b, r, p, 0, 1, true),
        Kind::CorridorStraight => forward(b, r, p, 1, 0, true),
        Kind::StalkRoom => {
            forward(b, r, p, 5, 3, true);
            forward(b, r, p, 5, 11, true);
        }
        Kind::RoomCrossing => {
            forward(b, r, p, 2, 0, false);
            left(b, r, p, 0, 2, false);
            right(b, r, p, 0, 2, false);
        }
        Kind::StairsRoom => right(b, r, p, 6, 2, false),
        Kind::Throne | Kind::BridgeEnd => {}
    }
}

/// The piece boxes (`[min_x, min_y, min_z, max_x, max_y, max_z]`) of the fortress that starts in
/// chunk `(chunk_x, chunk_z)`: `NetherFortressStructure.generatePieces`.
pub(super) fn layout(seed: u64, chunk_x: i32, chunk_z: i32) -> Vec<Bounds> {
    pieces(seed, chunk_x, chunk_z)
        .into_iter()
        .map(|p| p.bounds)
        .collect()
}

/// A fortress piece with everything its blocks depend on.
#[derive(Clone, Copy, Debug)]
pub(super) struct PlacedPiece {
    pub kind: Kind,
    pub dir: Dir,
    pub bounds: Bounds,
    pub seed: i32,
    pub chest: bool,
}

/// The pieces of the fortress that starts in chunk `(chunk_x, chunk_z)`.
pub(super) fn pieces(seed: u64, chunk_x: i32, chunk_z: i32) -> Vec<PlacedPiece> {
    let mut random = Legacy::large_feature_seed(seed as i64, chunk_x, chunk_z);
    // `StartPiece`: a random horizontal direction, at (blockX(2), 64, blockZ(2)).
    let dir = [Dir::North, Dir::East, Dir::South, Dir::West][random.next_int(4) as usize];
    let (west, north) = (chunk_x * 16 + 2, chunk_z * 16 + 2);
    let start = Piece {
        kind: Kind::BridgeCrossing,
        dir,
        depth: 0,
        bounds: [west, 64, north, west + 18, 73, north + 18],
        seed: 0,
        chest: false,
    };
    let mut builder = Builder {
        pieces: vec![start],
        start_min_x: start.bounds[0],
        bridge: weights(false),
        castle: weights(true),
        previous: None,
        pending: Vec::new(),
    };
    add_children(&mut builder, &mut random, &start);
    while !builder.pending.is_empty() {
        let index = random.next_int(builder.pending.len() as i32) as usize;
        let piece = builder.pending.remove(index);
        add_children(&mut builder, &mut random, &piece);
    }
    // `moveInsideHeights(random, 48, 70)`.
    let min_y = builder
        .pieces
        .iter()
        .map(|p| p.bounds[1])
        .min()
        .unwrap_or(0);
    let max_y = builder
        .pieces
        .iter()
        .map(|p| p.bounds[4])
        .max()
        .unwrap_or(0);
    let span = 70 - 48 + 1 - (max_y - min_y + 1);
    let y0 = if span > 1 {
        48 + random.next_int(span)
    } else {
        48
    };
    let dy = y0 - min_y;
    builder
        .pieces
        .into_iter()
        .map(|p| {
            let b = p.bounds;
            PlacedPiece {
                kind: p.kind,
                dir: p.dir,
                bounds: [b[0], b[1] + dy, b[2], b[3], b[4] + dy, b[5]],
                seed: p.seed,
                chest: p.chest,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_legacy_random_matches_java_util_random() {
        // `new java.util.Random(42)`: nextInt() = -1170105035, then 234785527.
        let mut random = Legacy::new(42);
        assert_eq!(random.next(32), -1_170_105_035);
        assert_eq!(random.next(32), 234_785_527);
        // `new Random(0).nextInt(10)` is 0 and the next is 8; `nextLong()` of seed 0 is
        // -4962768465676381896.
        let mut random = Legacy::new(0);
        assert_eq!(random.next_int(10), 0);
        assert_eq!(random.next_int(10), 8);
        assert_eq!(Legacy::new(0).next_long(), -4_962_768_465_676_381_896);
    }

    #[test]
    fn orient_box_follows_the_facing() {
        let (off, size) = shape(Kind::BridgeStraight);
        assert_eq!(
            orient_box([10, 70, 10], off, size, Dir::South),
            [9, 67, 10, 13, 76, 28]
        );
        assert_eq!(
            orient_box([10, 70, 10], off, size, Dir::North),
            [9, 67, -8, 13, 76, 10]
        );
        assert_eq!(
            orient_box([10, 70, 10], off, size, Dir::East),
            [10, 67, 9, 28, 76, 13]
        );
        assert_eq!(
            orient_box([10, 70, 10], off, size, Dir::West),
            [-8, 67, 9, 10, 76, 13]
        );
    }

    #[test]
    fn a_fortress_is_a_disjoint_tree_of_pieces_within_the_vanilla_reach() {
        let pieces = layout(1234, 10, -7);
        assert!(pieces.len() > 3, "{}", pieces.len());
        for (i, a) in pieces.iter().enumerate() {
            for b in &pieces[i + 1..] {
                assert!(!intersects(a, b), "{a:?} overlaps {b:?}");
            }
            assert!(a[1] >= 10 && a[4] < 128);
            assert!(
                (a[0] - (10 * 16 + 2)).abs() <= 112 + 19
                    && (a[2] - (-7 * 16 + 2)).abs() <= 112 + 19
            );
        }
        assert_eq!(layout(1234, 10, -7), pieces, "deterministic");
        assert_ne!(layout(99, 10, -7), pieces, "the seed changes the shape");
        let min_y = pieces.iter().map(|b| b[1]).min().unwrap();
        let max_y = pieces.iter().map(|b| b[4]).max().unwrap();
        // `moveInsideHeights`: a tall fortress sits on y 48, a short one anywhere up to y 70.
        assert!(
            min_y >= 48 && (max_y <= 70 || min_y == 48),
            "{min_y}..{max_y}"
        );
    }

    /// Values taken by running the 26.3 server's own `NetherFortressStructure` generation for
    /// each `(seed, chunk)`: piece count, a weighted checksum of every box, and the first boxes.
    #[test]
    fn layouts_match_the_26_3_server_generation() {
        let weighted = |pieces: &[Bounds]| -> i64 {
            pieces
                .iter()
                .enumerate()
                .map(|(i, b)| b.iter().map(|&v| i64::from(v)).sum::<i64>() * (i as i64 + 1))
                .sum()
        };
        let cases: [(u64, i32, i32, usize, i64); 4] = [
            (12345, 10, -7, 116, 1_229_365),
            (987_654_321, -33, 58, 147, 8_734_024),
            (1, 0, 0, 48, 357_303),
            (777, 200, 200, 142, 131_290_559),
        ];
        for (seed, cx, cz, count, checksum) in cases {
            let pieces = layout(seed, cx, cz);
            assert_eq!(pieces.len(), count, "piece count of {seed} {cx} {cz}");
            assert_eq!(
                weighted(&pieces),
                checksum,
                "box checksum of {seed} {cx} {cz}"
            );
        }
        let pieces = layout(1, 0, 0);
        assert_eq!(pieces[0], [2, 52, 2, 20, 61, 20]);
        assert_eq!(pieces[1], [9, 52, 21, 13, 61, 39]);
        assert_eq!(pieces[2], [-5, 55, 8, 1, 65, 14]);
        assert_eq!(pieces[3], [21, 55, 8, 29, 62, 14]);
    }
}
