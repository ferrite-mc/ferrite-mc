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
    /// `RuinedPortalPiece` mossiness, fed to the `BlockAgeProcessor` equivalent.
    pub(super) mossiness: f32,
    /// `RuinedPortalPiece` air pocket: when false, template air is ignored.
    pub(super) air_pocket: bool,
    /// Only ruined portals run the rule and block-age processor chain.
    pub(super) ruined_portal: bool,
    /// `RuinedPortalPiece` overgrown property (jungle/swamp setups).
    pub(super) overgrown: bool,
    /// `RuinedPortalPiece` cold property (coldEnoughToSnow when `can_be_cold` is set).
    pub(super) cold: bool,
    /// `RuinedPortalPiece` vines property (`ruined_portal_jungle` / `ruined_portal_swamp`).
    pub(super) vines: bool,
    /// `RuinedPortalPiece` blackstone property (`ruined_portal_nether`).
    pub(super) replace_with_blackstone: bool,
    /// Placement is `in_nether` (suppresses random lava -> magma_block conversion).
    pub(super) in_nether: bool,
    /// Position of the structure id among `surface_structures` (registry order), for the
    /// feature-seeded post-process random.
    pub(super) feature_index: i64,
}

/// Whether a template block is a block entity vanilla treats as a `RandomizableContainer`.
pub(super) fn is_randomizable_container(state: u16) -> bool {
    ferrite_data::blocks::state(state).is_some_and(|(name, _)| {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        matches!(
            name,
            "chest" | "trapped_chest" | "barrel" | "dispenser" | "dropper" | "hopper"
        ) || name.ends_with("shulker_box")
    })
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
            mossiness: f32,
            overgrown: bool,
            can_be_cold: bool,
            vines: bool,
            replace_with_blackstone: bool,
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
                mossiness: s["mossiness"].as_f64().unwrap_or(0.0) as f32,
                overgrown: s["overgrown"].as_bool().unwrap_or(false),
                can_be_cold: s["can_be_cold"].as_bool().unwrap_or(false),
                vines: s["vines"].as_bool().unwrap_or(false),
                replace_with_blackstone: s["replace_with_blackstone"].as_bool().unwrap_or(false),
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
        let in_nether = dimension == Dimension::Nether || setup.placement == "in_nether";
        let cold = setup.can_be_cold
            && !in_nether
            && is_cold_portal_biome(
                &self.biome_name_of(
                    self.generator_for(dimension)
                        .biome_id_at(origin[0], origin[1], origin[2]),
                ),
                origin[1],
            );
        Some(TemplatePiece {
            location: template,
            origin,
            rotation,
            mirror,
            pivot,
            bounds,
            snap_to_surface: false,
            ocean_floor,
            mossiness: setup.mossiness,
            air_pocket,
            ruined_portal: true,
            overgrown: setup.overgrown,
            cold,
            vines: setup.vines,
            replace_with_blackstone: setup.replace_with_blackstone,
            in_nether,
            feature_index: match short {
                "ruined_portal" => 28,
                "ruined_portal_desert" => 29,
                "ruined_portal_jungle" => 30,
                "ruined_portal_mountain" => 31,
                "ruined_portal_nether" => 32,
                "ruined_portal_ocean" => 33,
                "ruined_portal_swamp" => 34,
                _ => 28,
            },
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

/// `BlockAgeProcessor.processBlock` (26.3) for one placed template block. The processor draws
/// from a random seeded with `Mth.getSeed` of the world position, so draw order is local to the
/// block and matches vanilla without replaying the whole piece.
pub(super) fn age_block(state: u16, mossiness: f32, x: i32, y: i32, z: i32) -> u16 {
    use crate::game::structure_template::parse_state;
    use ferrite_worldgen::random::{LegacyRandom, get_seed};

    fn next_float(random: &mut LegacyRandom) -> f32 {
        random.next(24) as f32 / (1u32 << 24) as f32
    }
    fn facing_stairs(random: &mut LegacyRandom, target: &str, fallback: u16) -> u16 {
        const FACING: [&str; 4] = ["north", "east", "south", "west"];
        const HALF: [&str; 2] = ["top", "bottom"];
        let facing = FACING[random.next_int_bounded(4) as usize];
        let half = HALF[random.next_int_bounded(2) as usize];
        parse_state(&format!("{target}[facing={facing},half={half}]")).unwrap_or(fallback)
    }

    let Some((name, props)) = ferrite_data::blocks::state(state) else {
        return state;
    };
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let same_props = |target: &str| ferrite_data::blocks::state_id(target, props).unwrap_or(state);
    let default = |target: &str| ferrite_data::blocks::default_state(target).unwrap_or(state);
    let mut random = LegacyRandom::new(get_seed(x, y, z));

    match short {
        "stone_bricks" | "stone" | "chiseled_stone_bricks" => {
            if next_float(&mut random) >= 0.5 {
                return state;
            }
            // Vanilla builds both replacement arrays eagerly, so the two stair states draw
            // their facing and half before the mossiness float and the pick.
            let plain_stairs = facing_stairs(&mut random, "minecraft:stone_brick_stairs", state);
            let mossy_stairs =
                facing_stairs(&mut random, "minecraft:mossy_stone_brick_stairs", state);
            let mossy = next_float(&mut random) < mossiness;
            let pick = random.next_int_bounded(2);
            match (mossy, pick) {
                (true, 0) => same_props("minecraft:mossy_stone_bricks"),
                (true, _) => mossy_stairs,
                (false, 0) => same_props("minecraft:cracked_stone_bricks"),
                (false, _) => plain_stairs,
            }
        }
        _ if short.ends_with("_stairs") => {
            if next_float(&mut random) >= 0.5 {
                return state;
            }
            let mossy = next_float(&mut random) < mossiness;
            let pick = random.next_int_bounded(2);
            match (mossy, pick) {
                (true, 0) => same_props("minecraft:mossy_stone_brick_stairs"),
                (true, _) => default("minecraft:mossy_stone_brick_slab"),
                (false, 0) => default("minecraft:stone_slab"),
                (false, _) => default("minecraft:stone_brick_slab"),
            }
        }
        _ if short.ends_with("_slab") => {
            if next_float(&mut random) < mossiness {
                same_props("minecraft:mossy_stone_brick_slab")
            } else {
                state
            }
        }
        _ if short.ends_with("_wall") => {
            if next_float(&mut random) < mossiness {
                same_props("minecraft:mossy_stone_brick_wall")
            } else {
                state
            }
        }
        "obsidian" => {
            if next_float(&mut random) < 0.15 {
                default("minecraft:crying_obsidian")
            } else {
                state
            }
        }
        _ => state,
    }
}

/// `RuinedPortalPiece`'s `RuleProcessor` + optional `blackstone` swap for nether portals:
/// gold gone 30%, lava to magma (unless `in_nether`), netherrack to magma 7% when not `cold`.
#[cfg(test)]
pub(super) fn apply_rules(state: u16, ocean_floor: bool, x: i32, y: i32, z: i32) -> u16 {
    apply_rules_with(state, ocean_floor, false, false, false, x, y, z)
}

/// Full parameterised `RuinedPortalPiece` processor respecting `cold`, `replace_with_blackstone`,
/// and `in_nether`.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_rules_with(
    state: u16,
    ocean_floor: bool,
    cold: bool,
    replace_with_blackstone: bool,
    in_nether: bool,
    x: i32,
    y: i32,
    z: i32,
) -> u16 {
    use ferrite_worldgen::random::{LegacyRandom, get_seed};

    let Some((name, props)) = ferrite_data::blocks::state(state) else {
        return state;
    };
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let default = |target: &str| ferrite_data::blocks::default_state(target).unwrap_or(state);
    let mut state_after_blackstone = state;
    let mut effective_short = short;
    if replace_with_blackstone {
        let replacement = match short {
            "stone" | "cobblestone" => Some("minecraft:blackstone"),
            "stone_bricks" | "mossy_stone_bricks" | "cracked_stone_bricks" => {
                Some("minecraft:polished_blackstone_bricks")
            }
            "chiseled_stone_bricks" => Some("minecraft:chiseled_polished_blackstone"),
            "stone_brick_stairs" => Some("minecraft:polished_blackstone_brick_stairs"),
            "stone_brick_slab" | "mossy_stone_brick_slab" => {
                Some("minecraft:polished_blackstone_brick_slab")
            }
            "stone_slab" | "smooth_stone_slab" => Some("minecraft:blackstone_slab"),
            "stone_brick_wall" | "mossy_stone_brick_wall" => {
                Some("minecraft:polished_blackstone_brick_wall")
            }
            "iron_bars" => Some("minecraft:gilded_blackstone"),
            _ => None,
        };
        if let Some(target) = replacement {
            state_after_blackstone = if props.is_empty() || target == "minecraft:gilded_blackstone"
            {
                default(target)
            } else {
                ferrite_data::blocks::state_id(target, props).unwrap_or_else(|| default(target))
            };
            effective_short = target.strip_prefix("minecraft:").unwrap_or(target);
        }
    }
    let mut random = LegacyRandom::new(get_seed(x, y, z));
    let mut next_float = || random.next(24) as f32 / (1u32 << 24) as f32;
    match effective_short {
        "gold_block" => {
            if next_float() < 0.3 {
                default("minecraft:air")
            } else {
                state_after_blackstone
            }
        }
        "lava" => {
            if !in_nether && (ocean_floor || next_float() < 0.2) {
                default("minecraft:magma_block")
            } else {
                state_after_blackstone
            }
        }
        "netherrack" => {
            if !cold && next_float() < 0.07 {
                default("minecraft:magma_block")
            } else {
                state_after_blackstone
            }
        }
        _ => state_after_blackstone,
    }
}

fn is_cold_portal_biome(biome: &str, y: i32) -> bool {
    let short = biome.strip_prefix("minecraft:").unwrap_or(biome);
    matches!(
        short,
        "snowy_plains"
            | "ice_spikes"
            | "snowy_taiga"
            | "snowy_beach"
            | "snowy_slopes"
            | "grove"
            | "jagged_peaks"
            | "frozen_peaks"
            | "frozen_ocean"
            | "deep_frozen_ocean"
            | "frozen_river"
    ) || (y >= 160
        && matches!(
            short,
            "windswept_hills"
                | "windswept_gravelly_hills"
                | "windswept_forest"
                | "old_growth_pine_taiga"
                | "old_growth_spruce_taiga"
                | "taiga"
                | "stony_shore"
        ))
}

/// The chunk that holds `BoundingBox.getCenter()` of a ruined portal piece: the only chunk whose
/// `postProcess` runs the piece (and its netherrack spread).
pub(super) fn portal_centre_chunk(piece: &TemplatePiece) -> (i32, i32) {
    let [x0, _, z0, x1, _, z1] = piece.bounds;
    (
        (x0 + (x1 - x0 + 1) / 2).div_euclid(16),
        (z0 + (z1 - z0 + 1) / 2).div_euclid(16),
    )
}

/// `RuinedPortalPiece.postProcess`: `spreadNetherrack` and
/// `addNetherrackDripColumnsBelowPortal`, run after the template placement with the chunk's
/// feature-seeded `WorldgenRandom` (surface-structures step, registry index). Cells outside the
/// chunk being generated still consume their draws so the stream stays aligned. Vanilla's
/// `WorldGenRegion` writes them into the neighbouring chunk (the write radius of `FEATURES` is
/// one), so they are returned in `spill` for the neighbour to apply.
#[allow(clippy::too_many_arguments)]
pub(super) fn spread_ruined_portal<F, G>(
    piece: &TemplatePiece,
    blocks: &mut [u16],
    floors: &[i32; 256],
    min_y: i32,
    height_blocks: usize,
    base_x: i32,
    base_z: i32,
    world_seed: u64,
    cx: i32,
    cz: i32,
    loot_containers: usize,
    base_surface: F,
    neighbour_block: G,
    spill: &mut Vec<([i32; 3], u16)>,
) where
    F: Fn(i32, i32) -> i32,
    G: Fn(i32, i32, i32) -> Option<u16>,
{
    use super::ore_features::decoration_random;

    let [x0, y0, z0, x1, _y1, z1] = piece.bounds;
    // `BoundingBox.getCenter()` is `min + span / 2`: one block above the midpoint of the corners
    // when the span is even.
    let center_x = x0 + (x1 - x0 + 1) / 2;
    let center_z = z0 + (z1 - z0 + 1) / 2;
    let average_width = ((x1 - x0 + 1) + (z1 - z0 + 1)) / 2;
    let mut random = decoration_random(world_seed, cx, cz, piece.feature_index, 4);
    // `StructureTemplate.placeInWorld` runs first on the same random and draws a `LootTableSeed`
    // long for every placed block entity that is a `RandomizableContainer`.
    for _ in 0..loot_containers {
        random.next_i64();
    }
    let distance_adjustment = random.next_i32_bound((8 - average_width / 2).max(1));

    let default = |name: &str| ferrite_data::blocks::default_state(name).unwrap_or(0);
    let air = default("minecraft:air");
    let netherrack = default("minecraft:netherrack");
    let magma = default("minecraft:magma_block");
    let leaves = default("minecraft:jungle_leaves");

    let index_of = |x: i32, y: i32, z: i32| -> Option<usize> {
        if x < base_x
            || x >= base_x + 16
            || z < base_z
            || z >= base_z + 16
            || y < min_y
            || y >= min_y + height_blocks as i32
        {
            return None;
        }
        Some(((y - min_y) as usize) * 256 + ((z & 15) as usize) * 16 + ((x & 15) as usize))
    };
    // Cells written beyond the chunk: later cells of the same spread read them back.
    let outside: std::cell::RefCell<HashMap<[i32; 3], u16>> =
        std::cell::RefCell::new(HashMap::new());
    let get = |blocks: &[u16], x: i32, y: i32, z: i32| -> u16 {
        match index_of(x, y, z) {
            Some(i) => blocks[i],
            None => outside
                .borrow()
                .get(&[x, y, z])
                .copied()
                .or_else(|| neighbour_block(x, y, z))
                .unwrap_or(air),
        }
    };
    let set = |blocks: &mut [u16], x: i32, y: i32, z: i32, state: u16| {
        if let Some(i) = index_of(x, y, z) {
            blocks[i] = state;
        } else if y >= min_y && y < min_y + height_blocks as i32 {
            outside.borrow_mut().insert([x, y, z], state);
        }
    };
    let can_replace = |state: u16| -> bool {
        let Some((name, _)) = ferrite_data::blocks::state(state) else {
            return false;
        };
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        !matches!(
            name,
            "air"
                | "obsidian"
                | "lava"
                | "bedrock"
                | "spawner"
                | "chest"
                | "end_portal_frame"
                | "reinforced_deepslate"
                | "trial_spawner"
                | "vault"
        )
    };
    // Outside the chunk vanilla's `WorldGenRegion` reads the neighbour's blocks; the state is
    // never written here (that chunk places its own cells) but the draw depends on it.
    let replaceable = |blocks: &[u16], x: i32, y: i32, z: i32| -> bool {
        if index_of(x, y, z).is_some() {
            can_replace(get(blocks, x, y, z))
        } else if y >= min_y && y < min_y + height_blocks as i32 {
            outside
                .borrow()
                .get(&[x, y, z])
                .copied()
                .or_else(|| neighbour_block(x, y, z))
                .is_none_or(can_replace)
        } else {
            false
        }
    };
    let place = |blocks: &mut [u16],
                 random: &mut super::ore_features::WorldgenRandom,
                 x: i32,
                 y: i32,
                 z: i32| {
        if replaceable(blocks, x, y, z) {
            let state = if !piece.cold && random.next_f32() < 0.07 {
                magma
            } else {
                netherrack
            };
            set(blocks, x, y, z, state);
        }
    };
    let drip = |blocks: &mut [u16],
                random: &mut super::ore_features::WorldgenRandom,
                x: i32,
                mut y: i32,
                z: i32| {
        place(blocks, random, x, y, z);
        let mut cap = 8;
        while cap > 0 && random.next_f32() < 0.5 {
            cap -= 1;
            y -= 1;
            place(blocks, random, x, y, z);
        }
    };
    let surface = |x: i32, z: i32| -> i32 {
        if x >= base_x && x < base_x + 16 && z >= base_z && z < base_z + 16 {
            floors[((z & 15) * 16 + (x & 15)) as usize] - 1
        } else {
            base_surface(x, z)
        }
    };

    const PROBABILITY: [f32; 14] = [
        1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.9, 0.8, 0.7, 0.6, 0.4, 0.2,
    ];
    for x in center_x - 14..=center_x + 14 {
        for z in center_z - 14..=center_z + 14 {
            let distance = (x - center_x).abs() + (z - center_z).abs();
            let adjusted = (distance + distance_adjustment).max(0);
            if adjusted >= 14 {
                continue;
            }
            if random.next_f64() >= f64::from(PROBABILITY[adjusted as usize]) {
                continue;
            }
            let y = surface(x, z);
            let in_range = (y - y0).abs() <= 3;
            let can = replaceable(blocks, x, y, z);
            if !in_range || !can {
                continue;
            }
            place(blocks, &mut random, x, y, z);
            if piece.overgrown {
                let leaf = random.next_f32() < 0.5;
                if leaf && get(blocks, x, y, z) == netherrack && get(blocks, x, y + 1, z) == air {
                    set(blocks, x, y + 1, z, leaves);
                }
            }
            drip(blocks, &mut random, x, y - 1, z);
        }
    }

    for x in x0 + 1..x1 {
        for z in z0 + 1..z1 {
            if get(blocks, x, y0, z) == netherrack {
                drip(blocks, &mut random, x, y0 - 1, z);
            }
        }
    }

    if piece.vines {
        let min_vx = x0.min(x1);
        let max_vx = x0.max(x1);
        let min_vz = z0.min(z1);
        let max_vz = z0.max(z1);
        let [_, py0, _, _, py1, _] = piece.bounds;
        for x in min_vx..=max_vx {
            for z in min_vz..=max_vz {
                for y in py0..=py1 {
                    if get(blocks, x, y, z) != air {
                        continue;
                    }
                    let face = [
                        ("north", 0, -1),
                        ("south", 0, 1),
                        ("west", -1, 0),
                        ("east", 1, 0),
                    ]
                    .into_iter()
                    .find(|&(_, dx, dz)| {
                        let st = get(blocks, x + dx, y, z + dz);
                        st != air && ferrite_data::block_props::get(st).full_collision
                    });
                    if let Some((side, _, _)) = face
                        && random.next_f32() < 0.25
                        && let Some(vine) =
                            ferrite_data::blocks::state_id("minecraft:vine", &[(side, "true")])
                    {
                        let len = random.next_i32_bound(4) + 1;
                        for dy in 0..len {
                            let vy = y - dy;
                            if vy < min_y || get(blocks, x, vy, z) != air {
                                break;
                            }
                            set(blocks, x, vy, z, vine);
                        }
                    }
                }
            }
        }
    }

    spill.extend(outside.borrow().iter().map(|(&pos, &state)| (pos, state)));

    // Vanilla's `setBlockAndUpdate` on a magma block runs `BubbleColumnBlock.updateColumn`,
    // which turns the water above it into bubble columns up to the surface.
    let water = default("minecraft:water");
    let bubble = default("minecraft:bubble_column");
    let top = min_y + height_blocks as i32;
    for y in (min_y..top).rev() {
        for z in base_z..base_z + 16 {
            for x in base_x..base_x + 16 {
                if get(blocks, x, y, z) == magma && get(blocks, x, y + 1, z) == water {
                    let mut above = y + 1;
                    while above < top && get(blocks, x, above, z) == water {
                        set(blocks, x, above, z, bubble);
                        above += 1;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::ore_features::decoration_random;
    use super::{TemplatePiece, age_block, apply_rules, is_randomizable_container};

    fn name(state: u16) -> &'static str {
        ferrite_data::blocks::state(state).map_or("?", |(name, _)| name)
    }
    fn state(name: &str) -> u16 {
        ferrite_data::blocks::default_state(name).unwrap()
    }

    /// `BlockAgeProcessor` draws a position-seeded random and both stair arrays eagerly.
    #[test]
    fn block_age_processor_matches_vanilla() {
        let obsidian = state("minecraft:obsidian");
        assert_eq!(
            name(age_block(obsidian, 0.8, 27, 41, 19)),
            "minecraft:crying_obsidian"
        );
        assert_eq!(
            name(age_block(obsidian, 0.8, 27, 41, 18)),
            "minecraft:obsidian"
        );
        let bricks = state("minecraft:stone_bricks");
        assert_eq!(
            name(age_block(bricks, 0.8, 27, 41, 17)),
            "minecraft:mossy_stone_bricks"
        );
        assert_eq!(
            name(age_block(bricks, 0.8, 27, 43, 18)),
            "minecraft:mossy_stone_brick_stairs"
        );
        assert_eq!(
            name(age_block(bricks, 0.0, 27, 41, 17)),
            "minecraft:cracked_stone_bricks"
        );
    }

    /// `RuinedPortalPiece`'s rule processor: ocean-floor lava becomes magma and gold can vanish.
    #[test]
    fn ruined_portal_rules_match_vanilla() {
        assert_eq!(
            name(apply_rules(state("minecraft:lava"), true, 27, 42, 18)),
            "minecraft:magma_block"
        );
        assert_eq!(
            name(apply_rules(state("minecraft:gold_block"), true, 27, 42, 18)),
            "minecraft:air"
        );
        assert_eq!(
            name(apply_rules(state("minecraft:netherrack"), true, 27, 41, 17)),
            "minecraft:netherrack"
        );
    }

    const BASE_X: i32 = 16;
    const MIN_Y: i32 = 0;
    const LAYERS: usize = 64;

    fn portal() -> TemplatePiece {
        TemplatePiece {
            location: "ruined_portal/portal_1".to_owned(),
            origin: [16, 38, 16],
            rotation: 0,
            mirror: 0,
            pivot: [0, 0],
            // 14 x 9 columns: an even x span, so `getCenter` is one above the corner midpoint.
            bounds: [17, 38, 16, 30, 46, 24],
            snap_to_surface: false,
            ocean_floor: true,
            mossiness: 0.0,
            air_pocket: false,
            ruined_portal: true,
            overgrown: false,
            cold: false,
            vines: false,
            replace_with_blackstone: false,
            in_nether: false,
            feature_index: 33,
        }
    }

    #[test]
    fn ruined_portal_cold_blackstone_and_nether_rules_apply() {
        use super::apply_rules_with;
        assert_eq!(
            name(apply_rules_with(
                state("minecraft:lava"),
                false,
                false,
                true,
                true,
                27,
                42,
                18
            )),
            "minecraft:lava"
        );
        assert_eq!(
            name(apply_rules_with(
                state("minecraft:stone_bricks"),
                false,
                false,
                true,
                true,
                10,
                50,
                10
            )),
            "minecraft:polished_blackstone_bricks"
        );
        assert_eq!(
            name(apply_rules_with(
                state("minecraft:iron_bars"),
                false,
                false,
                true,
                true,
                10,
                50,
                10
            )),
            "minecraft:gilded_blackstone"
        );
        assert_eq!(
            name(apply_rules_with(
                state("minecraft:netherrack"),
                false,
                true,
                false,
                false,
                27,
                41,
                17
            )),
            "minecraft:netherrack"
        );
    }

    /// Runs the spread over flat stone with the surface at `y = 37` and returns the chunk.
    fn spread(seed: u64, loot_containers: usize) -> Vec<u16> {
        let stone = state("minecraft:stone");
        let mut blocks = vec![state("minecraft:air"); LAYERS * 256];
        for layer in 0..38 {
            blocks[layer * 256..(layer + 1) * 256].fill(stone);
        }
        let floors = [38i32; 256];
        super::spread_ruined_portal(
            &portal(),
            &mut blocks,
            &floors,
            MIN_Y,
            LAYERS,
            BASE_X,
            BASE_X,
            seed,
            1,
            1,
            loot_containers,
            |_, _| 37,
            |_, _, _| None,
            &mut Vec::new(),
        );
        blocks
    }

    /// The spread writes beyond the chunk the piece is placed in (vanilla's `WorldGenRegion`
    /// accepts writes one chunk out), and hands those cells back for the neighbour.
    #[test]
    fn the_spread_reaches_into_the_neighbouring_chunks() {
        let stone = state("minecraft:stone");
        let mut blocks = vec![state("minecraft:air"); LAYERS * 256];
        for layer in 0..38 {
            blocks[layer * 256..(layer + 1) * 256].fill(stone);
        }
        let mut spill = Vec::new();
        super::spread_ruined_portal(
            &portal(),
            &mut blocks,
            &[38i32; 256],
            MIN_Y,
            LAYERS,
            BASE_X,
            BASE_X,
            7,
            1,
            1,
            0,
            |_, _| 37,
            |_, _, _| Some(stone),
            &mut spill,
        );
        assert!(!spill.is_empty(), "nothing was spread beyond the chunk");
        for ([x, _, z], block) in &spill {
            assert!(
                *x < BASE_X || *x >= BASE_X + 16 || *z < BASE_X || *z >= BASE_X + 16,
                "({x},{z}) is inside the chunk"
            );
            assert!(matches!(
                name(*block),
                "minecraft:netherrack" | "minecraft:magma_block"
            ));
        }
    }

    /// `BoundingBox.getCenter()` decides the one chunk that runs the piece.
    #[test]
    fn the_centre_chunk_is_the_one_holding_the_box_centre() {
        let mut piece = portal();
        // x 17..30: centre 24, chunk 1.
        assert_eq!(super::portal_centre_chunk(&piece), (1, 1));
        // x 19..32 spans two chunks, but its centre (26) is still in chunk 1.
        piece.bounds = [19, 38, 16, 32, 46, 24];
        assert_eq!(super::portal_centre_chunk(&piece), (1, 1));
        // x 30..45: centre 38, chunk 2.
        piece.bounds = [30, 38, 16, 45, 46, 24];
        assert_eq!(super::portal_centre_chunk(&piece), (2, 1));
    }

    fn placed(blocks: &[u16], x: i32, z: i32) -> bool {
        let at = blocks[37 * 256 + ((z & 15) * 16 + (x & 15)) as usize];
        matches!(name(at), "minecraft:netherrack" | "minecraft:magma_block")
    }

    /// `BoundingBox.getCenter()` is `min + span / 2`: the box x 17..30 is centred on x = 24, so a
    /// column at Manhattan distance 6 (probability 1 with no adjustment) reaches x = 30.
    #[test]
    fn ruined_portal_spread_is_centred_like_bounding_box_get_center() {
        let mut checked = 0;
        for seed in 0..400u64 {
            let mut random = decoration_random(seed, 1, 1, 33, 4);
            if random.next_i32_bound(3) != 0 {
                continue;
            }
            checked += 1;
            let blocks = spread(seed, 0);
            assert!(
                placed(&blocks, 30, 20),
                "seed {seed}: x = 24 + 6 not spread"
            );
            assert!(
                placed(&blocks, 18, 20),
                "seed {seed}: x = 24 - 6 not spread"
            );
        }
        assert!(checked > 50, "too few seeds drew an adjustment of 0");
    }

    /// `StructureTemplate.placeInWorld` draws one `LootTableSeed` long per placed
    /// `RandomizableContainer` (the portal chest) before the spread starts, on the same random.
    #[test]
    fn ruined_portal_spread_skips_one_draw_per_loot_container() {
        let chest = state("minecraft:chest");
        assert!(is_randomizable_container(chest));
        assert!(!is_randomizable_container(state("minecraft:furnace")));
        let mut shifted = 0;
        for seed in 0..40u64 {
            let mut random = decoration_random(seed, 1, 1, 33, 4);
            random.next_i64();
            let adjustment = random.next_i32_bound(3);
            // With the extra draw the diamond shrinks by the new adjustment: the far corner
            // column at distance 6 + adjustment is only certain while it stays under 7.
            let blocks = spread(seed, 1);
            if adjustment == 0 {
                assert!(placed(&blocks, 30, 20), "seed {seed}");
            }
            if spread(seed, 0) != blocks {
                shifted += 1;
            }
        }
        assert!(shifted > 30, "the chest draw must change the stream");
    }
}
