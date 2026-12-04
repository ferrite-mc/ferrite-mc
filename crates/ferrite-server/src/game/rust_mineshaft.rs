//! Piece boxes of mineshafts, after vanilla `MineshaftStructure.findGenerationPoint` and
//! `MineshaftPieces` (room, corridor, crossing and stairs), including `moveBelowSeaLevel`.

use std::collections::HashSet;
use std::sync::Mutex;

use super::fortress::Legacy;
use super::{Dimension, RustGenerator};

/// Horizontal directions in vanilla's `Direction.Plane.HORIZONTAL` order.
const NORTH: u8 = 0;
const EAST: u8 = 1;
const SOUTH: u8 = 2;
const WEST: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Room,
    Corridor,
    Crossing,
    Stairs,
}

#[derive(Clone, Copy)]
pub(super) struct Piece {
    pub(super) kind: Kind,
    /// `[min x, min y, min z, max x, max y, max z]`.
    pub(super) bounds: [i32; 6],
    pub(super) direction: u8,
    pub(super) depth: i32,
    /// `MineShaftCorridor.hasRails`.
    pub(super) rails: bool,
    /// `MineShaftCorridor.spiderCorridor`.
    pub(super) spider: bool,
}

/// The pieces of one mineshaft and the entrance boxes of its start room.
pub(super) struct Layout {
    pub(super) pieces: Vec<Piece>,
    pub(super) entrances: Vec<[i32; 6]>,
    pub(super) mesa: bool,
    /// `MineShaftCorridor.hasPlacedSpider`, by piece index. Vanilla keeps the flag on the structure
    /// start (`hps` in its NBT) and shares that start across every chunk pass that places it, so a
    /// spider corridor places one spawner and later chunks skip the spider block's random draws.
    /// The layout is cached per start, which gives the same lifetime here.
    pub(super) spiders: Mutex<HashSet<usize>>,
}

/// `StructurePiecesBuilder` plus the random the pieces are generated with.
struct Shaft {
    pieces: Vec<Piece>,
    random: Legacy,
    start_min_x: i32,
    start_min_z: i32,
    entrances: Vec<[i32; 6]>,
}

fn shifted(b: [i32; 6], x: i32, y: i32, z: i32) -> [i32; 6] {
    [b[0] + x, b[1] + y, b[2] + z, b[3] + x, b[4] + y, b[5] + z]
}

impl Shaft {
    fn collides(&self, b: &[i32; 6]) -> bool {
        self.pieces.iter().any(|p| {
            let q = &p.bounds;
            q[3] >= b[0]
                && q[0] <= b[3]
                && q[5] >= b[2]
                && q[2] <= b[5]
                && q[4] >= b[1]
                && q[1] <= b[4]
        })
    }

    /// `MineshaftPieces.createRandomShaftPiece`.
    fn create_piece(&mut self, foot: [i32; 3], direction: u8, depth: i32) -> Option<Piece> {
        let selection = self.random.next_int(100);
        if selection >= 80 {
            let y1 = if self.random.next_int(4) == 0 { 6 } else { 2 };
            let base = match direction {
                SOUTH => [-1, 0, 0, 3, y1, 4],
                WEST => [-4, 0, -1, 0, y1, 3],
                EAST => [0, 0, -1, 4, y1, 3],
                _ => [-1, 0, -4, 3, y1, 0],
            };
            let bounds = shifted(base, foot[0], foot[1], foot[2]);
            (!self.collides(&bounds)).then_some(Piece {
                kind: Kind::Crossing,
                bounds,
                direction,
                depth,
                rails: false,
                spider: false,
            })
        } else if selection >= 70 {
            let base = match direction {
                SOUTH => [0, -5, 0, 2, 2, 8],
                WEST => [-8, -5, 0, 0, 2, 2],
                EAST => [0, -5, 0, 8, 2, 2],
                _ => [0, -5, -8, 2, 2, 0],
            };
            let bounds = shifted(base, foot[0], foot[1], foot[2]);
            (!self.collides(&bounds)).then_some(Piece {
                kind: Kind::Stairs,
                bounds,
                direction,
                depth,
                rails: false,
                spider: false,
            })
        } else {
            let mut length = self.random.next_int(3) + 2;
            while length > 0 {
                let block = length * 5;
                let base = match direction {
                    SOUTH => [0, 0, 0, 2, 2, block - 1],
                    WEST => [-(block - 1), 0, 0, 0, 2, 2],
                    EAST => [0, 0, 0, block - 1, 2, 2],
                    _ => [0, 0, -(block - 1), 2, 2, 0],
                };
                let bounds = shifted(base, foot[0], foot[1], foot[2]);
                if !self.collides(&bounds) {
                    // The corridor constructor draws `hasRails`, then `spiderCorridor`.
                    let rails = self.random.next_int(3) == 0;
                    let spider = !rails && self.random.next_int(23) == 0;
                    return Some(Piece {
                        kind: Kind::Corridor,
                        bounds,
                        direction,
                        depth,
                        rails,
                        spider,
                    });
                }
                length -= 1;
            }
            None
        }
    }

    /// `MineshaftPieces.generateAndAddPiece`; returns the index of the new piece.
    fn generate(&mut self, foot: [i32; 3], direction: u8, depth: i32) -> Option<usize> {
        if depth > 8
            || (foot[0] - self.start_min_x).abs() > 80
            || (foot[2] - self.start_min_z).abs() > 80
        {
            return None;
        }
        let piece = self.create_piece(foot, direction, depth + 1)?;
        self.pieces.push(piece);
        let index = self.pieces.len() - 1;
        self.add_children(index);
        Some(index)
    }

    fn add_children(&mut self, index: usize) {
        let piece = self.pieces[index];
        let [min_x, min_y, min_z, max_x, max_y, max_z] = piece.bounds;
        let depth = piece.depth;
        match piece.kind {
            Kind::Corridor => {
                let end = self.random.next_int(4);
                let dir = piece.direction;
                let y = |s: &mut Self| min_y - 1 + s.random.next_int(3);
                let (foot, to) = match dir {
                    NORTH => match end {
                        0 | 1 => ([min_x, y(self), min_z - 1], dir),
                        2 => ([min_x - 1, y(self), min_z], WEST),
                        _ => ([max_x + 1, y(self), min_z], EAST),
                    },
                    SOUTH => match end {
                        0 | 1 => ([min_x, y(self), max_z + 1], dir),
                        2 => ([min_x - 1, y(self), max_z - 3], WEST),
                        _ => ([max_x + 1, y(self), max_z - 3], EAST),
                    },
                    WEST => match end {
                        0 | 1 => ([min_x - 1, y(self), min_z], dir),
                        2 => ([min_x, y(self), min_z - 1], NORTH),
                        _ => ([min_x, y(self), max_z + 1], SOUTH),
                    },
                    _ => match end {
                        0 | 1 => ([max_x + 1, y(self), min_z], dir),
                        2 => ([max_x - 3, y(self), min_z - 1], NORTH),
                        _ => ([max_x - 3, y(self), max_z + 1], SOUTH),
                    },
                };
                self.generate(foot, to, depth);
                if depth < 8 {
                    if dir == EAST || dir == WEST {
                        let mut x = min_x + 3;
                        while x + 3 <= max_x {
                            match self.random.next_int(5) {
                                0 => {
                                    self.generate([x, min_y, min_z - 1], NORTH, depth + 1);
                                }
                                1 => {
                                    self.generate([x, min_y, max_z + 1], SOUTH, depth + 1);
                                }
                                _ => {}
                            }
                            x += 5;
                        }
                    } else {
                        let mut z = min_z + 3;
                        while z + 3 <= max_z {
                            match self.random.next_int(5) {
                                0 => {
                                    self.generate([min_x - 1, min_y, z], WEST, depth + 1);
                                }
                                1 => {
                                    self.generate([max_x + 1, min_y, z], EAST, depth + 1);
                                }
                                _ => {}
                            }
                            z += 5;
                        }
                    }
                }
            }
            Kind::Crossing => {
                let exits: [([i32; 3], u8); 3] = match piece.direction {
                    SOUTH => [
                        ([min_x + 1, min_y, max_z + 1], SOUTH),
                        ([min_x - 1, min_y, min_z + 1], WEST),
                        ([max_x + 1, min_y, min_z + 1], EAST),
                    ],
                    WEST => [
                        ([min_x + 1, min_y, min_z - 1], NORTH),
                        ([min_x + 1, min_y, max_z + 1], SOUTH),
                        ([min_x - 1, min_y, min_z + 1], WEST),
                    ],
                    EAST => [
                        ([min_x + 1, min_y, min_z - 1], NORTH),
                        ([min_x + 1, min_y, max_z + 1], SOUTH),
                        ([max_x + 1, min_y, min_z + 1], EAST),
                    ],
                    _ => [
                        ([min_x + 1, min_y, min_z - 1], NORTH),
                        ([min_x - 1, min_y, min_z + 1], WEST),
                        ([max_x + 1, min_y, min_z + 1], EAST),
                    ],
                };
                for (foot, to) in exits {
                    self.generate(foot, to, depth);
                }
                if max_y - min_y + 1 > 3 {
                    let upper: [([i32; 3], u8); 4] = [
                        ([min_x + 1, min_y + 4, min_z - 1], NORTH),
                        ([min_x - 1, min_y + 4, min_z + 1], WEST),
                        ([max_x + 1, min_y + 4, min_z + 1], EAST),
                        ([min_x + 1, min_y + 4, max_z + 1], SOUTH),
                    ];
                    for (foot, to) in upper {
                        if self.random.next(1) != 0 {
                            self.generate(foot, to, depth);
                        }
                    }
                }
            }
            Kind::Stairs => {
                let (foot, to) = match piece.direction {
                    SOUTH => ([min_x, min_y, max_z + 1], SOUTH),
                    WEST => ([min_x - 1, min_y, min_z], WEST),
                    EAST => ([max_x + 1, min_y, min_z], EAST),
                    _ => ([min_x, min_y, min_z - 1], NORTH),
                };
                self.generate(foot, to, depth);
            }
            Kind::Room => {
                let mut height_space = max_y - min_y + 1 - 3 - 1;
                if height_space <= 0 {
                    height_space = 1;
                }
                let x_span = max_x - min_x + 1;
                let z_span = max_z - min_z + 1;
                // North, south, west, east entrances, each scanned along its side.
                for side in 0..4 {
                    let span = if side < 2 { x_span } else { z_span };
                    let mut pos = 0;
                    while pos < span {
                        pos += self.random.next_int(span);
                        if pos + 3 > span {
                            break;
                        }
                        let y = min_y + self.random.next_int(height_space) + 1;
                        let (foot, to) = match side {
                            0 => ([min_x + pos, y, min_z - 1], NORTH),
                            1 => ([min_x + pos, y, max_z + 1], SOUTH),
                            2 => ([min_x - 1, y, min_z + pos], WEST),
                            _ => ([max_x + 1, y, min_z + pos], EAST),
                        };
                        if let Some(child) = self.generate(foot, to, depth) {
                            let c = self.pieces[child].bounds;
                            self.entrances.push(match side {
                                0 => [c[0], c[1], min_z, c[3], c[4], min_z + 1],
                                1 => [c[0], c[1], max_z - 1, c[3], c[4], max_z],
                                2 => [min_x, c[1], c[2], min_x + 1, c[4], c[5]],
                                _ => [max_x - 1, c[1], c[2], max_x, c[4], c[5]],
                            });
                        }
                        pos += 4;
                    }
                }
            }
        }
    }
}

impl RustGenerator {
    /// The piece boxes of the mineshaft starting in chunk `(cx, cz)`.
    pub(super) fn mineshaft(&self, mesa: bool, cx: i32, cz: i32) -> Vec<[i32; 6]> {
        self.mineshaft_layout(mesa, cx, cz)
            .pieces
            .iter()
            .map(|p| p.bounds)
            .collect()
    }

    /// The pieces of the mineshaft starting in chunk `(cx, cz)`, moved to their final height.
    pub(super) fn mineshaft_layout(&self, mesa: bool, cx: i32, cz: i32) -> Layout {
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        random.next_double();
        let west = cx * 16 + 2;
        let north = cz * 16 + 2;
        let max_x = west + 7 + random.next_int(6);
        let max_y = 54 + random.next_int(6);
        let max_z = north + 7 + random.next_int(6);
        let mut shaft = Shaft {
            pieces: vec![Piece {
                kind: Kind::Room,
                bounds: [west, 50, north, max_x, max_y, max_z],
                direction: NORTH,
                depth: 0,
                rails: false,
                spider: false,
            }],
            random,
            start_min_x: west,
            start_min_z: north,
            entrances: Vec::new(),
        };
        shaft.add_children(0);

        let overall = shaft.pieces.iter().fold(
            [i32::MAX, i32::MAX, i32::MAX, i32::MIN, i32::MIN, i32::MIN],
            |a, p| {
                let b = p.bounds;
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].min(b[2]),
                    a[3].max(b[3]),
                    a[4].max(b[4]),
                    a[5].max(b[5]),
                ]
            },
        );
        let settings = &self.generator_for(Dimension::Overworld).settings;
        let sea = settings.sea_level;
        let dy = if mesa {
            let center = [
                overall[0] + (overall[3] - overall[0] + 1) / 2,
                overall[1] + (overall[4] - overall[1] + 1) / 2,
                overall[2] + (overall[5] - overall[2] + 1) / 2,
            ];
            let surface = self.base_height(Dimension::Overworld, center[0], center[2], false);
            let target = if surface <= sea {
                sea
            } else {
                shaft.random.next_int(surface - sea + 1) + sea
            };
            target - center[1]
        } else {
            let limit = sea - 10;
            let mut y1 = overall[4] - overall[1] + 1 + settings.min_y + 1;
            if y1 < limit {
                y1 += shaft.random.next_int(limit - y1);
            }
            y1 - overall[4]
        };
        Layout {
            pieces: shaft
                .pieces
                .iter()
                .map(|p| Piece {
                    bounds: shifted(p.bounds, 0, dy, 0),
                    ..*p
                })
                .collect(),
            entrances: shaft
                .entrances
                .iter()
                .map(|b| shifted(*b, 0, dy, 0))
                .collect(),
            mesa,
            spiders: Mutex::new(HashSet::new()),
        }
    }
}
