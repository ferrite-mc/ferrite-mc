//! Start positions and piece boxes of the template-piece structures that are not jigsaw
//! structures: nether fossils and ruined portals, after vanilla `NetherFossilStructure`,
//! `NetherFossilPieces`, `RuinedPortalStructure` and `StructureTemplate.getBoundingBox`.

use super::fortress::Legacy;
use super::{Arc, Dimension, HashMap, RustGenerator};

/// A placed NBT template piece of a non-jigsaw vanilla structure.
pub(super) struct TemplatePiece {
    pub(super) location: String,
    pub(super) origin: [i32; 3],
    pub(super) rotation: u8,
    /// `0 = None`, `1 = LeftRight` (mirror Z), `2 = FrontBack` (mirror X).
    pub(super) mirror: u8,
    pub(super) pivot: [i32; 2],
    pub(super) bounds: [i32; 6],
    /// When `true`, `origin[1]` is pre-placement `90` and should be projected to terrain/ocean floor.
    pub(super) snap_to_surface: bool,
    pub(super) ocean_floor: bool,
}

/// Whether `short` (structure id without `minecraft:`) is placed via [`RustGenerator::template_pieces`].
pub(super) fn has_template_pieces(short: &str) -> bool {
    matches!(
        short,
        "nether_fossil"
            | "shipwreck"
            | "shipwreck_beached"
            | "igloo"
            | "ocean_ruin_cold"
            | "ocean_ruin_warm"
            | "mansion"
            | "end_city"
    ) || short.starts_with("ruined_portal")
}

/// `StructureTemplate.transform` for mirror (`0 = NONE`, `1 = LEFT_RIGHT`, `2 = FRONT_BACK`)
/// and the four rotations.
pub(super) fn transform(p: [i32; 3], mirror: u8, rotation: u8, pivot: [i32; 2]) -> [i32; 3] {
    let (mut x, y, mut z) = (p[0], p[1], p[2]);
    match mirror {
        1 => z = -z,
        2 => x = -x,
        _ => {}
    }
    let [px, pz] = pivot;
    match rotation & 3 {
        // CLOCKWISE_90
        1 => [px + pz - z, y, pz - px + x],
        // CLOCKWISE_180
        2 => [px + px - x, y, pz + pz - z],
        // COUNTERCLOCKWISE_90
        3 => [px - pz + z, y, px + pz - x],
        _ => [x, y, z],
    }
}

/// `StructureTemplate.getBoundingBox(position, rotation, pivot, mirror)`.
fn template_box(
    size: [i32; 3],
    position: [i32; 3],
    rotation: u8,
    mirror: u8,
    pivot: [i32; 2],
) -> [i32; 6] {
    let a = transform([0, 0, 0], mirror, rotation, pivot);
    let b = transform(
        [size[0] - 1, size[1] - 1, size[2] - 1],
        mirror,
        rotation,
        pivot,
    );
    [
        a[0].min(b[0]) + position[0],
        a[1].min(b[1]) + position[1],
        a[2].min(b[2]) + position[2],
        a[0].max(b[0]) + position[0],
        a[1].max(b[1]) + position[1],
        a[2].max(b[2]) + position[2],
    ]
}

/// A chunk's raw block ids, cached for the base-column reads of structure placement.
type Columns = std::sync::Mutex<HashMap<(u64, u8, i32, i32), Arc<(i32, Vec<u16>)>>>;

impl RustGenerator {
    /// `ChunkGenerator.getBaseColumn(x, z).getBlock(y)`: the generated block id at a position.
    pub(super) fn base_block(&self, dimension: Dimension, x: i32, y: i32, z: i32) -> u16 {
        static CACHE: std::sync::OnceLock<Columns> = std::sync::OnceLock::new();
        let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
        let key = (self.seed, dimension as u8, cx, cz);
        let hit = CACHE
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&key)
            .cloned();
        let chunk = hit.unwrap_or_else(|| {
            let mut raw = Vec::new();
            let (chunk, _) = self
                .generator_for(dimension)
                .generate_chunk_into_u16(cx, cz, &mut raw);
            let value = Arc::new((chunk.min_y(), raw));
            let mut cache = CACHE
                .get_or_init(Default::default)
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if cache.len() > 128 {
                cache.clear();
            }
            cache.insert(key, Arc::clone(&value));
            value
        });
        let index = (y - chunk.0) * 256 + z.rem_euclid(16) * 16 + x.rem_euclid(16);
        usize::try_from(index)
            .ok()
            .and_then(|i| chunk.1.get(i).copied())
            .unwrap_or(self.deco.air as u16)
    }

    /// `NetherFossilStructure.findGenerationPoint` and the piece it adds: the start position
    /// and the piece box, for the structure whose start chunk is `(cx, cz)`.
    pub(super) fn nether_fossil(&self, cx: i32, cz: i32) -> Option<([i32; 3], [i32; 6])> {
        let piece = self.nether_fossil_piece(cx, cz)?;
        Some((piece.origin, piece.bounds))
    }

    fn nether_fossil_piece(&self, cx: i32, cz: i32) -> Option<TemplatePiece> {
        let dimension = Dimension::Nether;
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        let x = cx * 16 + random.next_int(16);
        let z = cz * 16 + random.next_int(16);
        let settings = &self.generator_for(dimension).settings;
        let sea = settings.sea_level;
        let top = settings.min_y + settings.gen_height - 1 - 2;
        let mut y = 32 + random.next_int(top - 32 + 1);
        let (air, water, lava) = (
            self.deco.air as u16,
            self.deco.water as u16,
            self.deco.lava as u16,
        );
        while y > sea {
            let current = self.base_block(dimension, x, y, z);
            y -= 1;
            let below = self.base_block(dimension, x, y, z);
            if current == air && below != air && below != water && below != lava {
                break;
            }
        }
        if y <= sea {
            return None;
        }
        // `NetherFossilPieces.addPieces`: a random rotation, then one of the 14 fossils.
        let rotation = random.next_int(4) as u8;
        let fossil = random.next_int(14) + 1;
        let location = format!("nether_fossils/fossil_{fossil}");
        let size = self.assembly.template_size(&location)?;
        let position = [x, y, z];
        let bounds = template_box(size, position, rotation, 0, [0, 0]);
        Some(TemplatePiece {
            location,
            origin: position,
            rotation,
            mirror: 0,
            pivot: [0, 0],
            bounds,
            snap_to_surface: false,
            ocean_floor: false,
        })
    }

    /// `RuinedPortalStructure.findGenerationPoint`: the start position and the piece box of the
    /// ruined portal structure `id` whose start chunk is `(cx, cz)`.
    pub(super) fn ruined_portal(
        &self,
        dimension: Dimension,
        id: &str,
        cx: i32,
        cz: i32,
    ) -> Option<([i32; 3], [i32; 6])> {
        let piece = self.ruined_portal_piece(dimension, id, cx, cz)?;
        Some((piece.origin, piece.bounds))
    }

    fn ruined_portal_piece(
        &self,
        dimension: Dimension,
        id: &str,
        cx: i32,
        cz: i32,
    ) -> Option<TemplatePiece> {
        struct Setup {
            placement: String,
            air_pocket: f32,
            weight: f32,
        }
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        let json = self.assembly.structure_json(short)?;
        let setups: Vec<Setup> = json["setups"]
            .as_array()?
            .iter()
            .map(|s| Setup {
                placement: s["placement"]
                    .as_str()
                    .unwrap_or("on_land_surface")
                    .to_owned(),
                air_pocket: s["air_pocket_probability"].as_f64().unwrap_or(0.0) as f32,
                weight: s["weight"].as_f64().unwrap_or(1.0) as f32,
            })
            .collect();
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        let setup = if setups.len() > 1 {
            let mut total = 0.0f32;
            for s in &setups {
                total += s.weight;
            }
            let mut pick = random.next_float();
            let mut chosen = None;
            for s in &setups {
                pick -= s.weight / total;
                if pick < 0.0 {
                    chosen = Some(s);
                    break;
                }
            }
            chosen?
        } else {
            setups.first()?
        };
        let air_pocket = if setup.air_pocket == 0.0 {
            false
        } else if setup.air_pocket == 1.0 {
            true
        } else {
            random.next_float() < setup.air_pocket
        };
        let template = if random.next_float() < 0.05 {
            format!("ruined_portal/giant_portal_{}", random.next_int(3) + 1)
        } else {
            format!("ruined_portal/portal_{}", random.next_int(10) + 1)
        };
        let size = self.assembly.template_size(&template)?;
        let rotation = random.next_int(4) as u8;
        let mirror = if random.next_float() >= 0.5 { 2 } else { 0 };
        let pivot = [size[0] / 2, size[2] / 2];
        let base = [cx * 16, 0, cz * 16];
        let bounds = template_box(size, base, rotation, mirror, pivot);
        let center_x = bounds[0] + (bounds[3] - bounds[0] + 1) / 2;
        let center_z = bounds[2] + (bounds[5] - bounds[2] + 1) / 2;
        let ocean_floor = setup.placement == "on_ocean_floor";
        let surface_y = || self.base_height(dimension, center_x, center_z, ocean_floor) - 1;
        let span = bounds[4] - bounds[1] + 1;
        let min_y = self.generator_for(dimension).settings.min_y + 15;
        let between = |random: &mut Legacy, lo: i32, hi: i32| random.next_int(hi - lo + 1) + lo;
        let interval = |random: &mut Legacy, lo: i32, hi: i32| {
            if lo < hi { between(random, lo, hi) } else { hi }
        };
        let start_y = match setup.placement.as_str() {
            "in_nether" => {
                if air_pocket {
                    between(&mut random, 32, 100)
                } else if random.next_float() < 0.5 {
                    between(&mut random, 27, 29)
                } else {
                    between(&mut random, 29, 100)
                }
            }
            "in_mountain" => interval(&mut random, 70, surface_y() - span),
            "underground" => interval(&mut random, min_y, surface_y() - span),
            "partly_buried" => surface_y() - span + between(&mut random, 2, 8),
            _ => surface_y(),
        };
        let corners = [
            (bounds[0], bounds[2]),
            (bounds[3], bounds[2]),
            (bounds[0], bounds[5]),
            (bounds[3], bounds[5]),
        ];
        let (air, water, lava) = (
            self.deco.air as u16,
            self.deco.water as u16,
            self.deco.lava as u16,
        );
        let opaque = |state: u16| {
            if ocean_floor {
                state != air && state != water && state != lava
            } else {
                state != air
            }
        };
        let mut y = start_y;
        let mut found = None;
        while y > min_y {
            let solid = corners
                .iter()
                .filter(|&&(x, z)| opaque(self.base_block(dimension, x, y, z)))
                .count();
            if solid >= 3 {
                found = Some(y);
                break;
            }
            y -= 1;
        }
        let projected = found.unwrap_or(y);
        let origin = [base[0], projected, base[2]];
        let bounds = template_box(size, origin, rotation, mirror, pivot);
        Some(TemplatePiece {
            location: template,
            origin,
            rotation,
            mirror,
            pivot,
            bounds,
            snap_to_surface: false,
            ocean_floor,
        })
    }

    /// The placed NBT template pieces of a non-jigsaw template structure starting in `(cx, cz)`.
    pub(super) fn template_pieces(
        &self,
        dimension: Dimension,
        id: &str,
        cx: i32,
        cz: i32,
    ) -> Option<Vec<TemplatePiece>> {
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        if short == "nether_fossil" {
            return self.nether_fossil_piece(cx, cz).map(|p| vec![p]);
        }
        if short.starts_with("ruined_portal") {
            return self
                .ruined_portal_piece(dimension, short, cx, cz)
                .map(|p| vec![p]);
        }
        if dimension == Dimension::End && short == "end_city" {
            return self.end_city_pieces(cx, cz);
        }
        if dimension != Dimension::Overworld {
            return None;
        }
        match short {
            "shipwreck" | "shipwreck_beached" => self
                .shipwreck_piece(short == "shipwreck_beached", cx, cz)
                .map(|p| vec![p]),
            "igloo" => self.igloo_pieces(cx, cz),
            "ocean_ruin_cold" | "ocean_ruin_warm" => {
                self.ocean_ruin_pieces(short == "ocean_ruin_cold", cx, cz)
            }
            "mansion" => self.mansion_pieces(cx, cz),
            _ => None,
        }
    }

    /// The piece boxes of a template-piece structure that is neither a jigsaw nor a fortress.
    pub(super) fn template_piece_boxes(
        &self,
        dimension: Dimension,
        id: &str,
        cx: i32,
        cz: i32,
    ) -> Option<Vec<[i32; 6]>> {
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        if short == "nether_fossil" {
            return self.nether_fossil(cx, cz).map(|(_, b)| vec![b]);
        }
        if short.starts_with("ruined_portal") {
            return self
                .ruined_portal(dimension, short, cx, cz)
                .map(|(_, b)| vec![b]);
        }
        if dimension == Dimension::End && short == "end_city" {
            return self.end_city(cx, cz);
        }
        if dimension != Dimension::Overworld {
            return None;
        }
        match short {
            "buried_treasure" => Some(vec![[
                cx * 16 + 9,
                90,
                cz * 16 + 9,
                cx * 16 + 9,
                90,
                cz * 16 + 9,
            ]]),
            "shipwreck" | "shipwreck_beached" => self
                .shipwreck(short == "shipwreck_beached", cx, cz)
                .map(|b| vec![b]),
            "stronghold" => Some(
                super::stronghold::layout(self.seed, cx, cz, 63, -64)
                    .iter()
                    .map(|p| p.bounds)
                    .collect(),
            ),
            "igloo" => self.igloo(cx, cz),
            "mansion" => self.mansion(cx, cz),
            // `OceanMonumentStructure.createTopPiece`: 58x23x58 at (minX - 29, 39, minZ - 29).
            "monument" => Some(vec![[
                cx * 16 - 29,
                39,
                cz * 16 - 29,
                cx * 16 - 29 + 57,
                39 + 22,
                cz * 16 - 29 + 57,
            ]]),
            "mineshaft" | "mineshaft_mesa" => {
                Some(self.mineshaft(short == "mineshaft_mesa", cx, cz))
            }
            "ocean_ruin_cold" | "ocean_ruin_warm" => {
                self.ocean_ruins(short == "ocean_ruin_cold", cx, cz)
            }
            "swamp_hut" | "desert_pyramid" | "jungle_pyramid" => {
                Some(vec![self.scattered_feature(short, cx, cz)])
            }
            _ => None,
        }
    }

    /// `OceanRuinStructure.generatePieces` / `OceanRuinPieces.addPieces`: the main ruin (three
    /// stacked brick/cracked/mossy variants when cold) and the optional cluster of small ruins.
    fn ocean_ruins(&self, cold: bool, cx: i32, cz: i32) -> Option<Vec<[i32; 6]>> {
        self.ocean_ruin_pieces(cold, cx, cz)
            .map(|ps| ps.into_iter().map(|p| p.bounds).collect())
    }

    fn ocean_ruin_pieces(&self, cold: bool, cx: i32, cz: i32) -> Option<Vec<TemplatePiece>> {
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        let rotation = random.next_int(4) as u8;
        let (large_probability, cluster_probability) = (0.3_f32, 0.9_f32);
        let is_large = random.next_float() <= large_probability;
        let mut pieces = Vec::new();
        let position = [cx * 16, 90, cz * 16];
        self.ocean_ruin_piece(cold, is_large, position, rotation, &mut random, &mut pieces)?;
        if is_large && random.next_float() <= cluster_probability {
            let corner = transform([15, 0, 15], 0, rotation, [0, 0]);
            let corner = [
                corner[0] + position[0],
                corner[1] + position[1],
                corner[2] + position[2],
            ];
            let parent = [
                position[0].min(corner[0]),
                position[2].min(corner[2]),
                position[0].max(corner[0]),
                position[2].max(corner[2]),
            ];
            let origin = [
                position[0].min(corner[0]),
                position[1],
                position[2].min(corner[2]),
            ];
            let between = |random: &mut Legacy, lo: i32, hi: i32| {
                if lo >= hi {
                    lo
                } else {
                    random.next_int(hi - lo + 1) + lo
                }
            };
            let mut positions = Vec::with_capacity(8);
            let mut push = |dx: i32, dz: i32| {
                positions.push([origin[0] + dx, origin[1], origin[2] + dz]);
            };
            push(
                -16 + between(&mut random, 1, 8),
                16 + between(&mut random, 1, 7),
            );
            push(-16 + between(&mut random, 1, 8), between(&mut random, 1, 7));
            push(
                -16 + between(&mut random, 1, 8),
                -16 + between(&mut random, 4, 8),
            );
            push(between(&mut random, 1, 7), 16 + between(&mut random, 1, 7));
            push(between(&mut random, 1, 7), -16 + between(&mut random, 4, 6));
            push(
                16 + between(&mut random, 1, 7),
                16 + between(&mut random, 3, 8),
            );
            push(16 + between(&mut random, 1, 7), between(&mut random, 1, 7));
            push(
                16 + between(&mut random, 1, 7),
                -16 + between(&mut random, 4, 8),
            );
            let ruins = between(&mut random, 4, 8);
            for _ in 0..ruins {
                if positions.is_empty() {
                    continue;
                }
                let index = random.next_int(positions.len() as i32) as usize;
                let at = positions.remove(index);
                let next_rotation = random.next_int(4) as u8;
                let next = transform([5, 0, 6], 0, next_rotation, [0, 0]);
                let next = [next[0] + at[0], next[2] + at[2]];
                let (lo_x, hi_x) = (at[0].min(next[0]), at[0].max(next[0]));
                let (lo_z, hi_z) = (at[2].min(next[1]), at[2].max(next[1]));
                let intersects = lo_x <= parent[2]
                    && hi_x >= parent[0]
                    && lo_z <= parent[3]
                    && hi_z >= parent[1];
                if !intersects {
                    self.ocean_ruin_piece(
                        cold,
                        false,
                        at,
                        next_rotation,
                        &mut random,
                        &mut pieces,
                    )?;
                }
            }
        }
        Some(pieces)
    }

    /// `OceanRuinPieces.addPiece`: one warm template or the three cold variants of one index.
    fn ocean_ruin_piece(
        &self,
        cold: bool,
        large: bool,
        position: [i32; 3],
        rotation: u8,
        random: &mut Legacy,
        pieces: &mut Vec<TemplatePiece>,
    ) -> Option<()> {
        let names: Vec<String> = if cold {
            let (len, prefixes): (i32, [&str; 3]) = if large {
                (4, ["big_brick", "big_cracked", "big_mossy"])
            } else {
                (8, ["brick", "cracked", "mossy"])
            };
            let index = random.next_int(len);
            // The big variants are numbered 1, 2, 3 and 8.
            let number = if large && index == 3 { 8 } else { index + 1 };
            prefixes
                .iter()
                .map(|prefix| format!("underwater_ruin/{prefix}_{number}"))
                .collect()
        } else if large {
            let index = random.next_int(4);
            vec![format!("underwater_ruin/big_warm_{}", index + 4)]
        } else {
            let index = random.next_int(8);
            vec![format!("underwater_ruin/warm_{}", index + 1)]
        };
        for name in names {
            let size = self.assembly.template_size(&name)?;
            let bounds = template_box(size, position, rotation, 0, [0, 0]);
            pieces.push(TemplatePiece {
                location: name,
                origin: position,
                rotation,
                mirror: 0,
                pivot: [0, 0],
                bounds,
                snap_to_surface: true,
                ocean_floor: true,
            });
        }
        Some(())
    }

    /// `ShipwreckStructure.generatePieces`: a random rotation, then a random template, placed
    /// around the pivot `(4, 0, 15)` at the chunk corner and `y = 90` (its placement moves it).
    fn shipwreck(&self, beached: bool, cx: i32, cz: i32) -> Option<[i32; 6]> {
        self.shipwreck_piece(beached, cx, cz).map(|p| p.bounds)
    }

    fn shipwreck_piece(&self, beached: bool, cx: i32, cz: i32) -> Option<TemplatePiece> {
        const BEACHED: [&str; 11] = [
            "with_mast",
            "sideways_full",
            "sideways_fronthalf",
            "sideways_backhalf",
            "rightsideup_full",
            "rightsideup_fronthalf",
            "rightsideup_backhalf",
            "with_mast_degraded",
            "rightsideup_full_degraded",
            "rightsideup_fronthalf_degraded",
            "rightsideup_backhalf_degraded",
        ];
        const OCEAN: [&str; 20] = [
            "with_mast",
            "upsidedown_full",
            "upsidedown_fronthalf",
            "upsidedown_backhalf",
            "sideways_full",
            "sideways_fronthalf",
            "sideways_backhalf",
            "rightsideup_full",
            "rightsideup_fronthalf",
            "rightsideup_backhalf",
            "with_mast_degraded",
            "upsidedown_full_degraded",
            "upsidedown_fronthalf_degraded",
            "upsidedown_backhalf_degraded",
            "sideways_full_degraded",
            "sideways_fronthalf_degraded",
            "sideways_backhalf_degraded",
            "rightsideup_full_degraded",
            "rightsideup_fronthalf_degraded",
            "rightsideup_backhalf_degraded",
        ];
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        let rotation = random.next_int(4) as u8;
        let names: &[&str] = if beached { &BEACHED } else { &OCEAN };
        let name = names[random.next_int(names.len() as i32) as usize];
        let location = format!("shipwreck/{name}");
        let size = self.assembly.template_size(&location)?;
        let origin = [cx * 16, 90, cz * 16];
        let bounds = template_box(size, origin, rotation, 0, [4, 15]);
        Some(TemplatePiece {
            location,
            origin,
            rotation,
            mirror: 0,
            pivot: [4, 15],
            bounds,
            snap_to_surface: true,
            ocean_floor: !beached,
        })
    }

    /// `IglooPieces.addPieces`: the optional laboratory and ladder shaft, then the top piece.
    fn igloo(&self, cx: i32, cz: i32) -> Option<Vec<[i32; 6]>> {
        self.igloo_pieces(cx, cz)
            .map(|ps| ps.into_iter().map(|p| p.bounds).collect())
    }

    fn igloo_pieces(&self, cx: i32, cz: i32) -> Option<Vec<TemplatePiece>> {
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        let rotation = random.next_int(4) as u8;
        let base = [cx * 16, 90, cz * 16];
        let piece = |name: &str, pivot: [i32; 2], offset: [i32; 3], depth: i32| {
            let location = format!("igloo/{name}");
            let size = self.assembly.template_size(&location)?;
            let origin = [
                base[0] + offset[0],
                base[1] + offset[1] - depth,
                base[2] + offset[2],
            ];
            let bounds = template_box(size, origin, rotation, 0, pivot);
            Some(TemplatePiece {
                location,
                origin,
                rotation,
                mirror: 0,
                pivot,
                bounds,
                snap_to_surface: true,
                ocean_floor: false,
            })
        };
        let mut pieces = Vec::new();
        if random.next_double() < 0.5 {
            let depth = random.next_int(8) + 4;
            pieces.push(piece("bottom", [3, 7], [0, -3, -2], depth * 3)?);
            for i in 0..depth - 1 {
                pieces.push(piece("middle", [1, 1], [2, -3, 4], i * 3)?);
            }
        }
        pieces.push(piece("top", [3, 5], [0, 0, 0], 0)?);
        Some(pieces)
    }

    /// `ScatteredFeaturePiece` (`SinglePieceStructure`): a fixed-size box at the chunk corner whose
    /// x/z extents swap with the random horizontal orientation. `y` is the pre-placement floor 64.
    fn scattered_feature(&self, short: &str, cx: i32, cz: i32) -> [i32; 6] {
        let (width, height, depth) = match short {
            "swamp_hut" => (7, 7, 9),
            "desert_pyramid" => (21, 15, 21),
            _ => (12, 10, 15),
        };
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        // `Direction.Plane.HORIZONTAL`: north, east, south, west.
        let along_z = random.next_int(4) % 2 == 0;
        let (sx, sz) = if along_z {
            (width, depth)
        } else {
            (depth, width)
        };
        let (west, north) = (cx * 16, cz * 16);
        [
            west,
            64,
            north,
            west + sx - 1,
            64 + height - 1,
            north + sz - 1,
        ]
    }
}
