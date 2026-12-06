//! Piece boxes of end cities, after vanilla `EndCityStructure` and `EndCityPieces` (the house
//! tower, towers, fat towers, bridges and the ship, with their collision checks).

use super::fortress::Legacy;
use super::{Dimension, RustGenerator};

type Pos = [i32; 3];

const NONE: u8 = 0;
const CW90: u8 = 1;
const CW180: u8 = 2;
const CCW90: u8 = 3;

#[derive(Clone)]
struct Piece {
    location: String,
    position: Pos,
    rotation: u8,
    bounds: [i32; 6],
    /// `StructurePiece.genDepth`; the collision tag the generators assign.
    tag: i32,
}

fn rotate_pos(pos: Pos, rotation: u8) -> Pos {
    match rotation & 3 {
        1 => [-pos[2], pos[1], pos[0]],
        2 => [-pos[0], pos[1], -pos[2]],
        3 => [pos[2], pos[1], -pos[0]],
        _ => pos,
    }
}

fn intersects(a: &[i32; 6], b: &[i32; 6]) -> bool {
    a[3] >= b[0] && a[0] <= b[3] && a[5] >= b[2] && a[2] <= b[5] && a[4] >= b[1] && a[1] <= b[4]
}

struct Builder<'a> {
    generator: &'a RustGenerator,
    random: Legacy,
    ship_created: bool,
    missing: bool,
}

impl Builder<'_> {
    /// `new EndCityPiece(...)`: the template's box at `position` (rotation pivot at the origin).
    fn piece(&mut self, name: &str, position: Pos, rotation: u8) -> Piece {
        let location = format!("end_city/{name}");
        let size = self
            .generator
            .assembly
            .template_size(&location)
            .unwrap_or_else(|| {
                self.missing = true;
                [1, 1, 1]
            });
        let a = rotate_pos([0, 0, 0], rotation);
        let b = rotate_pos([size[0] - 1, size[1] - 1, size[2] - 1], rotation);
        Piece {
            location,
            position,
            rotation,
            bounds: [
                a[0].min(b[0]) + position[0],
                a[1].min(b[1]) + position[1],
                a[2].min(b[2]) + position[2],
                a[0].max(b[0]) + position[0],
                a[1].max(b[1]) + position[1],
                a[2].max(b[2]) + position[2],
            ],
            tag: 0,
        }
    }

    /// `EndCityPieces.addPiece`: a child placed at `offset` in the parent's frame.
    fn add_piece(&mut self, parent: &Piece, offset: Pos, name: &str, rotation: u8) -> Piece {
        let origin = rotate_pos(offset, parent.rotation);
        let position = [
            parent.position[0] + origin[0],
            parent.position[1] + origin[1],
            parent.position[2] + origin[2],
        ];
        self.piece(name, position, rotation)
    }

    /// `addHelper(pieces, addPiece(...))`: the piece is stored and also returned.
    fn push(
        &mut self,
        pieces: &mut Vec<Piece>,
        parent: &Piece,
        offset: Pos,
        name: &str,
        rotation: u8,
    ) -> Piece {
        let child = self.add_piece(parent, offset, name, rotation);
        pieces.push(child.clone());
        child
    }

    fn set_tag(pieces: &mut [Piece], piece: &mut Piece, tag: i32) {
        piece.tag = tag;
        if let Some(last) = pieces.last_mut() {
            last.tag = tag;
        }
    }

    /// `EndCityPieces.recursiveChildren` for the generators that take no offset.
    fn recursive_children(
        &mut self,
        kind: Section,
        depth: i32,
        parent: &Piece,
        pieces: &mut Vec<Piece>,
    ) -> bool {
        self.recursive_children_with(kind, depth, parent, [0, 0, 0], pieces)
    }

    fn generate(
        &mut self,
        kind: Section,
        depth: i32,
        parent: &Piece,
        pieces: &mut Vec<Piece>,
    ) -> bool {
        match kind {
            Section::HouseTower => self.house_tower_at(depth, parent, [0, 0, 0], pieces),
            Section::Tower => self.tower(depth, parent, pieces),
            Section::TowerBridge => self.tower_bridge(depth, parent, pieces),
            Section::FatTower => self.fat_tower(depth, parent, pieces),
        }
    }

    fn tower(&mut self, depth: i32, parent: &Piece, pieces: &mut Vec<Piece>) -> bool {
        let rotation = parent.rotation;
        let (dx, dz) = (3 + self.random.next_int(2), 3 + self.random.next_int(2));
        let mut last = self.push(pieces, parent, [dx, -3, dz], "tower_base", rotation);
        last = self.push(pieces, &last, [0, 7, 0], "tower_piece", rotation);
        let mut bridge = if self.random.next_int(3) == 0 {
            Some(last.clone())
        } else {
            None
        };
        let height = 1 + self.random.next_int(3);
        for i in 0..height {
            last = self.push(pieces, &last, [0, 4, 0], "tower_piece", rotation);
            if i < height - 1 && self.random.next(1) != 0 {
                bridge = Some(last.clone());
            }
        }
        if let Some(bridge) = bridge {
            for (extra, offset) in [
                (NONE, [1, -1, 0]),
                (CW90, [6, -1, 1]),
                (CCW90, [0, -1, 5]),
                (CW180, [5, -1, 6]),
            ] {
                if self.random.next(1) != 0 {
                    let start = self.push(
                        pieces,
                        &bridge,
                        offset,
                        "bridge_end",
                        (rotation + extra) & 3,
                    );
                    self.recursive_children(Section::TowerBridge, depth + 1, &start, pieces);
                }
            }
            self.push(pieces, &last, [-1, 4, -1], "tower_top", rotation);
        } else {
            if depth != 7 {
                return self.recursive_children(Section::FatTower, depth + 1, &last, pieces);
            }
            self.push(pieces, &last, [-1, 4, -1], "tower_top", rotation);
        }
        true
    }

    fn tower_bridge(&mut self, depth: i32, parent: &Piece, pieces: &mut Vec<Piece>) -> bool {
        let rotation = parent.rotation;
        let length = self.random.next_int(4) + 1;
        let mut last = self.push(pieces, parent, [0, 0, -4], "bridge_piece", rotation);
        Self::set_tag(pieces, &mut last, -1);
        let mut next_y = 0;
        for _ in 0..length {
            if self.random.next(1) != 0 {
                last = self.push(pieces, &last, [0, next_y, -4], "bridge_piece", rotation);
                next_y = 0;
            } else {
                if self.random.next(1) != 0 {
                    last = self.push(
                        pieces,
                        &last,
                        [0, next_y, -4],
                        "bridge_steep_stairs",
                        rotation,
                    );
                } else {
                    last = self.push(
                        pieces,
                        &last,
                        [0, next_y, -8],
                        "bridge_gentle_stairs",
                        rotation,
                    );
                }
                next_y = 4;
            }
        }
        if !self.ship_created && self.random.next_int(10 - depth) == 0 {
            let offset = [
                -8 + self.random.next_int(8),
                next_y,
                -70 + self.random.next_int(10),
            ];
            self.push(pieces, &last, offset, "ship", rotation);
            self.ship_created = true;
        } else if !self.recursive_children_with(
            Section::HouseTower,
            depth + 1,
            &last,
            [-3, next_y + 1, -11],
            pieces,
        ) {
            return false;
        }
        let mut end = self.push(
            pieces,
            &last,
            [4, next_y, 0],
            "bridge_end",
            (rotation + CW180) & 3,
        );
        Self::set_tag(pieces, &mut end, -1);
        true
    }

    /// `recursiveChildren` with the offset the house tower places its base floor at.
    fn recursive_children_with(
        &mut self,
        kind: Section,
        depth: i32,
        parent: &Piece,
        offset: Pos,
        pieces: &mut Vec<Piece>,
    ) -> bool {
        if depth > 8 {
            return false;
        }
        let mut children = Vec::new();
        let ok = match kind {
            // The house tower's base floor is placed at the bridge's `offset`.
            Section::HouseTower => self.house_tower_at(depth, parent, offset, &mut children),
            _ => self.generate(kind, depth, parent, &mut children),
        };
        if ok {
            let mut collision = false;
            let tag = self.random.next(32);
            for child in &mut children {
                child.tag = tag;
                let hit = pieces.iter().find(|p| intersects(&p.bounds, &child.bounds));
                if hit.is_some_and(|p| p.tag != parent.tag) {
                    collision = true;
                    break;
                }
            }
            if !collision {
                pieces.extend(children);
                return true;
            }
        }
        false
    }

    fn house_tower_at(
        &mut self,
        depth: i32,
        parent: &Piece,
        offset: Pos,
        pieces: &mut Vec<Piece>,
    ) -> bool {
        if depth > 8 {
            return false;
        }
        let rotation = parent.rotation;
        let mut last = self.push(pieces, parent, offset, "base_floor", rotation);
        let floors = self.random.next_int(3);
        if floors == 0 {
            self.push(pieces, &last, [-1, 4, -1], "base_roof", rotation);
        } else if floors == 1 {
            last = self.push(pieces, &last, [-1, 0, -1], "second_floor_2", rotation);
            last = self.push(pieces, &last, [-1, 8, -1], "second_roof", rotation);
            self.recursive_children(Section::Tower, depth + 1, &last, pieces);
        } else if floors == 2 {
            last = self.push(pieces, &last, [-1, 0, -1], "second_floor_2", rotation);
            last = self.push(pieces, &last, [-1, 4, -1], "third_floor_2", rotation);
            last = self.push(pieces, &last, [-1, 8, -1], "third_roof", rotation);
            self.recursive_children(Section::Tower, depth + 1, &last, pieces);
        }
        true
    }

    fn fat_tower(&mut self, depth: i32, parent: &Piece, pieces: &mut Vec<Piece>) -> bool {
        let rotation = parent.rotation;
        let mut last = self.push(pieces, parent, [-3, 4, -3], "fat_tower_base", rotation);
        last = self.push(pieces, &last, [0, 4, 0], "fat_tower_middle", rotation);
        let mut i = 0;
        while i < 2 && self.random.next_int(3) != 0 {
            last = self.push(pieces, &last, [0, 8, 0], "fat_tower_middle", rotation);
            for (extra, offset) in [
                (NONE, [4, -1, 0]),
                (CW90, [12, -1, 4]),
                (CCW90, [0, -1, 8]),
                (CW180, [8, -1, 12]),
            ] {
                if self.random.next(1) != 0 {
                    let start =
                        self.push(pieces, &last, offset, "bridge_end", (rotation + extra) & 3);
                    self.recursive_children(Section::TowerBridge, depth + 1, &start, pieces);
                }
            }
            i += 1;
        }
        self.push(pieces, &last, [-2, 8, -2], "fat_tower_top", rotation);
        true
    }
}

#[derive(Clone, Copy)]
enum Section {
    HouseTower,
    Tower,
    TowerBridge,
    FatTower,
}

impl RustGenerator {
    /// The piece boxes of the end city starting in chunk `(cx, cz)`.
    pub(super) fn end_city(&self, cx: i32, cz: i32) -> Option<Vec<[i32; 6]>> {
        self.end_city_pieces(cx, cz)
            .map(|ps| ps.into_iter().map(|p| p.bounds).collect())
    }

    /// The placed template pieces of the end city starting in chunk `(cx, cz)`.
    pub(super) fn end_city_pieces(
        &self,
        cx: i32,
        cz: i32,
    ) -> Option<Vec<super::pieces::TemplatePiece>> {
        let (x, y, z) = self.generation_point(Dimension::End, "end_city", cx, cz)?;
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        let rotation = random.next_int(4) as u8;
        let mut builder = Builder {
            generator: self,
            random,
            ship_created: false,
            missing: false,
        };
        let mut pieces = Vec::new();
        let mut last = builder.piece("base_floor", [x, y, z], rotation);
        pieces.push(last.clone());
        last = builder.push(&mut pieces, &last, [-1, 0, -1], "second_floor_1", rotation);
        last = builder.push(&mut pieces, &last, [-1, 4, -1], "third_floor_1", rotation);
        last = builder.push(&mut pieces, &last, [-1, 8, -1], "third_roof", rotation);
        builder.recursive_children(Section::Tower, 1, &last, &mut pieces);
        (!builder.missing).then(|| {
            pieces
                .into_iter()
                .map(|p| super::pieces::TemplatePiece {
                    location: p.location,
                    origin: p.position,
                    rotation: p.rotation,
                    mirror: 0,
                    pivot: [0, 0],
                    bounds: p.bounds,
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
                })
                .collect()
        })
    }
}
