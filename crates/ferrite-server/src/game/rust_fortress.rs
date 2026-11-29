//! The vanilla placement and piece layout of the `nether_complexes` structure set (nether
//! fortress and bastion remnant): the `random_spread` start chunk, the weighted choice between
//! the two structures, and the fortress's piece tree with its exact random-number sequence.
//!
//! Everything here is a Rust re-implementation written from the behaviour of the 26.3 server
//! (placement, `NetherFortressStructure`, `NetherFortressPieces`, `StructurePiecesBuilder`); it
//! contains no Mojang code or assets. Piece boxes are what `spawn_overrides` with
//! `bounding_box: piece` test, and what a fortress's blocks would be placed inside.

/// `net.minecraft.world.level.levelgen.LegacyRandomSource` (the `java.util.Random` LCG).
struct Legacy(u64);

const MULTIPLIER: u64 = 0x5_DEEC_E66D;
const MASK: u64 = (1 << 48) - 1;

impl Legacy {
    fn new(seed: i64) -> Self {
        let mut random = Self(0);
        random.set_seed(seed);
        random
    }

    fn set_seed(&mut self, seed: i64) {
        self.0 = (seed as u64 ^ MULTIPLIER) & MASK;
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = self.0.wrapping_mul(MULTIPLIER).wrapping_add(0xB) & MASK;
        (self.0 >> (48 - bits)) as i64 as i32
    }

    fn next_int(&mut self, bound: i32) -> i32 {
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

    fn next_long(&mut self) -> i64 {
        (i64::from(self.next(32)) << 32).wrapping_add(i64::from(self.next(32)))
    }

    /// `WorldgenRandom.setLargeFeatureSeed`.
    fn large_feature_seed(seed: i64, chunk_x: i32, chunk_z: i32) -> Self {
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
    fn with_salt(seed: i64, x: i32, z: i32, salt: i32) -> Self {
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

/// `RandomSpreadStructurePlacement.getPotentialStructureChunk` with `spread_type: linear`.
pub(super) fn potential_chunk(
    seed: u64,
    salt: u64,
    spacing: i32,
    separation: i32,
    source_x: i32,
    source_z: i32,
) -> (i32, i32) {
    let (grid_x, grid_z) = (source_x.div_euclid(spacing), source_z.div_euclid(spacing));
    let mut random = Legacy::with_salt(seed as i64, grid_x, grid_z, salt as i32);
    let limit = spacing - separation;
    let spread_x = random.next_int(limit);
    let spread_z = random.next_int(limit);
    (grid_x * spacing + spread_x, grid_z * spacing + spread_z)
}

/// The two structures of `nether_complexes`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Complex {
    Fortress,
    Bastion,
}

/// Which structure of the set starts in chunk `(chunk_x, chunk_z)`, when it is the set's
/// placement chunk: the weighted pick of `ChunkGenerator.createStructures` (fortress 2, bastion
/// 3), retried without a candidate whose start biome is not allowed.
pub(super) fn complex_at(
    seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    biome_allowed: &dyn Fn(Complex, i32, i32, i32) -> bool,
) -> Option<Complex> {
    if potential_chunk(seed, 30_084_232, 27, 4, chunk_x, chunk_z) != (chunk_x, chunk_z) {
        return None;
    }
    let mut options = vec![(Complex::Fortress, 2), (Complex::Bastion, 3)];
    let mut random = Legacy::large_feature_seed(seed as i64, chunk_x, chunk_z);
    let mut total: i32 = options.iter().map(|(_, w)| w).sum();
    while !options.is_empty() {
        let mut choice = random.next_int(total);
        let mut index = 0;
        for (_, weight) in &options {
            choice -= weight;
            if choice < 0 {
                break;
            }
            index += 1;
        }
        let (picked, weight) = options[index];
        // `NetherFortressStructure.findGenerationPoint`: block (minX, 64, minZ).
        if biome_allowed(picked, chunk_x * 16, 64, chunk_z * 16) {
            return Some(picked);
        }
        options.remove(index);
        total -= weight;
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dir {
    North,
    East,
    South,
    West,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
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

type Bounds = [i32; 6];

/// `BoundingBox.orientBox`.
#[allow(clippy::too_many_arguments)]
fn orient_box(foot: [i32; 3], off: [i32; 3], size: [i32; 3], dir: Dir) -> Bounds {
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

fn intersects(a: &Bounds, b: &Bounds) -> bool {
    a[3] >= b[0] && a[0] <= b[3] && a[5] >= b[2] && a[2] <= b[5] && a[4] >= b[1] && a[1] <= b[4]
}

#[derive(Clone, Copy)]
struct Piece {
    kind: Kind,
    dir: Dir,
    depth: i32,
    bounds: Bounds,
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
        match kind {
            Kind::BridgeEnd => {
                random.next(32);
            }
            Kind::CorridorLeft | Kind::CorridorRight => {
                random.next_int(3);
            }
            _ => {}
        }
        Some(Piece {
            kind,
            dir,
            depth,
            bounds,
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
    let mut random = Legacy::large_feature_seed(seed as i64, chunk_x, chunk_z);
    // `StartPiece`: a random horizontal direction, at (blockX(2), 64, blockZ(2)).
    let dir = [Dir::North, Dir::East, Dir::South, Dir::West][random.next_int(4) as usize];
    let (west, north) = (chunk_x * 16 + 2, chunk_z * 16 + 2);
    let start = Piece {
        kind: Kind::BridgeCrossing,
        dir,
        depth: 0,
        bounds: [west, 64, north, west + 18, 73, north + 18],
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
            [b[0], b[1] + dy, b[2], b[3], b[4] + dy, b[5]]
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

    #[test]
    fn placement_picks_the_set_chunk_and_a_weighted_structure() {
        let any = |_: Complex, _: i32, _: i32, _: i32| true;
        let seed = 4242;
        let mut fortress = 0;
        let mut bastion = 0;
        for gx in -20..20 {
            for gz in -20..20 {
                let (cx, cz) = potential_chunk(seed, 30_084_232, 27, 4, gx * 27, gz * 27);
                assert!((0..23).contains(&(cx - gx * 27)) && (0..23).contains(&(cz - gz * 27)));
                match complex_at(seed, cx, cz, &any) {
                    Some(Complex::Fortress) => fortress += 1,
                    Some(Complex::Bastion) => bastion += 1,
                    None => panic!("a placement chunk always holds a structure"),
                }
                assert_eq!(
                    complex_at(seed, cx + 1, cz, &any),
                    None,
                    "only the placement chunk"
                );
            }
        }
        let share = f64::from(fortress) / f64::from(fortress + bastion);
        assert!(
            (0.3..0.5).contains(&share),
            "weights 2:3 give ~40% fortresses: {share}"
        );
        // A biome that rejects the fortress hands the chunk to the bastion.
        let (cx, cz) = potential_chunk(seed, 30_084_232, 27, 4, 0, 0);
        let only_bastion = |c: Complex, _: i32, _: i32, _: i32| c == Complex::Bastion;
        assert_eq!(
            complex_at(seed, cx, cz, &only_bastion),
            Some(Complex::Bastion)
        );
        let none = |_: Complex, _: i32, _: i32, _: i32| false;
        assert_eq!(complex_at(seed, cx, cz, &none), None);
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

    /// Placement chunks and the fortress/bastion pick the 26.3 server makes for seed 4242.
    #[test]
    fn placement_matches_the_26_3_server() {
        let any = |_: Complex, _: i32, _: i32, _: i32| true;
        for (cx, cz, fortress) in [(-80, -81, true), (-80, -43, true), (-74, -19, true)] {
            assert_eq!(
                potential_chunk(4242, 30_084_232, 27, 4, cx, cz),
                (cx, cz),
                "{cx} {cz} is a placement chunk"
            );
            assert_eq!(
                complex_at(4242, cx, cz, &any) == Some(Complex::Fortress),
                fortress
            );
        }
    }
}
